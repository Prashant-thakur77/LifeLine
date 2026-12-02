import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { ATTESTED_RUN, KEYLESS_POKE, V2_PROGRAM, judgeAttestedRun, judgeKeylessPoke, judgeOutlayerKeys, judgeProgramBytes, judgeVaultProgram, sha256Hex, type PokeTx } from "../src/lib/v2beta";

const record = { request_id: 152139, transaction_hash: ATTESTED_RUN.txHash, caller_account_id: ATTESTED_RUN.caller, wasm_hash: V2_PROGRAM.sha256, executed_wasm_sha256: V2_PROGRAM.sha256, tdx_quote: "AAAA" };
const key = (permission: "FullAccess" | { FunctionCall: { allowance: null; receiver_id: string; method_names: string[] } }) => ({ public_key: "ed25519:x", access_key: { nonce: 1, permission } });

describe("v2-beta checks", () => {
  it("hashes bytes as the browser does", async () => {
    expect(await sha256Hex(new TextEncoder().encode("abc").buffer as ArrayBuffer)).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  });
  it("proves the program only when the fetched bytes hash to the pin", () => {
    expect(judgeProgramBytes(V2_PROGRAM.sha256, 559_967).verdict).toBe("proven");
    expect(judgeProgramBytes("00".repeat(32), 1).verdict).toBe("failed");
  });
  it("trusts OutLayer's record only when it names our run exactly, and never calls it proven", () => {
    expect(judgeAttestedRun(record).verdict).toBe("trusted");
    for (const change of [{ wasm_hash: "ff" }, { executed_wasm_sha256: "ff" }, { caller_account_id: "x.testnet" }, { transaction_hash: "x" }, { tdx_quote: "" }]) {
      expect(judgeAttestedRun({ ...record, ...change }).verdict).toBe("failed");
    }
  });
  it("shows OutLayer's full-access keys as the trust point they are", () => {
    expect(judgeOutlayerKeys({ "outlayer.testnet": [key("FullAccess")], "worker.outlayer.testnet": [key({ FunctionCall: { allowance: null, receiver_id: "outlayer.testnet", method_names: [] } })] }).verdict).toBe("trusted");
    expect(judgeOutlayerKeys({ "outlayer.testnet": [] }).verdict).toBe("proven");
  });
  it("checks the vault's pin, and says nothing before it exists", () => {
    expect(judgeVaultProgram(null)).toBe("not deployed");
    expect(judgeVaultProgram({ outlayer: "outlayer.testnet", program: { sha256: V2_PROGRAM.sha256 } })).toMatchObject({ verdict: "proven" });
    expect(judgeVaultProgram({ outlayer: "evil.testnet", program: { sha256: V2_PROGRAM.sha256 } })).toMatchObject({ verdict: "failed" });
  });
});

const e4 = JSON.parse(readFileSync(new URL("./fixtures/e4-keyless-poke.json", import.meta.url), "utf8")) as PokeTx;
const vault = { code_hash: KEYLESS_POKE.codeHash };
const clone = () => JSON.parse(JSON.stringify(e4)) as PokeTx;

describe("the keyless poke-rescue (E4)", () => {
  it("proves the real E4 transaction on the keyless vault", () => {
    const judged = judgeKeylessPoke(vault, [], e4, "3000000");
    expect(judged.verdict).toBe("proven");
    expect(judged.facts).toContainEqual(["Program OutLayer ran", V2_PROGRAM.sha256]);
  });
  it("fails a vault with a key, another build, or USDC gone from the deposit address", () => {
    expect(judgeKeylessPoke(vault, [key("FullAccess")], e4, "3000000").verdict).toBe("failed");
    expect(judgeKeylessPoke({ code_hash: "x" }, [], e4, "3000000").verdict).toBe("failed");
    expect(judgeKeylessPoke(vault, [], e4, "0").verdict).toBe("failed");
    expect(judgeKeylessPoke(vault, [], e4, null).verdict).toBe("failed");
  });
  it("fails a poke from someone else, another program, a rescue not via poke, or a failed receipt", () => {
    const other = clone();
    other.transaction!.signer_id = "someone.testnet";
    expect(judgeKeylessPoke(vault, [], other, "3000000").verdict).toBe("failed");
    const program = clone();
    for (const o of program.receipts_outcome!) o.outcome!.logs = o.outcome!.logs!.map((l) => l.replaceAll(V2_PROGRAM.sha256, "ff".repeat(32)));
    expect(judgeKeylessPoke(vault, [], program, "3000000").verdict).toBe("failed");
    const v1 = clone();
    for (const o of v1.receipts_outcome!) o.outcome!.logs = o.outcome!.logs!.map((l) => l.replace('"via":"poke"', '"via":"keeper"'));
    expect(judgeKeylessPoke(vault, [], v1, "3000000").verdict).toBe("failed");
    const broken = clone();
    broken.receipts_outcome![1]!.outcome!.status = { Failure: {} };
    expect(judgeKeylessPoke(vault, [], broken, "3000000").verdict).toBe("failed");
  });
});
