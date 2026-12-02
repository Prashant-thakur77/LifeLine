/**
 * Lifeline v2-beta on NEAR testnet: anyone pokes the vault, a pinned program in a TEE checks
 * the user's Hyperliquid health through OutLayer, and the vault runs the v1 rescue rules on
 * its answer (docs/v2-design.md, docs/v2-status.md). Testnet only.
 *
 *   pnpm v2-beta check            read back the vault: code, program, keys, the user's policy, reserve and pending poke
 *   pnpm v2-beta init-args        print the exact `new_with_program` arguments for E1 (sends nothing)
 *   pnpm v2-beta fund | policy | deposit    E3: the test user's USDC, policy (pokes allowed) and reserve, one transaction each
 *   pnpm v2-beta health           read HL_ADDRESS's cross health on Hyperliquid testnet, as the program reads it (sends nothing)
 *   pnpm v2-beta poke [poker]     one poke of USER's health, sent by POKER (or the named account), unrelated to the vault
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

/** E3's test user. Its Hyperliquid address is a public Hyperliquid testnet trader's, not ours: the
 * program only reads its health, and a rescue's test USDC goes to a NEAR testnet deposit address,
 * so nothing ever reaches Hyperliquid. On 2 December 2026 it read 1.91 across 14 cross positions. */
export const HL_ADDRESS = "0xb3fc8b3db5adf8ee65188cef7d67595366cd2654";
export const HL_TESTNET_API = "https://api.hyperliquid-testnet.xyz";
const NEAR = 10n ** 24n;
/** 10 test USDC (6 decimals) into the reserve, at most 3 per rescue. */
export const DEPOSIT = "10000000";
/** The test USDC's storage_balance_bounds on testnet. */
const USDC_STORAGE = 1_250_000_000_000_000_000_000n;
/**
 * The trigger is 2.5, the vault's highest, set above the account's health on purpose so a poke
 * rescues. The keeper it names, keeper.lifeline-team.testnet, has only a key for `rescue` on the
 * v1 testnet vault, so it can't call this vault: here only a poke can start a rescue.
 */
export const POLICY = {
  hl_address: HL_ADDRESS,
  keeper: "keeper.lifeline-team.testnet",
  warn: 3.0,
  trigger: 2.5,
  target: 3.0,
  max_per_rescue: "3000000",
  max_per_day: "10000000",
  cooldown_sec: 30,
  allow_poke: true,
};

/** Cross health as the program computes it: crossMarginSummary.accountValue / crossMaintenanceMarginUsed. */
export function crossHealth(state: { crossMarginSummary: { accountValue: string }; crossMaintenanceMarginUsed: string }): number {
  const margin = Number(state.crossMaintenanceMarginUsed);
  return margin > 0 ? Number(state.crossMarginSummary.accountValue) / margin : Infinity;
}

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

async function send(signer: string, receiverId: string, list: ReturnType<typeof actions.transfer>[]) {
  const account = new Account(signer, provider, credentialsKey(signer));
  const result = await account.signAndSendTransaction({ receiverId, actions: list, waitUntil: "FINAL", throwOnFailure: false });
  const failed = result.receipts_outcome.some((o) => typeof o.outcome.status === "object" && "Failure" in o.outcome.status);
  console.log(`  tx https://testnet.nearblocks.io/txns/${result.transaction.hash}: ${failed ? "FAILED" : "ok"}`);
  for (const o of result.receipts_outcome) for (const log of o.outcome.logs) console.log(`  log [${o.outcome.executor_id}] ${log}`);
  if (failed) throw new Error("a receipt failed");
}

const STEPS: Record<string, () => Promise<void>> = {
  /** Registers the vault with the test USDC and mints DEPOSIT to the user (the stand-in's mint is open). */
  async fund() {
    await send(USER, USDC, [
      actions.functionCall("storage_deposit", { account_id: VAULT, registration_only: true }, teraToGas(30), USDC_STORAGE),
      actions.functionCall("mint", { account_id: USER, amount: DEPOSIT }, teraToGas(30), 0n),
    ]);
  },

  /** The first set_policy registers the user with the vault: 0.05 NEAR. */
  async policy() {
    await send(USER, VAULT, [actions.functionCall("set_policy", { policy: POLICY }, teraToGas(30), NEAR / 20n)]);
  },

  async deposit() {
    await send(USER, USDC, [actions.functionCall("ft_transfer_call", { receiver_id: VAULT, amount: DEPOSIT, msg: "" }, teraToGas(100), 1n)]);
  },

  async health() {
    type State = Parameters<typeof crossHealth>[0] & { assetPositions: { position: { leverage: { type: string } } }[] };
    const post = async (body: unknown): Promise<any> => (await fetch(`${HL_TESTNET_API}/info`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })).json();
    const state = (await post({ type: "clearinghouseState", user: HL_ADDRESS })) as State;
    const mode = await post({ type: "userAbstraction", user: HL_ADDRESS });
    const cross = state.assetPositions.filter((p) => p.position.leverage.type === "cross").length;
    console.log(`  ${HL_ADDRESS}: health ${crossHealth(state)} (trigger ${POLICY.trigger}), ${cross} cross positions, mode ${JSON.stringify(mode)}`);
  },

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
    const poker = process.argv[3] ?? POKER;
    assertTestnet(RPC, [poker]);
    if (poker === VAULT || poker === USER) throw new Error("the poker must be unrelated to the vault and the user");
    if (!existsSync(join(CREDS, `${poker}.json`))) throw new Error(`no key for ${poker} in ${CREDS}`);
    const account = new Account(poker, provider, credentialsKey(poker));
    console.log(`  poker ${poker}`);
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
