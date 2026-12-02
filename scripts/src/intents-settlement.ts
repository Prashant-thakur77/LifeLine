/**
 * The 1Click settlement check on NEAR mainnet: a plain account (no contract, not the vault) pays
 * a live INTENTS quote with a plain mt_transfer on intents.near, exactly as the v3 vault pays a
 * rescue, and the run watches 1Click's status and the Hyperliquid perps balance until it's final.
 *
 *   pnpm settlement check          read the account, its balances and a dry INTENTS quote. Sends nothing.
 *   pnpm settlement fund --send    move 3 of the account's NEAR USDC into its intents.near balance
 *   pnpm settlement pay --send     a live quote for 3 USDC, checked, paid with mt_transfer, watched to the end
 *
 * Real money with --send: at most 5 USDC plus gas, approved for this check only. Reads .env, never prints keys.
 */
import { existsSync } from "node:fs";
import { getHealth } from "@lifeline/hyperliquid";
import { Account, actions, JsonRpcProvider, teraToGas, type KeyPairString } from "near-api-js";
import { AMOUNT, INTENTS, NO_CODE, ONE_CLICK, USDC_ASSET, USDC_TOKEN, intoIntents, mtTransfer, quoteProblems, quoteRequest, readSettings } from "./settlement";

const env = new URL("../../.env", import.meta.url);
if (existsSync(env)) process.loadEnvFile(env);

const RPC = "https://free.rpc.fastnear.com";
const HL_API = "https://api.hyperliquid.xyz";
const provider = new JsonRpcProvider({ url: RPC });
const view = <T>(contractId: string, method: string, args: Record<string, unknown>) => provider.callFunction<T & object>({ contractId, method, args }) as Promise<T>;
const usdc = (units: bigint | string, decimals = 6) => `${(Number(units) / 10 ** decimals).toFixed(decimals)} USDC`;

async function perps(address: string): Promise<number> {
  const result = await getHealth(address, { apiUrl: HL_API });
  if (result.status === "ok") return result.snapshot.accountValue;
  // An account with no positions still has a perps balance; read it straight.
  const response = await fetch(`${HL_API}/info`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ type: "clearinghouseState", user: address }) });
  const state = (await response.json()) as { crossMarginSummary?: { accountValue?: string } };
  return Number(state.crossMarginSummary?.accountValue ?? "0");
}

async function quote(body: ReturnType<typeof quoteRequest>) {
  const response = await fetch(`${ONE_CLICK}/v0/quote`, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body), signal: AbortSignal.timeout(30_000) });
  const json = (await response.json()) as Record<string, unknown>;
  if (!response.ok) throw new Error(`1Click refused the quote: HTTP ${response.status}: ${String(json.message ?? "")}`);
  return json as { quote: Record<string, unknown>; quoteRequest: Record<string, unknown>; signature: string; timestamp: string; correlationId?: string };
}

async function status(depositAddress: string): Promise<Record<string, unknown>> {
  const response = await fetch(`${ONE_CLICK}/v0/status?depositAddress=${depositAddress}`, { signal: AbortSignal.timeout(15_000) });
  return (await response.json()) as Record<string, unknown>;
}

async function main() {
  const s = readSettings(process.argv.slice(2), process.env);
  const account = (await provider.query({ request_type: "view_account", finality: "final", account_id: s.account })) as unknown as { amount: string; code_hash: string };
  if (account.code_hash !== NO_CODE) throw new Error(`${s.account} has a contract (${account.code_hash}): this check pays from a plain account`);
  const [ft, mt] = await Promise.all([view<string>(USDC_TOKEN, "ft_balance_of", { account_id: s.account }), view<string>(INTENTS, "mt_balance_of", { account_id: s.account, token_id: USDC_ASSET })]);
  console.log(`Account ${s.account}: no contract, ${(Number(account.amount) / 1e24).toFixed(4)} NEAR, ${usdc(ft)} on NEAR, ${usdc(mt)} in its ${INTENTS} balance`);
  console.log(`Hyperliquid ${s.hlAddress}: ${await perps(s.hlAddress)} USDC perps balance`);

  if (s.step === "check") {
    const dry = await quote(quoteRequest({ account: s.account, hlAddress: s.hlAddress, amount: AMOUNT, dry: true, nowMs: Date.now() }));
    console.log(`Dry INTENTS quote for ${usdc(AMOUNT)}: about ${usdc(String(dry.quote.amountOut), 8)} out, at least ${usdc(String(dry.quote.minAmountOut), 8)}, fee ${usdc(String(dry.quote.withdrawFee), 8)}, ${dry.quote.timeEstimate} s`);
    return 0;
  }
  const signer = new Account(s.account, provider, s.key as KeyPairString);
  const sendCall = async (receiverId: string, c: { method: string; args: Record<string, unknown>; depositYocto: bigint; gasTgas: number }) => {
    const sent = await signer.signAndSendTransaction({ receiverId, actions: [actions.functionCall(c.method, c.args, teraToGas(c.gasTgas), c.depositYocto)], waitUntil: "FINAL", throwOnFailure: false });
    const failed = sent.receipts_outcome.some((o) => typeof o.outcome.status === "object" && "Failure" in o.outcome.status);
    console.log(`  tx https://nearblocks.io/txns/${sent.transaction.hash}: ${failed ? "FAILED" : "ok"}`);
    for (const o of sent.receipts_outcome) for (const log of o.outcome.logs) console.log(`  log [${o.outcome.executor_id}] ${log.slice(0, 300)}`);
    if (failed) throw new Error("a receipt failed");
    return sent.transaction.hash;
  };

  if (s.step === "fund") {
    if (BigInt(ft) < BigInt(AMOUNT)) throw new Error(`${s.account} holds ${usdc(ft)} on NEAR, under ${usdc(AMOUNT)}`);
    await sendCall(USDC_TOKEN, intoIntents(AMOUNT));
    console.log(`Now ${usdc(await view<string>(INTENTS, "mt_balance_of", { account_id: s.account, token_id: USDC_ASSET }))} in its ${INTENTS} balance`);
    return 0;
  }

  if (BigInt(mt) < BigInt(AMOUNT)) throw new Error(`${s.account} holds ${usdc(mt)} in ${INTENTS}, under ${usdc(AMOUNT)}: run fund first`);
  const sent = quoteRequest({ account: s.account, hlAddress: s.hlAddress, amount: AMOUNT, dry: false, nowMs: Date.now() });
  const live = await quote(sent);
  const problems = quoteProblems(live, sent);
  const depositAddress = String(live.quote.depositAddress);
  console.log(`Live quote ${live.correlationId}: deposit address ${depositAddress}, at least ${usdc(String(live.quote.minAmountOut), 8)} out, deadline ${live.quote.deadline}`);
  if (problems.length > 0) throw new Error(`not paying: ${problems.join("; ")}`);
  console.log("Signed by 1Click's key; recipient, asset, amount, INTENTS refund to this account and the minimum all as asked.");
  const before = await perps(s.hlAddress);
  const paidAt = Date.now();
  const tx = await sendCall(INTENTS, mtTransfer(depositAddress, AMOUNT));
  console.log(`Paid ${usdc(AMOUNT)} with mt_transfer; the deposit address holds ${usdc(await view<string>(INTENTS, "mt_balance_of", { account_id: depositAddress, token_id: USDC_ASSET }))} on ${INTENTS}`);

  let last = "";
  let balanceAt: number | null = null;
  for (;;) {
    const elapsed = ((Date.now() - paidAt) / 1000).toFixed(1);
    const st = await status(depositAddress).catch(() => ({}) as Record<string, unknown>);
    const now = String(st.status ?? "unreadable");
    if (now !== last) {
      console.log(`  ${elapsed} s: 1Click status ${now}`);
      last = now;
    }
    if (balanceAt === null) {
      const after = await perps(s.hlAddress).catch(() => before);
      if (after !== before) {
        balanceAt = Date.now() - paidAt;
        console.log(`  ${elapsed} s: Hyperliquid perps balance ${before} → ${after} USDC`);
      }
    }
    if (["SUCCESS", "REFUNDED", "FAILED"].includes(now) || Date.now() - paidAt > 15 * 60_000) {
      console.log(`\nFinal status: ${now}\n${JSON.stringify(st.swapDetails ?? st, null, 2).slice(0, 3000)}`);
      break;
    }
    await new Promise((r) => setTimeout(r, 2000));
  }
  // The outcome is already printed above; a failed read here must not end the run with an error.
  const left = await view<string>(INTENTS, "mt_balance_of", { account_id: s.account, token_id: USDC_ASSET }).then((units) => usdc(units), () => "unreadable, run check");
  const afterHl = await perps(s.hlAddress).then(String, () => "unreadable");
  console.log(`\nNEAR tx:            ${tx}\nStatus:             ${ONE_CLICK}/v0/status?depositAddress=${depositAddress}\nHyperliquid:        ${before} → ${afterHl} USDC${balanceAt === null ? "" : ` (${(balanceAt / 1000).toFixed(1)} s after paying)`}\n${INTENTS} balance now: ${left}`);
  return last === "SUCCESS" ? 0 : 2;
}

main().then(
  (code) => process.exit(code),
  (error: unknown) => {
    console.error(`\nStopped: ${error instanceof Error ? error.message : String(error)}`);
    process.exit(1);
  },
);
