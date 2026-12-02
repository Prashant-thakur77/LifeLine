import { eventsBy, type PokeTx } from "./v2beta";
import type { AccessKeyInfo, Judged } from "./verify";

/**
 * Step I9: v3's vault on testnet, made keyless, then poked by an account made for it with no role.
 * Reserves sit inside the verifier (a copy of mainnet's intents.near), and the rescue is paid there.
 */
export const V3_KEYLESS_POKE = {
  vault: "lifeline-v3d.testnet",
  /** `cargo near build reproducible-wasm` of f3313fc (contracts/vault-intents, #91). */
  codeHash: "AfN4ZSyC11f8yNrwPYbZFmD4QmJfNc5e8Lk6RAsMjfcv",
  keyDeletedTx: "7sXSn9pBZ14pCe9qcQVjfj4jp5KBtfyNf6KyktXeDwn2",
  /** I10, after the poke: the verifier copy's only key deleted, so nothing under v3d can change. */
  intentsKeyDeletedTx: "GD9viTeZwu9EKoX7tqdihspFRLhcriRfsuMuSA8sZu7Q",
  intents: "lifeline-intents.testnet",
  /** Mainnet intents.near's code hash: the testnet copy runs its exact bytes. */
  intentsCodeHash: "BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk",
  poker: "v3d-poker-202612021839.testnet",
  user: "alice.lifeline-team.testnet",
  txHash: "G7FhuW7DECHf9Pwjj4WDr3xALYML5pTzpiyCCD7qyUqr",
  outlayer: "outlayer.testnet",
  requestId: 154553,
  task: 426926,
  program: "f29f9c8a03a13de0e04d6d7de39f32a250eead156b08d1ff1b3bc772846ad0cb",
  asset: "nep141:usdc.lifeline-team.testnet",
  /** The sliver of wNEAR the user ordered first, too small to rescue with. */
  dust: "nep141:wrap.testnet",
} as const;

/** A transaction as the node returns it, with the one action a key deletion has. */
export type KeyDeletionTx = {
  status?: { SuccessValue?: string; Failure?: unknown };
  transaction?: { signer_id?: string; receiver_id?: string; actions?: ({ DeleteKey?: { public_key?: string } } | string)[] };
  transaction_outcome?: { block_hash?: string };
};

const parseArgs = (tx: PokeTx): { method?: string; args: Record<string, unknown> } => {
  const t = tx.transaction;
  const call = t?.actions?.length === 1 && typeof t.actions[0] === "object" ? t.actions[0].FunctionCall : undefined;
  try {
    return { method: call?.method_name, args: JSON.parse(atob(call?.args ?? "")) as Record<string, unknown> };
  } catch {
    return { method: call?.method_name, args: {} };
  }
};
const failedReceipts = (tx: PokeTx) => (tx.receipts_outcome ?? []).filter((o) => o.outcome?.status?.Failure !== undefined).length;

/**
 * The keyless v3 vault paid a rescue a stranger's poke started, inside the verifier: the expected
 * build with no keys now, and its last key deleted by the vault itself in a block before the poke's;
 * the verifier running mainnet intents.near's code; the poke from the fresh account; the vault
 * offering the wNEAR sliver first and the program answering in USDC; OutLayer completing the pinned
 * program; the rescue event `via: "poke"`; the verifier's own `mt_transfer` from the vault to that
 * deposit address; and the amount still there.
 */
export function judgeV3KeylessPoke(
  account: { code_hash?: string },
  keys: AccessKeyInfo[],
  intents: { code_hash?: string; keys?: AccessKeyInfo[] },
  tx: PokeTx,
  held: string | null,
  deletion: { tx: KeyDeletionTx; height: number | null; pokeHeight: number | null },
): Judged {
  const P = V3_KEYLESS_POKE;
  const t = tx.transaction;
  const { method, args } = parseArgs(tx);
  const completed = eventsBy(tx, P.outlayer).find((e) => e.event === "execution_completed")?.data?.[0] as
    | { sender_id?: string; success?: boolean; code_source?: { WasmUrl?: { hash?: string } } }
    | undefined;
  const rescue = eventsBy(tx, P.vault).find((e) => e.standard === "lifeline" && e.event === "rescue")?.data?.[0] ?? {};
  const moved = eventsBy(tx, P.intents).find((e) => e.standard === "nep245" && e.event === "mt_transfer")?.data?.[0] as
    | { old_owner_id?: string; new_owner_id?: string; token_ids?: string[]; amounts?: string[] }
    | undefined;
  const failed = failedReceipts(tx);
  const answeredTrue = tx.status?.SuccessValue === btoa("true");
  const offered = eventsBy(tx, P.vault).find((e) => e.standard === "lifeline" && e.event === "poke")?.data?.[0] ?? {};
  const fallbacks = Array.isArray(offered.fallbacks) ? (offered.fallbacks as unknown[]) : [];
  const d = deletion.tx.transaction;
  const deleted = d?.actions?.length === 1 && typeof d.actions[0] === "object" ? d.actions[0].DeleteKey : undefined;
  const deletedFirst = deletion.height !== null && deletion.pokeHeight !== null && deletion.height < deletion.pokeHeight;
  const facts: [string, string][] = [
    ["Vault code hash", account.code_hash ?? "?"],
    ["Keys on the vault", String(keys.length)],
    ["Last key deleted", `${deleted ? `by ${d?.signer_id ?? "?"} in block ${deletion.height ?? "?"}` : "no DeleteKey"}; the poke is in block ${deletion.pokeHeight ?? "?"}`],
    ["The vault offered", `${String(offered.asset ?? "?")} (${String(offered.max_amount ?? "?")}), then ${fallbacks.map(String).join(", ") || "nothing"}`],
    ["Verifier code hash", `${intents.code_hash ?? "?"}${intents.code_hash === P.intentsCodeHash ? " (mainnet intents.near's)" : ""}`],
    ["Keys on the verifier copy", intents.keys ? String(intents.keys.length) : "?"],
    ["Poke sent by", `${t?.signer_id ?? "?"}: ${method ?? "?"} on ${t?.receiver_id ?? "?"} for ${String(args.user ?? "?")}`],
    ["Program OutLayer ran", completed?.code_source?.WasmUrl?.hash ?? "?"],
    ["Rescue", `${String(rescue.amount ?? "?")} of ${String(rescue.asset ?? "?")}, via ${String(rescue.via ?? "?")}`],
    ["Paid inside the verifier", moved ? `${moved.amounts?.[0] ?? "?"} from ${moved.old_owner_id ?? "?"} to ${moved.new_owner_id ?? "?"}` : "no mt_transfer"],
    ["At that deposit address now", held ?? "?"],
    ["Failed receipts", String(failed)],
    ["Check the TEE run yourself", `outlayer-verify tx ${P.txHash} --network testnet --api https://testnet-api.outlayer.ai (task ${P.task})`],
  ];
  const fail = (finding: string): Judged => ({ verdict: "failed", finding, facts });
  if (account.code_hash !== P.codeHash) return fail("lifeline-v3d.testnet doesn't run the reproducible build of f3313fc.");
  if (keys.length !== 0) return fail(`lifeline-v3d.testnet still shows ${keys.length} key${keys.length === 1 ? "" : "s"}.`);
  if (!deleted || d?.signer_id !== P.vault || d.receiver_id !== P.vault || deletion.tx.status?.SuccessValue === undefined || !deletedFirst) {
    return fail("The record doesn't show the vault's last key deleted before the poke.");
  }
  if (intents.code_hash !== P.intentsCodeHash) return fail("The testnet verifier doesn't run mainnet intents.near's code.");
  if (intents.keys === undefined || intents.keys.length !== 0) return fail(`The testnet verifier copy shows ${intents.keys?.length ?? "an unknown number of"} key${intents.keys?.length === 1 ? "" : "s"}, so someone could still change it.`);
  if (t?.signer_id !== P.poker || t.receiver_id !== P.vault || method !== "poke" || args.user !== P.user) return fail("That transaction isn't the expected poke of this vault.");
  if (completed?.code_source?.WasmUrl?.hash !== P.program || completed.success !== true || completed.sender_id !== P.poker) {
    return fail("OutLayer didn't complete a run of the pinned program for that poke.");
  }
  if (rescue.via !== "poke" || rescue.caller !== P.poker || rescue.user !== P.user || rescue.asset !== P.asset) return fail("The vault logged no rescue from that poke.");
  if (offered.asset !== P.dust || !fallbacks.includes(P.asset)) return fail("The vault didn't offer the wNEAR sliver first, with USDC after it.");
  if (moved?.old_owner_id !== P.vault || moved.new_owner_id !== rescue.deposit_address || moved.token_ids?.[0] !== P.asset || moved.amounts?.[0] !== rescue.amount) {
    return fail("The verifier logged no transfer of that rescue from the vault to its deposit address.");
  }
  if (failed > 0 || !answeredTrue) return fail("Part of that transaction failed, so the rescue wasn't paid.");
  if (held === null || BigInt(held) < BigInt(String(rescue.amount))) return fail("The deposit address doesn't hold the rescued test USDC inside the verifier.");
  return {
    verdict: "proven",
    finding:
      "A v3 vault whose last key was deleted before the poke paid a rescue that a stranger started, and the money never left NEAR Intents. An account made for this, with no role in the vault, poked it; the vault offered the sliver of wNEAR the user ordered first, with USDC after it; OutLayer ran exactly the pinned program, which answered in USDC; the vault checked the answer and every rule itself; and the verifier, running mainnet intents.near's exact code, moved the test USDC from the vault to the quote's deposit address. On testnet the quote comes from the team's stand-in for 1Click, which has no testnet, the trigger is set above that account's health on purpose. The verifier copy kept its own key until after this poke; it has none now, so neither the vault nor the verifier under it can be changed.",
    facts,
  };
}

/** The mainnet settlement check of 2 December 2026 (research/mainnet/SETTLEMENT.md). */
export const MAINNET_SETTLEMENT = {
  account: "6ec40459e3361fc31f17be1c7cdaed2f6104b4f22fb59b097f28ac09bdd85b07",
  usdc: "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1",
  intents: "intents.near",
  registerTx: "NdA9GUKfP1jzrhwR1vca5V8D7aX7e3LayLmbL5sJsL2",
  fundTx: "DiM72MzMensSzuX6WzfvsgntGnEFqKZ2QyikPHMdfeu4",
  payTx: "7SL7qocAFqkziMV8xW9iqESQjCgyDKvABqLSH1QMp5ZD",
  depositAddress: "52a94c1d1f587fba6b4841306eda150189440657e47c433b231b543745be3174",
  amountIn: "3000000",
  /** 2.683794 USDC in Hyperliquid's 8 decimals. */
  amountOut: "268379400",
  hlAddress: "0x1311b80f726cfa860b948037b455882713908de0",
  hlCredit: "0x3185a1d1d7a5e50232ff044a1750ed010100b9b772a903d4d54e4d2496a9beec",
  hlTime: 1796234574426,
} as const;

export type OneClickStatus = {
  status?: string;
  swapDetails?: { amountIn?: string; amountOut?: string; amountOutFormatted?: string; refundedAmount?: string; nearTxHashes?: string[] };
};
export type LedgerUpdate = { time?: number; hash?: string; delta?: { type?: string; destination?: string; destinationDex?: string; amount?: string; token?: string } };

/**
 * The payout path proven on mainnet: the account registered on USDC, moved 3 USDC into its
 * intents.near balance, paid a live 1Click INTENTS deposit address with a plain mt_transfer; 1Click
 * reports SUCCESS for that address with nothing refunded; Hyperliquid's ledger shows the USDC landing.
 */
export function judgeMainnetSettlement(txs: PokeTx[], status: OneClickStatus, ledger: LedgerUpdate[]): Judged {
  const S = MAINNET_SETTLEMENT;
  const [register, fund, pay] = txs;
  const { method, args } = pay ? parseArgs(pay) : { method: undefined, args: {} };
  const moved = pay
    ? (eventsBy(pay, S.intents).find((e) => e.standard === "nep245" && e.event === "mt_transfer")?.data?.[0] as { old_owner_id?: string; new_owner_id?: string; token_ids?: string[]; amounts?: string[] } | undefined)
    : undefined;
  const minted = fund ? (eventsBy(fund, S.intents).find((e) => e.event === "mt_mint")?.data?.[0] as { owner_id?: string; amounts?: string[] } | undefined) : undefined;
  const d = status.swapDetails ?? {};
  const credit = ledger.find((u) => u.hash === S.hlCredit);
  const ok = (tx?: PokeTx) => tx !== undefined && tx.status?.Failure === undefined && failedReceipts(tx) === 0;
  const facts: [string, string][] = [
    ["Paid by", `${pay?.transaction?.signer_id ?? "?"}: ${method ?? "?"} on ${pay?.transaction?.receiver_id ?? "?"}`],
    ["Transfer inside intents.near", moved ? `${moved.amounts?.[0] ?? "?"} of ${moved.token_ids?.[0] ?? "?"} to ${moved.new_owner_id ?? "?"}` : "no mt_transfer"],
    ["Funded first", minted ? `${minted.amounts?.[0] ?? "?"} minted to ${minted.owner_id ?? "?"} on intents.near` : "?"],
    ["1Click's status", `${status.status ?? "?"}: ${d.amountIn ?? "?"} in, ${d.amountOutFormatted ?? d.amountOut ?? "?"} USDC out, ${d.refundedAmount ?? "?"} refunded`],
    ["Hyperliquid's ledger", credit ? `${credit.delta?.type ?? "?"} of ${credit.delta?.amount ?? "?"} ${credit.delta?.token ?? ""} to ${credit.delta?.destination ?? "?"} at ${new Date(credit.time ?? 0).toISOString()}` : "no matching entry"],
    ["Transactions", `${S.registerTx.slice(0, 8)}… ${ok(register) ? "ok" : "?"}, ${S.fundTx.slice(0, 8)}… ${ok(fund) ? "ok" : "?"}, ${S.payTx.slice(0, 8)}… ${ok(pay) ? "ok" : "?"}`],
  ];
  const fail = (finding: string): Judged => ({ verdict: "failed", finding, facts });
  if (!ok(register) || !ok(fund) || !ok(pay)) return fail("One of the three transactions didn't succeed.");
  if (fund?.transaction?.signer_id !== S.account || minted?.owner_id !== S.account || minted.amounts?.[0] !== S.amountIn) return fail("The account didn't put 3 USDC into its intents.near balance.");
  if (pay?.transaction?.signer_id !== S.account || pay.transaction.receiver_id !== S.intents || method !== "mt_transfer") return fail("The payment isn't an mt_transfer on intents.near from the check's account.");
  if (args.receiver_id !== S.depositAddress || args.token_id !== `nep141:${S.usdc}` || args.amount !== S.amountIn) return fail("The payment's arguments aren't 3 USDC to the quote's deposit address.");
  if (moved?.old_owner_id !== S.account || moved.new_owner_id !== S.depositAddress || moved.amounts?.[0] !== S.amountIn) return fail("intents.near logged no such transfer.");
  if (status.status !== "SUCCESS" || d.amountIn !== S.amountIn || d.amountOut !== S.amountOut || d.refundedAmount !== "0" || !d.nearTxHashes?.includes(S.payTx)) {
    return fail("1Click doesn't report this payment as settled in full.");
  }
  // destinationDex "" is the main perps dex: the credit counts as margin.
  if (credit?.delta?.destination !== S.hlAddress || credit.delta.amount !== "2.683794" || credit.delta.token !== "USDC" || credit.delta.destinationDex !== "") {
    return fail("Hyperliquid's ledger doesn't show the USDC landing in the perps balance.");
  }
  return {
    verdict: "proven",
    finding:
      "1Click settles the v3 payout path on mainnet. A plain account, not the v3 vault, paid 3 USDC held inside intents.near to a live 1Click INTENTS deposit address with the mt_transfer call the vault makes, without the memo the vault adds; 1Click reports SUCCESS with nothing refunded; and Hyperliquid's own ledger shows 2.683794 USDC landing in the recipient's perps balance, the 0.3153 USDC flat fee and about 0.03% taken. The v3 vault itself so far runs on testnet only.",
    facts,
  };
}
