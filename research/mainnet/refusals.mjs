// The mainnet refusal lab: five rescue attacks signed by keeper.lifeline-hq.near's only
// key, each of which vault.lifeline-hq.near must refuse. See REFUSALS.md.
//
//   node research/mainnet/refusals.mjs          checks the live state, sends nothing
//   node research/mainnet/refusals.mjs --send   then sends the five attacks, 60 Tgas each
//
// The arguments are refusal-attacks.json, written by the sandbox rehearsal
// (contracts/vault/tests/mainnet_refusals.rs) that refused each one on a copy of this
// vault. It stops before sending if the state differs from what was rehearsed, and stops
// at the first attack that isn't refused exactly as expected or after which the reserve
// or the rescue count moved. Reads MAINNET_KEEPER_PRIVATE_KEY from .env.
import { readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";

const root = new URL("../../", import.meta.url);
// near-api-js 7.4.0, the version the repo's scripts use.
const { Account, actions, JsonRpcProvider, KeyPair, teraToGas } = createRequire(new URL("scripts/package.json", root))("near-api-js");

const RPC = "https://free.rpc.fastnear.com";
const VAULT = "vault.lifeline-hq.near";
const KEEPER = "keeper.lifeline-hq.near";
const KEEPER_PUBLIC_KEY = "ed25519:3gzzTgYKz2AbXDBKSKFr5TucCVLMDPDpiWuFrG1mJU2C";
const USER = "3d6e0c641a8a2504385f51080f0ee3ac0918a487182d37c11246a1ab460cdc6a";
const USDC = "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
const RESERVE = "1148452";
const PAID = "32995b6c1e8ff90b5aa1ce9ff54a0fc752bcb8426c1352cbae70a7ffa4ee4796";
const HL = "0x1311b80f726cfa860b948037b455882713908de0";
const send = process.argv.includes("--send");

const attacks = JSON.parse(readFileSync(new URL("research/mainnet/refusal-attacks.json", root), "utf8"));
const envKey = (name) => {
  const line = readFileSync(new URL(".env", root), "utf8").split(/\r?\n/).find((l) => l.startsWith(`${name}=`));
  if (!line) throw new Error(`${name} isn't in .env`);
  return line.slice(name.length + 1).trim();
};

const provider = new JsonRpcProvider({ url: RPC });
const view = (method, args) => provider.callFunction({ contractId: VAULT, method, args });
const fail = (why) => {
  console.error(`STOPPED: ${why}`);
  process.exit(1);
};

/** Everything the rehearsal assumed, read live. */
async function state() {
  const [policy, reserve, count, rescues, keys, keeper] = await Promise.all([
    view("get_policy", { user: USER }),
    view("get_reserve", { user: USER }),
    view("get_rescue_count", { user: USER }),
    view("get_rescues", { user: USER, from: 0, limit: 10 }),
    provider.viewAccessKeyList({ accountId: KEEPER }),
    provider.viewAccount({ accountId: KEEPER }),
  ]);
  return { policy, reserve, count, rescues, keys: keys.keys, keeperBalance: keeper.amount };
}

function check(s) {
  const p = s.policy;
  if (!p || p.hl_address !== HL || p.keeper !== KEEPER || p.max_per_rescue !== "3000000" || p.max_per_day !== "3000000" || p.paused !== false) fail(`the policy changed: ${JSON.stringify(p)}`);
  if (s.reserve[USDC] !== RESERVE || s.reserve["wrap.near"] !== "0") fail(`the reserve isn't ${RESERVE} USDC: ${JSON.stringify(s.reserve)}`);
  if (s.count !== 1) fail(`the rescue count isn't 1: ${s.count}`);
  if (s.rescues.length !== 1 || s.rescues[0].deposit_address !== PAID || s.rescues[0].refunded !== false) fail("the record of the paid deposit address changed");
  const only = s.keys.length === 1 && s.keys[0].public_key === KEEPER_PUBLIC_KEY && s.keys[0].access_key.permission?.FunctionCall?.receiver_id === VAULT && JSON.stringify(s.keys[0].access_key.permission.FunctionCall.method_names) === '["rescue"]';
  if (!only) fail(`the keeper's keys changed: ${JSON.stringify(s.keys)}`);
}

const before = await state();
check(before);
console.log(`live state matches the rehearsal: policy (cap 3 USDC), reserve ${RESERVE} USDC, 1 rescue paying ${PAID.slice(0, 8)}…, keeper's one key is rescue-only; keeper balance ${(Number(BigInt(before.keeperBalance) / 10n ** 18n) / 1e6).toFixed(6)} NEAR`);

const key = envKey("MAINNET_KEEPER_PRIVATE_KEY");
if (KeyPair.fromString(key).getPublicKey().toString() !== KEEPER_PUBLIC_KEY) fail("MAINNET_KEEPER_PRIVATE_KEY isn't the keeper's rescue key");
if (!send) {
  console.log(`dry: would send ${attacks.map((a) => a.id).join(", ")}. Run with --send to send.`);
  process.exit(0);
}

const keeper = new Account(KEEPER, provider, key);
const results = [];
for (const attack of attacks) {
  const outcome = await keeper.signAndSendTransaction({
    receiverId: VAULT,
    actions: [actions.functionCall("rescue", attack.args, teraToGas(60), 0n)],
    waitUntil: "FINAL",
    throwOnFailure: false,
  });
  const hash = outcome.transaction_outcome.id;
  const all = [outcome.transaction_outcome, ...outcome.receipts_outcome];
  const gasBurnt = all.reduce((sum, o) => sum + BigInt(o.outcome.gas_burnt), 0n);
  const tokensBurnt = all.reduce((sum, o) => sum + BigInt(o.outcome.tokens_burnt), 0n);
  const error = outcome.status?.Failure?.ActionError?.kind?.FunctionCallError?.ExecutionError ?? null;
  const refusal = error?.startsWith("Smart contract panicked: ") ? error.slice("Smart contract panicked: ".length) : error;
  const after = await state();
  const result = { id: attack.id, tx: hash, refused: refusal !== null, refusal, expected: attack.expect, matched: refusal === attack.expect, gas_burnt: gasBurnt.toString(), tokens_burnt: tokensBurnt.toString(), reserve_after: after.reserve[USDC], rescue_count_after: after.count };
  results.push(result);
  console.log(`${attack.id}: ${hash}  ${(Number(gasBurnt) / 1e12).toFixed(2)} Tgas, ${(Number(tokensBurnt) / 1e24).toFixed(6)} NEAR  ${refusal === null ? "NOT REFUSED: " + JSON.stringify(outcome.status) : refusal}`);
  writeFileSync(new URL("research/mainnet/refusals.json", root), JSON.stringify({ vault: VAULT, keeper: KEEPER, user: USER, before: { reserve: before.reserve, rescue_count: before.count }, results }, null, 1) + "\n");
  if (refusal === null) fail(`${attack.id} was NOT refused`);
  if (!result.matched) fail(`${attack.id} was refused for another reason than expected`);
  if (after.reserve[USDC] !== RESERVE || after.count !== 1) fail(`the reserve or rescue count moved after ${attack.id}`);
}
const end = await state();
check(end);
console.log(`all ${results.length} refused as expected; get_reserve ${end.reserve[USDC]} and get_rescue_count ${end.count} unchanged; keeper balance now ${(Number(BigInt(end.keeperBalance) / 10n ** 18n) / 1e6).toFixed(6)} NEAR`);
