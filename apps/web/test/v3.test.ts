import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import type { PokeTx } from "../src/lib/v2beta";
import { MAINNET_SETTLEMENT, V3_KEYLESS_POKE, judgeMainnetSettlement, judgeV3KeylessPoke, type KeyDeletionTx, type LedgerUpdate, type OneClickStatus } from "../src/lib/v3";

const fixture = <T>(name: string) => JSON.parse(readFileSync(new URL(`./fixtures/${name}`, import.meta.url), "utf8")) as T;
const key = { public_key: "ed25519:x", access_key: { nonce: 1, permission: "FullAccess" as const } };

describe("the keyless v3 vault's poke (I9)", () => {
  const tx = fixture<PokeTx>("v3d-keyless-poke.json");
  const clone = () => JSON.parse(JSON.stringify(tx)) as PokeTx;
  const vault = { code_hash: V3_KEYLESS_POKE.codeHash };
  const intents = { code_hash: V3_KEYLESS_POKE.intentsCodeHash, keys: [] };
  const deletedTx = fixture<KeyDeletionTx>("v3d-key-deleted.json");
  /** Blocks 280337092 (the key deleted) and 280337217 (the poke), read from the testnet archive. */
  const order = { tx: deletedTx, height: 280337092, pokeHeight: 280337217 };
  const swapLogs = (t: PokeTx, from: string, to: string) => {
    for (const o of t.receipts_outcome!) o.outcome!.logs = o.outcome!.logs!.map((l) => l.replaceAll(from, to));
    return t;
  };

  it("proves the real poke: no keys, mainnet's verifier code, the pinned program, paid inside the verifier", () => {
    const judged = judgeV3KeylessPoke(vault, [], intents, tx, "3000000", order);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual(["Program OutLayer ran", V3_KEYLESS_POKE.program]);
    expect(judged.facts).toContainEqual(["Paid inside the verifier", "3000000 from lifeline-v3d.testnet to b07ce23477e86432911f43619ad027292a3f99c828eb517ee87176b3dea4e348"]);
  });

  it("fails while the verifier copy still has a key, or when its keys can't be read", () => {
    expect(judgeV3KeylessPoke(vault, [], { ...intents, keys: [key] }, tx, "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], { code_hash: V3_KEYLESS_POKE.intentsCodeHash }, tx, "3000000", order).verdict).toBe("failed");
  });

  it("fails a vault with a key, another build, another verifier, or USDC gone from the deposit address", () => {
    expect(judgeV3KeylessPoke(vault, [key], intents, tx, "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke({ code_hash: "x" }, [], intents, tx, "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], { code_hash: "x" }, tx, "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, tx, "2999999", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, tx, null, order).verdict).toBe("failed");
  });

  it("fails unless the record shows the vault deleting its own last key in an earlier block", () => {
    expect(judgeV3KeylessPoke(vault, [], intents, tx, "3000000", { ...order, height: 280337300 }).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, tx, "3000000", { ...order, height: null }).verdict).toBe("failed");
    const bySomeoneElse = JSON.parse(JSON.stringify(deletedTx)) as KeyDeletionTx;
    bySomeoneElse.transaction!.signer_id = "someone.testnet";
    expect(judgeV3KeylessPoke(vault, [], intents, tx, "3000000", { ...order, tx: bySomeoneElse }).verdict).toBe("failed");
    const notADeletion = JSON.parse(JSON.stringify(deletedTx)) as KeyDeletionTx;
    notADeletion.transaction!.actions = ["CreateAccount"];
    expect(judgeV3KeylessPoke(vault, [], intents, tx, "3000000", { ...order, tx: notADeletion }).verdict).toBe("failed");
  });

  it("fails unless the vault offered the wNEAR sliver first, with USDC after it", () => {
    expect(judgeV3KeylessPoke(vault, [], intents, swapLogs(clone(), '"asset":"nep141:wrap.testnet"', '"asset":"nep141:usdc.lifeline-team.testnet"'), "3000000", order).verdict).toBe("failed");
  });

  it("fails a poke from someone else, another program, a rescue not via poke, a payment elsewhere, or a failed receipt", () => {
    const other = clone();
    other.transaction!.signer_id = "someone.testnet";
    expect(judgeV3KeylessPoke(vault, [], intents, other, "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, swapLogs(clone(), V3_KEYLESS_POKE.program, "ff".repeat(32)), "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, swapLogs(clone(), '"via":"poke"', '"via":"keeper"'), "3000000", order).verdict).toBe("failed");
    expect(judgeV3KeylessPoke(vault, [], intents, swapLogs(clone(), '"new_owner_id":"b07ce234', '"new_owner_id":"a07ce234'), "3000000", order).verdict).toBe("failed");
    const broken = clone();
    broken.receipts_outcome![1]!.outcome!.status = { Failure: {} };
    expect(judgeV3KeylessPoke(vault, [], intents, broken, "3000000", order).verdict).toBe("failed");
  });
});

describe("the mainnet settlement check", () => {
  const saved = fixture<{ txs: PokeTx[]; status: OneClickStatus; ledger: LedgerUpdate[] }>("mainnet-settlement.json");
  const copy = () => JSON.parse(JSON.stringify(saved)) as typeof saved;

  it("proves the real run: three transactions, 1Click's SUCCESS, Hyperliquid's credit", () => {
    const judged = judgeMainnetSettlement(saved.txs, saved.status, saved.ledger);
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual(["Transfer inside intents.near", `3000000 of nep141:${MAINNET_SETTLEMENT.usdc} to ${MAINNET_SETTLEMENT.depositAddress}`]);
    expect(judged.finding).toContain("without the memo the vault adds");
    expect(judged.finding).toContain("not the v3 vault");
  });

  it("fails if 1Click didn't settle in full, refunded any of it, or names other transactions", () => {
    for (const change of [{ status: "REFUNDED" }, { status: "PROCESSING" }]) {
      expect(judgeMainnetSettlement(saved.txs, { ...saved.status, ...change }, saved.ledger).verdict).toBe("failed");
    }
    const refunded = copy();
    refunded.status.swapDetails!.refundedAmount = "1";
    expect(judgeMainnetSettlement(refunded.txs, refunded.status, refunded.ledger).verdict).toBe("failed");
    const elsewhere = copy();
    elsewhere.status.swapDetails!.nearTxHashes = ["x"];
    expect(judgeMainnetSettlement(elsewhere.txs, elsewhere.status, elsewhere.ledger).verdict).toBe("failed");
  });

  it("fails without Hyperliquid's credit, with a different amount there, or a credit outside the perps balance", () => {
    const spot = copy();
    spot.ledger[0]!.delta!.destinationDex = "spot";
    expect(judgeMainnetSettlement(spot.txs, spot.status, spot.ledger).verdict).toBe("failed");
    expect(judgeMainnetSettlement(saved.txs, saved.status, []).verdict).toBe("failed");
    const less = copy();
    less.ledger[0]!.delta!.amount = "2.6";
    expect(judgeMainnetSettlement(less.txs, less.status, less.ledger).verdict).toBe("failed");
  });

  it("fails a failed transaction, or a payment to another deposit address", () => {
    const failed = copy();
    failed.txs[2]!.receipts_outcome![0]!.outcome!.status = { Failure: {} };
    expect(judgeMainnetSettlement(failed.txs, failed.status, failed.ledger).verdict).toBe("failed");
    const moved = copy();
    const action = moved.txs[2]!.transaction!.actions![0] as { FunctionCall: { args: string } };
    action.FunctionCall.args = btoa(atob(action.FunctionCall.args).replace(MAINNET_SETTLEMENT.depositAddress, "ab".repeat(32)));
    expect(judgeMainnetSettlement(moved.txs, moved.status, moved.ledger).verdict).toBe("failed");
    expect(judgeMainnetSettlement(saved.txs.slice(0, 2), saved.status, saved.ledger).verdict).toBe("failed");
  });
});
