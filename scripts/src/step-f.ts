/**
 * Step F, prepared and not run: Lifeline's v3 vault (contracts/vault-intents), keyless, on NEAR
 * mainnet. The plan is scripts/step-f/README.md.
 *
 *   pnpm step-f [--wasm <path>]          the dry run (the default): reads mainnet, checks every input,
 *                                        prints each step's NEAR and USDC
 *   pnpm step-f --dry [--wasm <path>]    the same
 *   pnpm step-f --send                   refused: Soham approves step F after reading the dry run
 *
 * The dry run signs nothing and reads no key; it only says whether one is saved.
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { ONE_CLICK_QUOTE_SIGNER, isSignedBy1Click } from "@lifeline/intents";
import { JsonRpcProvider, baseEncode } from "near-api-js";
import { INTENTS, NEVER, ONE_CLICK, USDC_ASSET, USDC_TOKEN, quoteRequest } from "./settlement";
import { INTENTS_CODE_HASH, PROGRAM_SHA256, PROGRAM_URL as TESTNET_PROGRAM_URL, SETUP as TESTNET_SETUP } from "./v3";

export const RPC = "https://free.rpc.fastnear.com";
/** The team's mainnet account. It creates the vault, registers it on both tokens and uploads the program. */
export const PARENT = "lifeline-hq.near";
export const VAULT = `vault-v3.${PARENT}`;
export const WNEAR_TOKEN = "wrap.near";
export const ASSETS = [USDC_ASSET, `nep141:${WNEAR_TOKEN}`];
export const OUTLAYER = "outlayer.near";
export const OUTLAYER_OPERATOR = "worker.outlayer.near";
export const HL_API = "https://api.hyperliquid.xyz";
/** The program testnet's v3d runs: with no secret it runs in mainnet mode and trusts only 1Click's key. */
export const PROGRAM_BYTES = 569_773;
export const PROGRAM_PATH = `${PROGRAM_SHA256}.wasm`;
/** The vault's size when no --wasm is given: the reproducible build testnet's v3d runs (f3313fc). */
export const VAULT_WASM_BYTES = 347_864;
export const SOURCESCAN_REGISTRY = "v2-verifier.sourcescan.near";
export const SOURCESCAN_API = "https://api-v2.sourcescan.dev";
/** Public: the Hyperliquid account of the settlement check, used only as a dry quote's recipient. */
export const DRY_QUOTE_HL = "0x1311b80F726cfA860b948037b455882713908De0";

const NEAR = 10n ** 24n;
const TGAS = 10n ** 12n;
/**
 * What a poker attaches at least: 0.05 NEAR, the floor the vault's own setup check holds every v3 vault
 * to (contracts/vault-intents/src/program.rs, MIN_POKE_DEPOSIT). Fixed forever once the vault is keyless.
 */
export const POKE_MIN_DEPOSIT = 50_000_000_000_000_000_000_000n;
/** What the vault keeps of each poke for its records (contracts/vault-intents/src/poke.rs, POKE_HELD); OutLayer gets the rest. */
export const POKE_HELD = 3_000_000_000_000_000_000_000n;
/** A new account with one full-access key stores 182 bytes (lifeline-hq.near, 3 December 2026). */
export const ACCOUNT_BYTES = 182;
/** Room for the vault's own state; v3d used 2,055 bytes beyond its code after two rescues. */
export const STATE_BYTES = 2_500;
/** Left above storage and the vault's own two transactions, which it pays for from this funding. */
export const FUNDING_BUFFER = NEAR / 20n;
export const TOKEN_STORAGE = 1_250_000_000_000_000_000_000n;

/** FastFS serves `https://{signer}.fastfs.io/{receiver}/{path}` on mainnet, `test.fastfs.io/{signer}/…` on testnet. */
export function fastfsUrl(network: "mainnet" | "testnet", signer: string, receiver: string, path: string): string {
  if (network === "testnet") return `https://test.fastfs.io/${signer}/${receiver}/${path}`;
  // The certificate is *.near.fastfs.io: a sub-account's name (a.b.near) fails TLS (checked 3 December 2026).
  if (!/^[a-z\d_-]+\.near$/.test(signer)) throw new Error(`${signer} isn't a top-level .near account, so FastFS can't serve its files over https`);
  return `https://${signer}.fastfs.io/${receiver}/${path}`;
}

/** The mainnet upload, then testnet's served copy of the same bytes as a mirror; the worker checks the hash. */
export const PROGRAM_URLS = [fastfsUrl("mainnet", PARENT, OUTLAYER, PROGRAM_PATH), TESTNET_PROGRAM_URL];

export const SETUP = {
  outlayer: OUTLAYER,
  program: { sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: PROGRAM_URLS },
  limits: TESTNET_SETUP.limits,
  hl_api: HL_API,
  secrets_ref: null,
  poke_min_deposit: POKE_MIN_DEPOSIT.toString(),
};
export const INIT_ARGS = { intents: INTENTS, assets: ASSETS, quote_signer: ONE_CLICK_QUOTE_SIGNER, setup: SETUP };

/** FastFS's upload: Borsh of a Simple file (0), its path, Some (1) MIME type, and the bytes. */
export function fastfsPayload(path: string, mime: string, bytes: Uint8Array): Uint8Array {
  const str = (s: string) => [...u32(Buffer.byteLength(s)), ...Buffer.from(s)];
  const u32 = (n: number) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return [...b]; };
  return Uint8Array.from([0, ...str(path), 1, ...str(mime), ...u32(bytes.length), ...bytes]);
}

/** Only the dry run exists until Soham approves step F after reading its results. */
export function readMode(argv: string[]): { wasm: string | null } {
  if (argv.includes("--send")) throw new Error("step F --send is locked: Soham approves step F after reading the dry run's results, and the lock comes off in its own reviewed PR");
  const known = new Set(["--dry", "--wasm"]);
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--wasm") { i++; continue; }
    if (!known.has(argv[i]!)) throw new Error(`usage: pnpm step-f [--dry] [--wasm <path>], not ${argv[i]}`);
  }
  const at = argv.indexOf("--wasm");
  if (at >= 0 && !argv[at + 1]) throw new Error("--wasm needs a path");
  return { wasm: at >= 0 ? argv[at + 1]! : null };
}

type Fee = { execution: number; send_not_sir: number; send_sir: number };
export type Costs = { receipt: Fee; createAccount: Fee; transfer: Fee; addFullKey: Fee; deleteKey: Fee; deploy: Fee; deployPerByte: Fee; call: Fee; callPerByte: Fee };
export type Action =
  | { kind: "create" | "transfer" | "add-key" | "delete-key" }
  | { kind: "deploy"; bytes: number }
  | { kind: "call"; method: string; argsBytes: number; gas: bigint };

/** The gas a transaction burns by size alone: sending and executing its receipt and actions. Contract code adds at most each call's prepaid gas. */
export function actionGas(costs: Costs, actions: Action[], sir: boolean): bigint {
  const both = (f: Fee, n = 1) => (BigInt(sir ? f.send_sir : f.send_not_sir) + BigInt(f.execution)) * BigInt(n);
  let gas = both(costs.receipt);
  for (const a of actions) {
    if (a.kind === "create") gas += both(costs.createAccount);
    else if (a.kind === "transfer") gas += both(costs.transfer);
    else if (a.kind === "add-key") gas += both(costs.addFullKey);
    else if (a.kind === "delete-key") gas += both(costs.deleteKey);
    else if (a.kind === "deploy") gas += both(costs.deploy) + both(costs.deployPerByte, a.bytes);
    else if (a.kind === "call") gas += both(costs.call) + both(costs.callPerByte, Buffer.byteLength(a.method) + a.argsBytes);
  }
  return gas;
}

export type Step = { id: string; what: string; signer: string; receiver: string; actions: Action[]; deposit: bigint; usdc: bigint; charge?: bigint };
export type Priced = Step & { gas: bigint; spent: bigint; held: bigint };

/** Every transaction of step F. The vault pays its own two from its funding, which covers its storage too. */
/**
 * Gas is bought at the higher of the gas price and the protocol's purchase floor (min_gas_purchase_price,
 * 1e9 on 2 December 2026, ten times the 1e8 gas price) and what isn't burnt is refunded, so a signer
 * must hold that much while a transaction runs, and spends at most the burnt part at the gas price.
 * Creating an account also costs the protocol's account_creation_charge.
 */
export function plan(p: { costs: Costs; gasPrice: bigint; purchasePrice: bigint; accountCreationCharge: bigint; storagePerByte: bigint; wasmBytes: number; programBytes: number }): { steps: Priced[]; funding: bigint; storage: bigint } {
  const holdPrice = p.purchasePrice > p.gasPrice ? p.purchasePrice : p.gasPrice;
  const price = (s: Step): Priced => {
    const sir = s.signer === s.receiver;
    const prepaid = s.actions.reduce((sum, a) => sum + (a.kind === "call" ? a.gas : 0n), 0n);
    const gas = actionGas(p.costs, s.actions, sir) + prepaid;
    const charge = s.charge ?? 0n;
    return { ...s, gas, spent: s.deposit + charge + gas * p.gasPrice, held: s.deposit + charge + gas * holdPrice };
  };
  const initBytes = Buffer.byteLength(JSON.stringify(INIT_ARGS));
  const payload = 1 + 4 + Buffer.byteLength(PROGRAM_PATH) + 1 + 4 + Buffer.byteLength("application/wasm") + 4 + p.programBytes;
  const deploy = price({ id: "F4", what: "deploy the reproducible build and call new", signer: VAULT, receiver: VAULT, actions: [{ kind: "deploy", bytes: p.wasmBytes }, { kind: "call", method: "new", argsBytes: initBytes, gas: 100n * TGAS }], deposit: 0n, usdc: 0n });
  const keyless = price({ id: "F7", what: "delete the vault's only key", signer: VAULT, receiver: VAULT, actions: [{ kind: "delete-key" }], deposit: 0n, usdc: 0n });
  const storage = BigInt(ACCOUNT_BYTES + p.wasmBytes + STATE_BYTES) * p.storagePerByte;
  const funding = storage + deploy.held + keyless.held + FUNDING_BUFFER;
  const register = (token: string) => price({ id: "F2", what: `register the vault on ${token}`, signer: PARENT, receiver: token, actions: [{ kind: "call", method: "storage_deposit", argsBytes: Buffer.byteLength(JSON.stringify({ account_id: VAULT, registration_only: true })), gas: 10n * TGAS }], deposit: TOKEN_STORAGE, usdc: 0n });
  const steps = [
    price({ id: "F1", what: "create the vault account, fund it, give it one full-access key", signer: PARENT, receiver: VAULT, actions: [{ kind: "create" }, { kind: "transfer" }, { kind: "add-key" }], deposit: funding, usdc: 0n, charge: p.accountCreationCharge }),
    register(USDC_TOKEN),
    register(WNEAR_TOKEN),
    // A FastFS upload is a call to a method OutLayer doesn't have: it fails on purpose, and FastFS reads its arguments.
    price({ id: "F3", what: "upload the program to FastFS", signer: PARENT, receiver: OUTLAYER, actions: [{ kind: "call", method: "__fastdata_fastfs", argsBytes: payload, gas: TGAS / 1000n }], deposit: 0n, usdc: 0n }),
    deploy,
    { id: "F5", what: "read back code hash, get_config, get_program, contract_source_metadata", signer: "-", receiver: VAULT, actions: [], deposit: 0n, usdc: 0n, gas: 0n, spent: 0n, held: 0n },
    { id: "F6", what: "SourceScan rebuilds the commit and records the match (NearBlocks' Verify button)", signer: "-", receiver: SOURCESCAN_REGISTRY, actions: [], deposit: 0n, usdc: 0n, gas: 0n, spent: 0n, held: 0n },
    keyless,
  ];
  return { steps, funding, storage };
}

/** yoctoNEAR as NEAR with 6 decimals, rounded up so a budget never falls short. */
export function near(yocto: bigint): string {
  const micro = (yocto + 10n ** 18n - 1n) / 10n ** 18n;
  return `${micro / 1_000_000n}.${(micro % 1_000_000n).toString().padStart(6, "0")}`;
}

/** The base58 SHA-256 NEAR reports as an account's code hash. */
export const codeHash = (bytes: Uint8Array) => baseEncode(createHash("sha256").update(bytes).digest());

// ---- the dry run: reads only ----

const provider = new JsonRpcProvider({ url: RPC });
const rpc = async <T>(method: string, params: unknown): Promise<T> => {
  const response = await fetch(RPC, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }), signal: AbortSignal.timeout(20_000) });
  const json = (await response.json()) as { result?: T; error?: unknown };
  if (json.result === undefined) throw new Error(`${method}: ${JSON.stringify(json.error).slice(0, 200)}`);
  return json.result;
};
const view = <T>(contractId: string, method: string, args: Record<string, unknown> = {}) => provider.callFunction({ contractId, method, args }) as Promise<T>;
const account = (id: string) => rpc<{ amount: string; code_hash: string; storage_usage: number }>("query", { request_type: "view_account", finality: "final", account_id: id }).catch(() => null);
const savedKey = (id: string) => existsSync(join(homedir(), ".near-credentials", "mainnet", `${id}.json`));

async function dryRun(wasmPath: string | null) {
  const problems: string[] = [];
  const ok = (good: boolean, line: string, problem?: string) => {
    console.log(`  ${good ? "ok     " : "PROBLEM"} ${line}`);
    if (!good) problems.push(problem ?? line);
  };
  console.log("Step F dry run: reads mainnet only, signs nothing.\n\nInputs");
  ok(!NEVER.includes(VAULT) && !NEVER.includes(PARENT), `the plan never uses ${NEVER.join(" or ")}`);
  const [parent, vault] = await Promise.all([account(PARENT), account(VAULT)]);
  ok(parent !== null, `${PARENT} exists: ${parent ? `${near(BigInt(parent.amount))} NEAR, ${parent.storage_usage} bytes stored` : "no"}`);
  ok(vault === null, `${VAULT} is free`, `${VAULT} already exists`);
  console.log(`  info    keys saved here: ${PARENT} ${savedKey(PARENT) ? "yes" : "no"}, ${VAULT} ${savedKey(VAULT) ? "yes" : "no"} (F1 makes the vault's)`);

  const intents = await account(INTENTS);
  ok(intents?.code_hash === INTENTS_CODE_HASH, `${INTENTS} runs ${intents?.code_hash}, the code testnet's copy runs`);
  for (const token of [USDC_TOKEN, WNEAR_TOKEN]) {
    const bounds = await view<{ min: string }>(token, "storage_balance_bounds");
    ok(BigInt(bounds.min) <= TOKEN_STORAGE, `${token} registration costs ${near(BigInt(bounds.min))} NEAR (planned ${near(TOKEN_STORAGE)})`);
  }

  const [paused, config, pricing] = await Promise.all([view<boolean>(OUTLAYER, "is_paused"), view<string[]>(OUTLAYER, "get_config"), view<string[]>(OUTLAYER, "get_pricing")]);
  ok(paused === false, `${OUTLAYER} is not paused`);
  ok(config[1] === OUTLAYER_OPERATOR, `${OUTLAYER} takes results only from ${config[1]}`);
  const estimate = BigInt(await view<string>(OUTLAYER, "estimate_execution_cost", { resource_limits: SETUP.limits, input_len: 1024, output_len: 2048 }));
  const forwarded = POKE_MIN_DEPOSIT - POKE_HELD;
  ok(estimate <= forwarded, `OutLayer's estimate for a run (2,048-byte answer) is ${near(estimate)} NEAR, under the ${near(forwarded)} the vault forwards from a minimum poke (${near(POKE_MIN_DEPOSIT)} less ${near(POKE_HELD)} it keeps); ${Number((forwarded * 1000n) / estimate) / 1000}x headroom, fixed once the vault is keyless`);
  const max = await view<number[]>(OUTLAYER, "get_max_limits");
  ok(SETUP.limits.max_instructions <= max[0]! && SETUP.limits.max_execution_seconds <= max[1]! && SETUP.limits.max_memory_mb <= max[2]!, `the limits ${SETUP.limits.max_instructions} instructions, ${SETUP.limits.max_execution_seconds} s, ${SETUP.limits.max_memory_mb} MB are within OutLayer's maximum ${JSON.stringify(max)}`);
  console.log(`  info    OutLayer pricing (yoctoNEAR): base ${pricing[0]}, per million instructions ${pricing[1]}, per ms ${pricing[2]}`);

  ok(ONE_CLICK_QUOTE_SIGNER === "ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc", `quote_signer is 1Click's real key ${ONE_CLICK_QUOTE_SIGNER}`);
  const sent = quoteRequest({ account: PARENT, hlAddress: DRY_QUOTE_HL, amount: "3000000", dry: true, nowMs: Date.now() });
  const response = await fetch(`${ONE_CLICK}/v0/quote`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(sent), signal: AbortSignal.timeout(30_000) });
  const quote = (await response.json()) as { quote?: { amountOut?: string }; signature?: string };
  ok(response.ok && isSignedBy1Click(quote as never), `a live dry INTENTS quote (3 USDC to Hyperliquid) is signed by that key: ${response.ok ? `about ${Number(quote.quote?.amountOut ?? 0) / 1e8} USDC out` : `HTTP ${response.status}`}`);

  for (const url of PROGRAM_URLS) {
    const got = await fetch(url, { signal: AbortSignal.timeout(60_000) }).catch(() => null);
    const bytes = got?.ok ? new Uint8Array(await got.arrayBuffer()) : null;
    const hash = bytes ? createHash("sha256").update(bytes).digest("hex") : null;
    if (url === PROGRAM_URLS[0] && !got?.ok) console.log(`  pending ${url}: HTTP ${got?.status ?? "no answer"}; F3 uploads it, and F4 waits until it serves ${PROGRAM_SHA256.slice(0, 8)}…`);
    else ok(hash === PROGRAM_SHA256, `${url} serves ${bytes?.length ?? 0} bytes, SHA-256 ${hash?.slice(0, 8) ?? "-"}…`);
  }

  const record = await view<unknown>(SOURCESCAN_REGISTRY, "get_contract", { account_id: VAULT });
  ok(record === null, `${SOURCESCAN_REGISTRY} has no record for ${VAULT} yet`);
  const sourcescan = await fetch(`${SOURCESCAN_API}/api/contracts/count?networkId=mainnet`, { signal: AbortSignal.timeout(20_000) }).catch(() => null);
  ok(sourcescan?.ok === true, `SourceScan's verifier API answers: ${sourcescan ? `HTTP ${sourcescan.status}, ${JSON.stringify(await sourcescan.json().catch(() => null))}` : "no answer"}`);

  let wasmBytes = VAULT_WASM_BYTES;
  if (wasmPath) {
    const wasm = readFileSync(wasmPath);
    wasmBytes = wasm.length;
    console.log(`  info    ${wasmPath}: ${wasm.length} bytes, code hash ${codeHash(wasm)}`);
  } else {
    console.log(`  info    no --wasm: planned with v3d's ${VAULT_WASM_BYTES} bytes. F4 needs \`cargo near build reproducible-wasm\` of a commit on GitHub's main`);
  }

  const protocol = await rpc<{ runtime_config: { storage_amount_per_byte: string; min_gas_purchase_price?: string; account_creation_charge?: string; transaction_costs: { action_receipt_creation_config: Fee; action_creation_config: Record<string, any> } } }>("EXPERIMENTAL_protocol_config", { finality: "final" });
  const ac = protocol.runtime_config.transaction_costs.action_creation_config;
  const costs: Costs = {
    receipt: protocol.runtime_config.transaction_costs.action_receipt_creation_config,
    createAccount: ac.create_account_cost, transfer: ac.transfer_cost, addFullKey: ac.add_key_cost.full_access_cost, deleteKey: ac.delete_key_cost,
    deploy: ac.deploy_contract_cost, deployPerByte: ac.deploy_contract_cost_per_byte, call: ac.function_call_cost, callPerByte: ac.function_call_cost_per_byte,
  };
  const gasPrice = BigInt((await rpc<{ gas_price: string }>("gas_price", [null])).gas_price);
  const storagePerByte = BigInt(protocol.runtime_config.storage_amount_per_byte);
  const purchasePrice = BigInt(protocol.runtime_config.min_gas_purchase_price ?? "0");
  const accountCreationCharge = BigInt(protocol.runtime_config.account_creation_charge ?? "0");
  const { steps, funding, storage } = plan({ costs, gasPrice, purchasePrice, accountCreationCharge, storagePerByte, wasmBytes, programBytes: PROGRAM_BYTES });

  console.log(`\nCosts at today's gas price (${gasPrice} yoctoNEAR a gas unit, held at ${purchasePrice > gasPrice ? purchasePrice : gasPrice} while a transaction runs), storage price (${near(storagePerByte * 100_000n)} NEAR per 100 kB) and account creation charge (${near(accountCreationCharge)} NEAR)`);
  console.log("  step | signer | what | deposits and charges NEAR | gas Tgas (at most) | spent NEAR (at most) | held while it runs NEAR | USDC");
  for (const s of steps) {
    console.log(`  ${s.id} | ${s.signer} | ${s.what} | ${near(s.deposit + (s.charge ?? 0n))} | ${(Number(s.gas) / 1e12).toFixed(3)} | ${near(s.spent)} | ${near(s.held)} | ${s.usdc}`);
  }
  const parentSteps = steps.filter((s) => s.signer === PARENT);
  const parentSpend = parentSteps.reduce((sum, s) => sum + s.spent, 0n);
  const parentHold = parentSteps.reduce((max, s) => (s.held - s.spent > max ? s.held - s.spent : max), 0n);
  // The parent also keeps its own storage staked: it can't spend below that.
  const parentStake = parent ? BigInt(parent.storage_usage) * storagePerByte : 0n;
  const parentNeeds = parentSpend + parentHold + parentStake;
  const vaultGas = steps.filter((s) => s.signer === VAULT).reduce((sum, s) => sum + s.spent, 0n);
  console.log(`\n  The vault's funding (F1): ${near(funding)} NEAR = storage ${near(storage)} (${ACCOUNT_BYTES} + ${wasmBytes} + ${STATE_BYTES} bytes) + its F4 and F7 holds + ${near(FUNDING_BUFFER)} buffer. F4 and F7 spend about ${near(vaultGas)} of it; the rest stays locked in the keyless vault for storage.`);
  console.log(`  ${PARENT} needs ${near(parentNeeds)} NEAR: ${near(parentSpend)} spent (the funding, the account creation charge, two registrations, the upload) + ${near(parentHold)} held at most while one runs + ${near(parentStake)} its own storage. It has ${parent ? near(BigInt(parent.amount)) : "0"}.`);
  const short = parent ? parentNeeds - BigInt(parent.amount) : parentNeeds;
  if (short > 0n) console.log(`  ${PARENT} is short ${near(short)} NEAR: fund it before --send.`);
  console.log("  USDC: none for any step. A first mainnet rescue later needs a user with a policy (0.05 NEAR) and at least 2 USDC of reserve, outside step F.");
  console.log(`\n${problems.length === 0 ? "No problems found." : `${problems.length} problem(s):\n${problems.map((p) => `  - ${p}`).join("\n")}`}`);
  return problems.length === 0 ? 0 : 1;
}

if (process.argv[1]?.endsWith("step-f.ts")) {
  let code = 1;
  try {
    const mode = readMode(process.argv.slice(2));
    code = await dryRun(mode.wasm);
  } catch (error) {
    console.error(`Stopped: ${error instanceof Error ? error.message : String(error)}`);
    code = 2;
  }
  process.exit(code);
}
