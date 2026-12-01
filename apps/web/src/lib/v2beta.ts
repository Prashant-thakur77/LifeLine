import type { AccessKeyInfo, Judged } from "./verify";

// v2-beta on testnet (docs/v2-status.md): a pinned program in a TEE, run through OutLayer,
// decides a rescue; the vault checks its answer. Each judge here reads what anyone can fetch.

export const V2_PROGRAM = {
  sha256: "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b",
  url: "https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b.wasm",
} as const;
export const V2_VAULT = "lifeline-v2beta.testnet";
export const OUTLAYER_ACCOUNTS = ["outlayer.testnet", "worker.outlayer.testnet"] as const;
export const OUTLAYER_API = "https://testnet-api.outlayer.ai";
/** B3's run, verified with outlayer-verify in B4 (research/v2/b4-attestation-bundle.json). */
export const ATTESTED_RUN = { requestId: 152139, txHash: "3dwZMeN7gFNrWPWAbNF9TxpNVhEAwvBjgYm4xwQH4sKs", caller: "lifeline-runner.testnet" } as const;

const hex = (bytes: ArrayBuffer) => [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
export const sha256Hex = async (bytes: ArrayBuffer) => hex(await crypto.subtle.digest("SHA-256", bytes));

/** The bytes served at the program's URL hash to the pin: OutLayer refuses any other bytes, so this is the code that runs. */
export function judgeProgramBytes(hash: string, size: number): Judged {
  const facts: [string, string][] = [
    ["Pinned SHA-256", V2_PROGRAM.sha256],
    ["SHA-256 of the bytes your browser fetched", hash],
    ["Size", `${size.toLocaleString("en-US")} bytes`],
  ];
  if (hash !== V2_PROGRAM.sha256) return { verdict: "failed", finding: "The file at the program's URL isn't the pinned build.", facts };
  return {
    verdict: "proven",
    finding:
      "Your browser fetched the program and hashed it: these are the pinned bytes, built reproducibly from programs/health-check. OutLayer refuses to run bytes that don't match the hash a request names.",
    facts,
  };
}

export type AttestationRecord = { request_id?: number; transaction_hash?: string; caller_account_id?: string; wasm_hash?: string; executed_wasm_sha256?: string; worker_measurement?: string; tdx_quote?: string };

/** OutLayer's record of B3's run names our program, our transaction and our caller. The Intel proof is outlayer-verify's. */
export function judgeAttestedRun(record: AttestationRecord): Judged {
  const facts: [string, string][] = [
    ["Request", String(record.request_id ?? "?")],
    ["Transaction", record.transaction_hash ?? "?"],
    ["Caller", record.caller_account_id ?? "?"],
    ["Program it names", record.wasm_hash ?? "?"],
    ["Program the worker measured", record.executed_wasm_sha256 ?? "?"],
    ["TDX quote", record.tdx_quote ? `${Math.round((record.tdx_quote.length * 3) / 4).toLocaleString("en-US")} bytes` : "none"],
    ["Check it yourself", `outlayer-verify tx ${ATTESTED_RUN.txHash} --network testnet --api ${OUTLAYER_API}`],
  ];
  const ours =
    record.request_id === ATTESTED_RUN.requestId &&
    record.transaction_hash === ATTESTED_RUN.txHash &&
    record.caller_account_id === ATTESTED_RUN.caller &&
    record.wasm_hash === V2_PROGRAM.sha256 &&
    record.executed_wasm_sha256 === V2_PROGRAM.sha256 &&
    Boolean(record.tdx_quote);
  if (!ours) return { verdict: "failed", finding: "OutLayer's record of that run doesn't name our program, transaction and caller.", facts };
  return {
    verdict: "trusted",
    finding:
      "OutLayer's record of the first run names exactly our program, as the worker measured it, with an Intel TDX quote. This page doesn't check that quote; outlayer-verify does (the command below), and on 2 December 2026 it proved every layer: genuine Intel hardware, an approved worker build, and this exact input and output.",
    facts,
  };
}

/** R1, shown live: who could still change OutLayer's contract or act as its worker. */
export function judgeOutlayerKeys(keys: Record<string, AccessKeyInfo[]>): Judged {
  const facts: [string, string][] = Object.entries(keys).map(([account, list]) => [
    account,
    `${list.filter((k) => k.access_key.permission === "FullAccess").length} full-access, ${list.length} ${list.length === 1 ? "key" : "keys"} in all`,
  ]);
  const full = Object.values(keys).flat().filter((k) => k.access_key.permission === "FullAccess").length;
  return {
    verdict: full === 0 ? "proven" : "trusted",
    finding:
      full === 0
        ? "Neither OutLayer's contract nor its worker account holds a full-access key."
        : "OutLayer's contract and worker accounts still hold full-access keys, so OutLayer's operator could change its contract or report a false answer. That is the trust point left: a false answer can still only send a rescue the vault's own rules allow, to the user's own Hyperliquid address.",
    facts,
  };
}

export type ProgramSetup = { outlayer?: string; program?: { sha256?: string; build_target?: string; urls?: string[] }; hl_api?: string };

/** The vault pins this program, or isn't deployed yet: nothing to check then. */
export function judgeVaultProgram(setup: ProgramSetup | null): Judged | "not deployed" {
  if (setup === null) return "not deployed";
  const facts: [string, string][] = [
    ["Program it pins", setup.program?.sha256 ?? "?"],
    ["OutLayer account", setup.outlayer ?? "?"],
    ["Hyperliquid API", setup.hl_api ?? "?"],
  ];
  if (setup.program?.sha256 !== V2_PROGRAM.sha256 || setup.outlayer !== "outlayer.testnet") {
    return { verdict: "failed", finding: "The v2-beta vault pins a different program or OutLayer account.", facts };
  }
  return { verdict: "proven", finding: "The v2-beta vault sends every poke to OutLayer with exactly this program, fixed when it was set up.", facts };
}
