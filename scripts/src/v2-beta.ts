/**
 * Lifeline v2-beta on NEAR testnet: anyone pokes the vault, a pinned program in a TEE checks
 * the user's Hyperliquid health through OutLayer, and the vault runs the v1 rescue rules on
 * its answer (docs/v2-design.md, docs/v2-status.md). Testnet only.
 *
 *   pnpm v2-beta check            read back the vault: code, program, keys, the user's policy, reserve and pending poke
 *   pnpm v2-beta init-args        print the exact `new_with_program` arguments for E1 (sends nothing)
 *   pnpm v2-beta poke             one poke of USER's health, sent by POKER, an account unrelated to the vault
 *
 * Keys come from ~/.near-credentials/testnet and are never printed.
 */
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { Account, actions, JsonRpcProvider, teraToGas, type KeyPairString } from "near-api-js";
import { assertTestnet } from "./v2-alpha";

export const RPC = "https://test.rpc.fastnear.com";
/** Fixed by B2: the stand-in key's secret only reaches runs this account requests. */
export const VAULT = "lifeline-v2beta.testnet";
export const OUTLAYER = "outlayer.testnet";
export const USER = "alice.lifeline-team.testnet";
/** Pays for pokes; nothing ties it to the vault or the user. */
export const POKER = "lifeline-runner.testnet";
export const USDC = "usdc.lifeline-team.testnet";
export const QUOTE_SIGNER = "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U";

/** The program, built with programs/health-check/build-reproducible.sh (B1, Rust 1.96). */
export const PROGRAM_SHA256 = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b";
export const PROGRAM_URL = `https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/${PROGRAM_SHA256}.wasm`;
/** B6: about 0.0012 NEAR charged per run; this covers OutLayer's deposit for these limits and the held part. */
export const POKE_MIN_DEPOSIT = 30_000_000_000_000_000_000_000n;
export const POKE_GAS = teraToGas(300);

/** What `new_with_program` takes, exactly as contracts/vault/src/program.rs checks it. */
export const SETUP = {
  outlayer: OUTLAYER,
  program: { sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: [PROGRAM_URL] },
  limits: { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
  hl_api: "https://api.hyperliquid-testnet.xyz",
  secrets_ref: { account_id: "lifeline-team.testnet", profile: "stand-in" },
  poke_min_deposit: POKE_MIN_DEPOSIT.toString(),
};
export const INIT_ARGS = { tokens: [USDC], quote_signer: QUOTE_SIGNER, setup: SETUP };

/** The vault's events, from a transaction's logs. */
export type VaultEvent = { event: string; data: Record<string, unknown> };
export function vaultEvents(logs: { executor: string; line: string }[], vault = VAULT): VaultEvent[] {
  return logs
    .filter((l) => l.executor === vault && l.line.startsWith("EVENT_JSON:"))
    .map((l) => JSON.parse(l.line.slice("EVENT_JSON:".length)) as { standard: string; event: string; data: Record<string, unknown>[] })
    .filter((e) => e.standard === "lifeline")
    .map((e) => ({ event: e.event, data: e.data[0] ?? {} }));
}

/** One line on how a poke ended, from the vault's events. */
export function pokeOutcome(events: VaultEvent[]): string {
  const find = (name: string) => events.find((e) => e.event === name)?.data;
  const rescue = find("rescue");
  if (rescue) return `rescued ${rescue.amount} to ${rescue.deposit_address} (via ${rescue.via ?? "?"}, poked by ${rescue.caller ?? "?"})`;
  const checked = find("health_checked");
  if (checked) return `health checked: ${checked.decision}, health ${checked.health}`;
  for (const [name, why] of [["poke_rescue_refused", "code"], ["poke_answer_rejected", "reason"]] as const) {
    const data = find(name);
    if (data) return `${name}: ${String(data[why])}`;
  }
  for (const name of ["poke_failed", "poke_refused_by_outlayer", "poke_unknown"]) if (find(name)) return name;
  return events.some((e) => e.event === "poke") ? "poked; no settlement in this transaction" : "no poke";
}

const CREDS = join(homedir(), ".near-credentials", "testnet");
const credentialsKey = (account: string) => JSON.parse(readFileSync(join(CREDS, `${account}.json`), "utf8")).private_key as KeyPairString;
const provider = new JsonRpcProvider({ url: RPC });
const view = (method: string, args: Record<string, unknown>) => provider.callFunction({ contractId: VAULT, method, args }) as Promise<unknown>;

const STEPS: Record<string, () => Promise<void>> = {
  async "init-args"() {
    console.log(JSON.stringify(INIT_ARGS, null, 2));
  },

  async check() {
    const account = (await provider.query({ request_type: "view_account", finality: "final", account_id: VAULT })) as unknown as { code_hash: string; amount: string };
    console.log(`  code hash ${account.code_hash}, balance ${(Number(BigInt(account.amount) / 10n ** 18n) / 1e6).toFixed(4)} NEAR`);
    const program = await view("get_program", {});
    console.log(`  get_program: ${JSON.stringify(program)}`);
    console.log(`  program as pinned in this script: ${JSON.stringify(program) === JSON.stringify(SETUP) ? "yes" : "NO, it differs"}`);
    const keys = (await provider.query({ request_type: "view_access_key_list", finality: "final", account_id: VAULT })) as unknown as { keys: unknown[] };
    console.log(`  ${VAULT} has ${keys.keys.length} keys`);
    for (const [method, args] of [
      ["get_config", {}],
      ["get_policy", { user: USER }],
      ["get_reserve", { user: USER }],
      ["get_rescue_count", { user: USER }],
      ["get_pending_poke", { user: USER }],
    ] as const) console.log(`  ${method}: ${JSON.stringify(await view(method, args))}`);
  },

  async poke() {
    if (!existsSync(join(CREDS, `${POKER}.json`))) throw new Error(`no key for ${POKER} in ${CREDS}`);
    const account = new Account(POKER, provider, credentialsKey(POKER));
    const start = performance.now();
    const result = await account.signAndSendTransaction({
      receiverId: VAULT,
      actions: [actions.functionCall("poke", { user: USER }, POKE_GAS, POKE_MIN_DEPOSIT)],
      waitUntil: "FINAL",
      throwOnFailure: false,
    });
    const logs = result.receipts_outcome.flatMap((o) => o.outcome.logs.map((line) => ({ executor: o.outcome.executor_id, line })));
    console.log(`  tx https://testnet.nearblocks.io/txns/${result.transaction.hash} in ${((performance.now() - start) / 1000).toFixed(1)} s`);
    for (const e of vaultEvents(logs)) console.log(`  ${e.event}: ${JSON.stringify(e.data)}`);
    console.log(`  outcome: ${pokeOutcome(vaultEvents(logs))}`);
    const requested = logs.find((l) => l.executor === OUTLAYER && l.line.includes("execution_requested"));
    const id = requested?.line.match(/\\"request_id\\":(\d+)/)?.[1] ?? requested?.line.match(/"request_id":(\d+)/)?.[1];
    if (id) console.log(`  attestation: outlayer-verify tx ${result.transaction.hash} --network testnet --api https://testnet-api.outlayer.ai (request ${id})`);
  },
};

if (process.argv[1]?.endsWith("v2-beta.ts")) {
  assertTestnet(RPC, [VAULT, OUTLAYER, USER, POKER, USDC]);
  const run = STEPS[process.argv[2] ?? ""];
  if (!run) {
    console.error(`usage: pnpm v2-beta ${Object.keys(STEPS).join(" | ")}`);
    process.exit(1);
  }
  await run();
}
