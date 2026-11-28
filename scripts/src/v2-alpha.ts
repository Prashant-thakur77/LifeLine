/**
 * Lifeline v2-alpha on NEAR testnet: a keyless vault, its rescue-only keeper, and one test
 * rescue (research/v2/RESULTS.md). Testnet only: every account must end in .testnet.
 *
 *   pnpm v2-alpha check                  read back the vault, its reserve, rescues and both accounts' keys
 *   pnpm v2-alpha keeper | fund | policy | deposit | rescue    one transaction each, as run on 2026-11-28
 *
 * Before these, near-cli-rs made the vault: create-account (2.6 NEAR from USER), a deploy of
 * the hash-checked wasm with the `new` call below, then delete-keys of its only key. Keys
 * come from ~/.near-credentials/testnet (USER, KEEPER) and .env (TESTNET_QUOTE_SIGNER_KEY),
 * and are never printed.
 */
import { randomBytes } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { connectNear, createNearVault, signTestnetQuote } from "@lifeline/keeper";
import { Account, actions, JsonRpcProvider, KeyPair, teraToGas, type KeyPairString } from "near-api-js";

export const RPC = "https://test.rpc.fastnear.com";
export const USER = "soham-lifeline.testnet";
export const VAULT = "vault-v2.soham-lifeline.testnet";
export const KEEPER = "keeper-v2.soham-lifeline.testnet";
export const USDC = "usdc.lifeline-team.testnet";
/** The reproducible build of commit 37e98488, the code every Lifeline vault runs. */
export const CODE_HASH = "FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq";
/** What vault.lifeline-team.testnet was initialised with: the stand-in USDC and the team's stand-in quote key. */
export const INIT_ARGS = { tokens: [USDC], quote_signer: "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U" };
const NEAR = 10n ** 24n;
/** 10 test USDC (6 decimals) into the reserve; 2 per rescue, as in the latency benchmark. */
export const DEPOSIT = "10000000";
export const RESCUE = "2000000";
/** The test USDC's storage_balance_bounds on testnet. */
const STORAGE = 1_250_000_000_000_000_000_000n;
/** keeper-v2's NEAR and its one key's gas allowance. A rescue reserves about 0.101 NEAR of gas up front. */
export const KEEPER_FUNDING = NEAR / 10n;
export const KEEPER_ALLOWANCE = NEAR / 4n;

/** alice's policy on the testnet vault, naming keeper-v2. The payout address is a placeholder: nothing reaches Hyperliquid. */
export const POLICY = {
  hl_address: "0x1111111111111111111111111111111111111111",
  keeper: KEEPER,
  warn: 1.8,
  trigger: 1.5,
  target: 2.0,
  max_per_rescue: "25000000",
  max_per_day: "50000000",
  cooldown_sec: 30,
};

/** Refuses anything that isn't testnet, before a key is read. */
export function assertTestnet(rpc: string, accounts: string[]): void {
  if (!/^https:\/\/[^/]*test[^/]*\//.test(`${rpc}/`)) throw new Error(`${rpc} isn't a testnet RPC`);
  for (const id of accounts) if (!id.endsWith(".testnet")) throw new Error(`${id} isn't a testnet account`);
}

/** The keeper's one key: it can call `rescue` on this vault and nothing else, with a gas allowance. */
export const keeperKeyAction = (publicKey: ReturnType<KeyPair["getPublicKey"]>) => actions.addFunctionCallAccessKey(publicKey, VAULT, ["rescue"], KEEPER_ALLOWANCE);

const CREDS = join(homedir(), ".near-credentials", "testnet");
const credentialsKey = (account: string) => JSON.parse(readFileSync(join(CREDS, `${account}.json`), "utf8")).private_key as KeyPairString;
function envValue(name: string): string {
  const file = new URL("../../.env", import.meta.url);
  if (!existsSync(file)) return "";
  return readFileSync(file, "utf8").match(new RegExp(`^${name}=(.*)$`, "m"))?.[1]?.trim() ?? "";
}

const provider = new JsonRpcProvider({ url: RPC });
const view = (contractId: string, method: string, args: Record<string, unknown>) => provider.callFunction({ contractId, method, args }) as Promise<unknown>;

async function send(signer: string, receiverId: string, list: ReturnType<typeof actions.transfer>[]) {
  const account = new Account(signer, provider, credentialsKey(signer));
  const result = await account.signAndSendTransaction({ receiverId, actions: list, waitUntil: "FINAL", throwOnFailure: false });
  const status = result.status as { Failure?: unknown; SuccessValue?: string } | string;
  const failures = result.receipts_outcome.filter((o) => typeof o.outcome.status === "object" && "Failure" in o.outcome.status);
  const ok = !(typeof status === "object" && status.Failure !== undefined) && failures.length === 0;
  console.log(`  tx ${result.transaction.hash}: ${ok ? "ok" : "FAILED"}`);
  console.log(`  https://testnet.nearblocks.io/txns/${result.transaction.hash}`);
  for (const o of result.receipts_outcome) for (const log of o.outcome.logs) console.log(`  log [${o.outcome.executor_id}] ${log}`);
  if (!ok) throw new Error(JSON.stringify(typeof status === "object" && status.Failure ? status.Failure : failures[0]!.outcome.status));
}

const STEPS: Record<string, () => Promise<void>> = {
  /** Makes keeper-v2 with ONE key, rescue-only on the vault. Its new key goes to the keychain, not the screen. */
  async keeper() {
    const file = join(CREDS, `${KEEPER}.json`);
    if (existsSync(file)) throw new Error(`${file} exists already`);
    const pair = KeyPair.fromRandom("ed25519");
    writeFileSync(file, JSON.stringify({ account_id: KEEPER, public_key: pair.getPublicKey().toString(), private_key: pair.toString() }));
    console.log(`  keeper key ${pair.getPublicKey().toString()} saved to ${file}`);
    await send(USER, KEEPER, [actions.createAccount(), actions.transfer(KEEPER_FUNDING), keeperKeyAction(pair.getPublicKey())]);
  },

  /** Registers the vault with the test USDC, and mints 10 to the user (the stand-in's mint is open and registers the account). */
  async fund() {
    await send(USER, USDC, [
      actions.functionCall("storage_deposit", { account_id: VAULT, registration_only: true }, teraToGas(30), STORAGE),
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

  /** The latency benchmark's testnet rescue (src/latency.ts), pointed at this vault and keeper. */
  async rescue() {
    const client = connectNear({ rpcUrl: RPC, vaultId: VAULT, keeperAccountId: KEEPER, keeperKey: credentialsKey(KEEPER) });
    const vault = createNearVault(client, { keeperAccountId: KEEPER });
    const policy = await vault.getPolicy(USER);
    if (policy === null) throw new Error(`${USER}'s policy doesn't name ${KEEPER}`);
    const [token] = (await client.view("get_tokens", {})) as string[];
    if (token === undefined) throw new Error("the vault lists no token");
    const signer = envValue("TESTNET_QUOTE_SIGNER_KEY");
    if (!signer) throw new Error("set TESTNET_QUOTE_SIGNER_KEY in .env, the key the testnet vaults trust in place of 1Click's");
    const depositAddress = randomBytes(32).toString("hex");
    const quote = signTestnetQuote({ key: signer, user: USER, token, amount: RESCUE, recipient: policy.hlAddress, depositAddress });
    const quoteId = `v2-alpha-${Date.now()}`;
    console.log(`  ${RESCUE} of ${token} to deposit address ${depositAddress}, quote_id ${quoteId}`);
    const start = performance.now();
    const { txHash } = await vault.rescue({ user: USER, token, amount: RESCUE, depositAddress, recipient: policy.hlAddress, quoteId, quote: quote.payload, signature: quote.signature });
    console.log(`  rescue tx ${txHash}: the vault answered true in ${((performance.now() - start) / 1000).toFixed(2)} s`);
  },

  async check() {
    const account = (await provider.query({ request_type: "view_account", finality: "final", account_id: VAULT })) as unknown as { code_hash: string };
    console.log(`  code hash: ${account.code_hash} (${account.code_hash === CODE_HASH ? "the expected build" : "NOT the expected build"})`);
    for (const [method, args] of [
      ["get_config", {}],
      ["get_policy", { user: USER }],
      ["get_reserve", { user: USER }],
      ["get_rescue_count", { user: USER }],
      ["get_rescues", { user: USER, from: 0, limit: 10 }],
    ] as const) console.log(`  ${method}: ${JSON.stringify(await view(VAULT, method, args))}`);
    for (const id of [VAULT, KEEPER]) {
      const keys = (await provider.query({ request_type: "view_access_key_list", finality: "final", account_id: id })) as unknown as { keys: unknown[] };
      console.log(`  ${id}: ${keys.keys.length} keys ${JSON.stringify(keys.keys)}`);
    }
  },
};

if (process.argv[1]?.endsWith("v2-alpha.ts")) {
  assertTestnet(RPC, [USER, VAULT, KEEPER, USDC]);
  const run = STEPS[process.argv[2] ?? ""];
  if (!run) {
    console.error(`usage: pnpm v2-alpha ${Object.keys(STEPS).join(" | ")}`);
    process.exit(1);
  }
  await run();
}
