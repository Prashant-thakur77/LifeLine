/**
 * Lifeline v3 on NEAR testnet: reserves held in NEAR Intents (docs/v3-intents.md, step I5).
 * There is no testnet intents.near, so INTENTS is a copy of it: mainnet's exact bytes (code hash
 * BtA1BEFN…othk), initialised with no fee and no roles. Testnet only.
 *
 *   pnpm v3 check                       read back the verifier copy, the vault, the user's reserve and its intents balances
 *   pnpm v3 register | fund | into-intents | policy | deposit | wallet-deposit    the user's set-up, one transaction each
 *   pnpm v3 move                        out of PREVIOUS_VAULT (USDC back to the user's intents account, wNEAR to their NEAR account), into VAULT (USDC by mt_transfer_call, wNEAR from the wallet)
 *   pnpm v3 order usdc|wnear [only]     which asset a rescue spends first (wnear: wNEAR, then USDC)
 *   pnpm v3 health                      the user's Hyperliquid testnet health, as the program reads it
 *   pnpm v3 keyless                     read back VAULT's code hash and program, then delete its one full-access key
 *   pnpm v3 intents-keyless             read back the verifier copy's code hash (mainnet intents.near's), then delete its one key
 *   pnpm v3 new-poker                   a fresh top-level testnet account with no role, made and funded (0.5 NEAR) by FUNDER
 *   pnpm v3 poke [poker]                one poke from an account unrelated to the vault, and how it ended
 *
 * Keys come from ~/.near-credentials/testnet and are never printed.
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { Account, actions, JsonRpcProvider, KeyPair, PublicKey, teraToGas, type KeyPairString } from "near-api-js";
import { assertTestnet } from "./v2-alpha";
import { HL_ADDRESS, HL_TESTNET_API, crossHealth, pokeOutcome, vaultEvents } from "./v2-beta";

export const RPC = "https://test.rpc.fastnear.com";
/** Mainnet intents.near's code, deployed and initialised in one transaction, roles {}, fee 0. */
export const INTENTS = "lifeline-intents.testnet";
export const INTENTS_CODE_HASH = "BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk";
/**
 * The v3 vaults, each on its own account since a vault's program is fixed at init:
 * - lifeline-v3.testnet ran I4's first build: its USDC poke paid a rescue inside the verifier, and
 *   its wNEAR poke showed 1Click refuses an ORIGIN_CHAIN wNEAR pricing quote that refunds wrap.near.
 * - lifeline-v3b.testnet pins I4's fixed program and runs cc04483 (code hash
 *   ec1kkZPf…hqAb, over b42a118's 43MLKqEc…Y1tT, tag v3-testnet-b42a118). It left 0.0689 wNEAR of
 *   dust, which stopped its pokes while wNEAR stood ahead of USDC (R-I7).
 * - PREVIOUS_VAULT, lifeline-v3c.testnet, runs I7's first vault build (d75c032, 45pzmedE…Qa9t) and
 *   pins I7's first program, 5d1be248…97ad, whose FastFS upload was never served: it can't be poked.
 * - VAULT, lifeline-v3d.testnet, runs I7 after the independent review and pins its program, which
 *   passes over dust. Keyless since I9 (7sXSn9pB…): the steps that sign as the vault no longer work.
 */
export const PREVIOUS_VAULT = "lifeline-v3c.testnet";
export const VAULT = "lifeline-v3d.testnet";
/** VAULT runs the reproducible build of f3313fc (contracts/vault-intents, I7 after the review). */
export const VAULT_CODE_HASH = "AfN4ZSyC11f8yNrwPYbZFmD4QmJfNc5e8Lk6RAsMjfcv";
export const OUTLAYER = "outlayer.testnet";
export const USER = "alice.lifeline-team.testnet";
export const POKER = "lifeline-runner.testnet";
/** Creates a fresh poker and sends it its gas money, nothing else: the earlier poker, a faucet account with no role. */
export const FUNDER = POKER;
// A poke prepays 300 Tgas at the pessimistic gas price (about 0.33 NEAR held, most of it refunded).
export const POKER_FUNDING = 500_000_000_000_000_000_000_000n;
export const USDC = "usdc.lifeline-team.testnet";
export const WNEAR = "wrap.testnet";
export const USDC_ASSET = `nep141:${USDC}`;
export const WNEAR_ASSET = `nep141:${WNEAR}`;
export const QUOTE_SIGNER = "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U";

/**
 * I7's program (#90) after the review, built reproducibly from its branch: 569,773 bytes.
 * lifeline-v3b.testnet pins I4's e5725876…34d2 (85ce72e), lifeline-v3.testnet 6bb08be's 97350f6b…942e.
 */
export const PROGRAM_SHA256 = "f29f9c8a03a13de0e04d6d7de39f32a250eead156b08d1ff1b3bc772846ad0cb";
export const PROGRAM_URL = `https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/${PROGRAM_SHA256}.wasm`;
const NEAR = 10n ** 24n;
export const POKE_MIN_DEPOSIT = 30_000_000_000_000_000_000_000n;
const STORAGE = 1_250_000_000_000_000_000_000n;

export const SETUP = {
  outlayer: OUTLAYER,
  program: { sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: [PROGRAM_URL] },
  limits: { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
  hl_api: HL_TESTNET_API,
  /** I7's secret row: the stand-in key, readable only by this build, only for runs this vault requests. */
  secrets_ref: { account_id: "lifeline-team.testnet", profile: "stand-in-v3d" },
  poke_min_deposit: POKE_MIN_DEPOSIT.toString(),
};
export const INIT_ARGS = { intents: INTENTS, assets: [USDC_ASSET, WNEAR_ASSET], quote_signer: QUOTE_SIGNER, setup: SETUP };

/** 13 test USDC: 10 through the user's intents account, 3 straight from the wallet. 2 NEAR wrapped. */
export const USDC_MINT = "13000000";
export const USDC_VIA_INTENTS = "10000000";
export const USDC_FROM_WALLET = "3000000";
export const WNEAR_AMOUNT = (2n * NEAR).toString();

/**
 * The same public Hyperliquid testnet trader as v2-beta's E3, with the trigger set above its health
 * on purpose. Caps in USD: 3 a rescue, 10 a day. Both assets may be spent, USDC first.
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
  rescue_assets: [USDC_ASSET, WNEAR_ASSET],
};

const CREDS = join(homedir(), ".near-credentials", "testnet");
const credentialsKey = (account: string) => JSON.parse(readFileSync(join(CREDS, `${account}.json`), "utf8")).private_key as KeyPairString;
const provider = new JsonRpcProvider({ url: RPC });
const view = (contractId: string, method: string, args: Record<string, unknown> = {}) => provider.callFunction({ contractId, method, args }) as Promise<unknown>;

async function send(signer: string, receiverId: string, list: ReturnType<typeof actions.transfer>[]) {
  const account = new Account(signer, provider, credentialsKey(signer));
  const result = await account.signAndSendTransaction({ receiverId, actions: list, waitUntil: "FINAL", throwOnFailure: false });
  const failed = result.receipts_outcome.some((o) => typeof o.outcome.status === "object" && "Failure" in o.outcome.status);
  console.log(`  tx https://testnet.nearblocks.io/txns/${result.transaction.hash}: ${failed ? "FAILED" : "ok"}`);
  for (const o of result.receipts_outcome) for (const log of o.outcome.logs) console.log(`  log [${o.outcome.executor_id}] ${log.slice(0, 400)}`);
  if (failed) throw new Error("a receipt failed");
  return result;
}

const call = (method: string, args: Record<string, unknown>, tgas: number, deposit: bigint) => actions.functionCall(method, args, teraToGas(tgas), deposit);

type KeyView = { public_key: string; access_key: { permission: unknown } };

/** Everything that must hold before the keyless step deletes the vault's last key; empty means go. */
export function keylessProblems(seen: { codeHash: string; program: unknown; keys: KeyView[]; localKey: string }): string[] {
  const problems: string[] = [];
  if (seen.codeHash !== VAULT_CODE_HASH) problems.push(`code hash ${seen.codeHash}, not the expected ${VAULT_CODE_HASH}`);
  if (JSON.stringify(seen.program) !== JSON.stringify(SETUP)) problems.push("get_program isn't the program this script pins");
  if (seen.keys.length !== 1) problems.push(`the vault has ${seen.keys.length} keys, not exactly 1`);
  else if (seen.keys[0]!.access_key.permission !== "FullAccess") problems.push("its one key isn't a full-access key");
  else if (seen.keys[0]!.public_key !== seen.localKey) problems.push("its one key isn't the key in ~/.near-credentials/testnet");
  return problems;
}

/** The same checks for the verifier copy: still mainnet intents.near's exact code, and one key, ours. */
export function intentsKeylessProblems(seen: { codeHash: string; keys: KeyView[]; localKey: string }): string[] {
  const problems: string[] = [];
  if (seen.codeHash !== INTENTS_CODE_HASH) problems.push(`code hash ${seen.codeHash}, not mainnet intents.near's ${INTENTS_CODE_HASH}`);
  if (seen.keys.length !== 1) problems.push(`the verifier copy has ${seen.keys.length} keys, not exactly 1`);
  else if (seen.keys[0]!.access_key.permission !== "FullAccess") problems.push("its one key isn't a full-access key");
  else if (seen.keys[0]!.public_key !== seen.localKey) problems.push("its one key isn't the key in ~/.near-credentials/testnet");
  return problems;
}

/** A fresh top-level testnet name for a stranger who pokes, from the time it is made. */
export function freshPokerName(nowMs: number): string {
  return `v3d-poker-${new Date(nowMs).toISOString().slice(0, 16).replace(/[-:T]/g, "")}.testnet`;
}

/** Why an account can't be the stranger who pokes; null when it has no role. */
export function pokerRole(poker: string, policy: { keeper: string }): string | null {
  if (poker === VAULT) return "it is the vault";
  if (poker === USER) return "it is the user";
  if (poker === policy.keeper) return "it is the user's keeper";
  if (poker === INTENTS) return "it is the verifier";
  if (poker === SETUP.secrets_ref.account_id) return "it owns the program's secrets";
  return null;
}

const accessKeys = async (id: string) => ((await provider.query({ request_type: "view_access_key_list", finality: "final", account_id: id })) as unknown as { keys: KeyView[] }).keys;

const STEPS: Record<string, () => Promise<void>> = {
  /** The verifier copy and the vault on both tokens, and the user on wNEAR. */
  async register() {
    await send(USER, USDC, [call("storage_deposit", { account_id: INTENTS, registration_only: true }, 10, STORAGE), call("storage_deposit", { account_id: VAULT, registration_only: true }, 10, STORAGE)]);
    await send(USER, WNEAR, [
      call("storage_deposit", { account_id: INTENTS, registration_only: true }, 10, STORAGE),
      call("storage_deposit", { account_id: VAULT, registration_only: true }, 10, STORAGE),
      call("storage_deposit", { account_id: USER, registration_only: true }, 10, STORAGE),
    ]);
  },

  /** Test USDC (the stand-in's mint is open) and wNEAR (wrapped from the user's own NEAR). */
  async fund() {
    await send(USER, USDC, [call("mint", { account_id: USER, amount: USDC_MINT }, 30, 0n)]);
    await send(USER, WNEAR, [call("near_deposit", {}, 10, BigInt(WNEAR_AMOUNT))]);
  },

  /** Into the user's own account on the verifier, as a wallet does: ft_transfer_call with msg "". */
  async "into-intents"() {
    await send(USER, USDC, [call("ft_transfer_call", { receiver_id: INTENTS, amount: USDC_VIA_INTENTS, msg: "" }, 100, 1n)]);
    await send(USER, WNEAR, [call("ft_transfer_call", { receiver_id: INTENTS, amount: WNEAR_AMOUNT, msg: "" }, 100, 1n)]);
  },

  async policy() {
    const registered = (await view(VAULT, "get_policy", { user: USER })) !== null;
    await send(USER, VAULT, [call("set_policy", { policy: POLICY }, 30, registered ? 1n : NEAR / 20n)]);
  },

  /** The native deposit: mt_transfer_call from the user's intents account to the vault. */
  async deposit() {
    await send(USER, INTENTS, [call("mt_transfer_call", { receiver_id: VAULT, token_id: USDC_ASSET, amount: USDC_VIA_INTENTS, msg: "" }, 150, 1n)]);
    await send(USER, INTENTS, [call("mt_transfer_call", { receiver_id: VAULT, token_id: WNEAR_ASSET, amount: WNEAR_AMOUNT, msg: "" }, 150, 1n)]);
  },

  /** The plain-wallet deposit: ft_transfer_call to the vault, which forwards into the verifier. */
  async "wallet-deposit"() {
    await send(USER, USDC, [call("ft_transfer_call", { receiver_id: VAULT, amount: USDC_FROM_WALLET, msg: "" }, 300, 1n)]);
  },

  async move() {
    const reserve = (await view(PREVIOUS_VAULT, "get_reserve", { user: USER })) as Record<string, string>;
    await send(USER, PREVIOUS_VAULT, [call("withdraw", { asset: USDC_ASSET, amount: reserve[USDC_ASSET] }, 100, 1n)]);
    await send(USER, PREVIOUS_VAULT, [call("withdraw", { asset: WNEAR_ASSET, amount: reserve[WNEAR_ASSET], to_near: true }, 150, 1n)]);
    await send(USER, INTENTS, [call("mt_transfer_call", { receiver_id: VAULT, token_id: USDC_ASSET, amount: reserve[USDC_ASSET], msg: "" }, 150, 1n)]);
    await send(USER, WNEAR, [call("ft_transfer_call", { receiver_id: VAULT, amount: reserve[WNEAR_ASSET], msg: "" }, 300, 1n)]);
  },

  async order() {
    const first = process.argv[3] === "wnear" ? [WNEAR_ASSET, USDC_ASSET] : [USDC_ASSET, WNEAR_ASSET];
    const only = process.argv[4] === "only" ? first.slice(0, 1) : first;
    await send(USER, VAULT, [call("set_policy", { policy: { ...POLICY, rescue_assets: only } }, 30, 1n)]);
  },

  async health() {
    const post = async (body: unknown): Promise<any> => (await fetch(`${HL_TESTNET_API}/info`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) })).json();
    const state = await post({ type: "clearinghouseState", user: HL_ADDRESS });
    console.log(`  ${HL_ADDRESS}: health ${crossHealth(state)} (trigger ${POLICY.trigger})`);
  },

  async check() {
    const account = (await provider.query({ request_type: "view_account", finality: "final", account_id: INTENTS })) as unknown as { code_hash: string };
    console.log(`  ${INTENTS} code hash ${account.code_hash} (${account.code_hash === INTENTS_CODE_HASH ? "mainnet intents.near's" : "NOT mainnet's"})`);
    console.log(`  ${INTENTS} has ${(await accessKeys(INTENTS)).length} keys; ${VAULT} has ${(await accessKeys(VAULT)).length}`);
    const vault = (await provider.query({ request_type: "view_account", finality: "final", account_id: VAULT })) as unknown as { code_hash: string };
    console.log(`  ${VAULT} code hash ${vault.code_hash} (${vault.code_hash === VAULT_CODE_HASH ? "the expected build" : "NOT the expected build"})`);
    const program = await view(VAULT, "get_program");
    console.log(`  program as pinned in this script: ${JSON.stringify(program) === JSON.stringify(SETUP) ? "yes" : "NO"}`);
    for (const [method, args] of [["get_config", {}], ["get_policy", { user: USER }], ["get_reserve", { user: USER }], ["get_totals", {}], ["get_rescue_count", { user: USER }], ["get_rescues", { user: USER }], ["get_pending_poke", { user: USER }]] as const) {
      console.log(`  ${method}: ${JSON.stringify(await view(VAULT, method, args))}`);
    }
    for (const asset of [USDC_ASSET, WNEAR_ASSET]) {
      const [vaultHolds, userHolds] = await Promise.all([view(INTENTS, "mt_balance_of", { account_id: VAULT, token_id: asset }), view(INTENTS, "mt_balance_of", { account_id: USER, token_id: asset })]);
      console.log(`  on ${INTENTS}, ${asset}: the vault holds ${vaultHolds}, the user ${userHolds}`);
    }
  },

  /** Reads back what the vault runs, then deletes its one key: from here nobody can change its code or state. */
  async keyless() {
    const [account, program, keys] = await Promise.all([
      provider.query({ request_type: "view_account", finality: "final", account_id: VAULT }) as unknown as Promise<{ code_hash: string }>,
      view(VAULT, "get_program"),
      accessKeys(VAULT),
    ]);
    const localKey = String(JSON.parse(readFileSync(join(CREDS, `${VAULT}.json`), "utf8")).public_key);
    console.log(`  ${VAULT} code hash ${account.code_hash} (${account.code_hash === VAULT_CODE_HASH ? "the expected build" : "NOT the expected build"})`);
    console.log(`  get_program: ${JSON.stringify(program)}`);
    console.log(`  keys before: ${keys.length} (${keys.map((k) => `${k.public_key} ${JSON.stringify(k.access_key.permission)}`).join(", ")})`);
    const problems = keylessProblems({ codeHash: account.code_hash, program, keys, localKey });
    if (problems.length > 0) throw new Error(`not deleting: ${problems.join("; ")}`);
    await send(VAULT, VAULT, [actions.deleteKey(PublicKey.fromString(localKey))]);
    const after = await accessKeys(VAULT);
    console.log(`  keys after: ${after.length}`);
    if (after.length !== 0) throw new Error(`${VAULT} still has ${after.length} keys`);
  },

  /** The verifier copy loses its key too, so the keyless vault rests on nothing anyone can change. */
  async "intents-keyless"() {
    const [account, keys] = await Promise.all([provider.query({ request_type: "view_account", finality: "final", account_id: INTENTS }) as unknown as Promise<{ code_hash: string }>, accessKeys(INTENTS)]);
    const localKey = String(JSON.parse(readFileSync(join(CREDS, `${INTENTS}.json`), "utf8")).public_key);
    console.log(`  ${INTENTS} code hash ${account.code_hash} (${account.code_hash === INTENTS_CODE_HASH ? "mainnet intents.near's" : "NOT mainnet's"})`);
    console.log(`  keys before: ${keys.length} (${keys.map((k) => `${k.public_key} ${JSON.stringify(k.access_key.permission)}`).join(", ")})`);
    const problems = intentsKeylessProblems({ codeHash: account.code_hash, keys, localKey });
    if (problems.length > 0) throw new Error(`not deleting: ${problems.join("; ")}`);
    await send(INTENTS, INTENTS, [actions.deleteKey(PublicKey.fromString(localKey))]);
    const after = await accessKeys(INTENTS);
    console.log(`  keys after: ${after.length}`);
    if (after.length !== 0) throw new Error(`${INTENTS} still has ${after.length} keys`);
  },

  /** A fresh account through the testnet registrar; its key is saved to ~/.near-credentials/testnet and never printed. */
  async "new-poker"() {
    const id = freshPokerName(Date.now());
    assertTestnet(RPC, [id]);
    const pair = KeyPair.fromRandom("ed25519");
    const publicKey = pair.getPublicKey().toString();
    writeFileSync(join(CREDS, `${id}.json`), JSON.stringify({ account_id: id, public_key: publicKey, private_key: pair.toString() }), { mode: 0o600, flag: "wx" });
    await send(FUNDER, "testnet", [call("create_account", { new_account_id: id, new_public_key: publicKey }, 100, POKER_FUNDING)]);
    const made = (await provider.query({ request_type: "view_account", finality: "final", account_id: id })) as unknown as { amount: string; code_hash: string };
    console.log(`  new poker ${id}: ${Number(made.amount) / 1e24} NEAR, code hash ${made.code_hash}; run: pnpm v3 poke ${id}`);
  },

  async poke() {
    const poker = process.argv[3] ?? POKER;
    assertTestnet(RPC, [poker]);
    // The keeper the user named on chain, not this script's copy of the policy.
    const onChain = (await view(VAULT, "get_policy", { user: USER })) as { keeper?: string } | null;
    const role = pokerRole(poker, { keeper: onChain?.keeper ?? POLICY.keeper });
    if (role !== null) throw new Error(`the poker must have no role: ${role}`);
    if (!existsSync(join(CREDS, `${poker}.json`))) throw new Error(`no key for ${poker}`);
    const account = new Account(poker, provider, credentialsKey(poker));
    const start = performance.now();
    const result = await account.signAndSendTransaction({ receiverId: VAULT, actions: [call("poke", { user: USER }, 300, POKE_MIN_DEPOSIT)], waitUntil: "FINAL", throwOnFailure: false });
    const logs = result.receipts_outcome.flatMap((o) => o.outcome.logs.map((line) => ({ executor: o.outcome.executor_id, line })));
    console.log(`  poker ${poker}, tx https://testnet.nearblocks.io/txns/${result.transaction.hash} in ${((performance.now() - start) / 1000).toFixed(1)} s`);
    const events = vaultEvents(logs, VAULT);
    for (const e of events) console.log(`  ${e.event}: ${JSON.stringify(e.data)}`);
    console.log(`  outcome: ${pokeOutcome(events)}`);
    const rescue = events.find((e) => e.event === "rescue")?.data;
    if (rescue) {
      const held = await view(INTENTS, "mt_balance_of", { account_id: String(rescue.deposit_address), token_id: String(rescue.asset) });
      console.log(`  ${rescue.deposit_address} holds ${held} of ${rescue.asset} on ${INTENTS}`);
    }
    const requested = logs.find((l) => l.executor === OUTLAYER && l.line.includes("execution_requested"));
    const id = requested?.line.match(/request_id\\?":(\d+)/)?.[1];
    if (id) console.log(`  attestation: outlayer-verify tx ${result.transaction.hash} --network testnet --api https://testnet-api.outlayer.ai (request ${id})`);
  },
};

if (process.argv[1]?.endsWith("v3.ts")) {
  assertTestnet(RPC, [INTENTS, PREVIOUS_VAULT, VAULT, OUTLAYER, USER, POKER, USDC, WNEAR]);
  const run = STEPS[process.argv[2] ?? ""];
  if (!run) {
    console.error(`usage: pnpm v3 ${Object.keys(STEPS).join(" | ")}`);
    process.exit(1);
  }
  await run();
}
