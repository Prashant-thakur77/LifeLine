/**
 * The 1Click settlement check on mainnet (docs/v3-intents.md §2, R-I2): does 1Click settle a
 * plain `mt_transfer` on intents.near into an INTENTS deposit address? The v3 vault pays every
 * rescue that way, not with a signed intent. Pure parts here; the run is intents-settlement.ts.
 */
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { isSignedBy1Click } from "@lifeline/intents";

/** A mainnet key saved by near-cli or this repo's set-up, if there is one. Never printed. */
function credentialsKey(account: string): string | null {
  const path = join(homedir(), ".near-credentials", "mainnet", `${account}.json`);
  if (!existsSync(path)) return null;
  const key = (JSON.parse(readFileSync(path, "utf8")) as { private_key?: string }).private_key;
  return typeof key === "string" ? key : null;
}

export const INTENTS = "intents.near";
/** Native USDC on NEAR mainnet, as intents.near names it. */
export const USDC_TOKEN = "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
export const USDC_ASSET = `nep141:${USDC_TOKEN}`;
/** Hyperliquid perps USDC (8 decimals), which credits the perps balance. */
export const PERPS_USDC = "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054";
export const ONE_CLICK = "https://1click.chaindefuser.com";
/** 3 USDC: over the route's minimum (about 2), and under Soham's 5 USDC limit. */
export const AMOUNT = "3000000";
/** The approved spend: never more than 5 USDC. */
export const MAX_AMOUNT = 5_000_000n;
/** The least the live quote may promise: 2.5 USDC (8 decimals), after the 0.3153 flat fee and 1% slippage. */
export const MIN_OUT = 250_000_000n;
/** Accounts this check must never use: the mainnet vault and keeper. */
export const NEVER = ["vault.lifeline-hq.near", "keeper.lifeline-hq.near"];
/** An account with no contract has this code hash. */
export const NO_CODE = "11111111111111111111111111111111";
const ACCOUNT_ID = /^(([a-z\d]+[-_])*[a-z\d]+\.)*([a-z\d]+[-_])*[a-z\d]+$/;
const HL = /^0x[0-9a-fA-F]{40}$/;
const IMPLICIT = /^[0-9a-f]{64}$/;

export type Settings = { step: "check" | "fund" | "pay"; send: boolean; account: string; key: string | null; hlAddress: string };

/**
 * `check` reads and dry-quotes. `fund --send` moves the account's NEAR USDC into its intents.near
 * balance; `pay --send` takes a live quote and pays it with mt_transfer. Nothing spends without
 * `--send`, and `--send` needs the key.
 */
export function readSettings(argv: string[], env: Record<string, string | undefined>): Settings {
  const [step = "", ...rest] = argv;
  const send = rest.includes("--send");
  if (!["check", "fund", "pay"].includes(step) || rest.some((a) => a !== "--send") || (step === "check" && send) || (step !== "check" && !send)) {
    throw new Error("usage: pnpm settlement check | fund --send | pay --send");
  }
  const account = env.SETTLEMENT_NEAR_ACCOUNT?.trim() ?? "";
  if (!ACCOUNT_ID.test(account) || account.length < 2 || account.length > 64 || (!account.endsWith(".near") && !IMPLICIT.test(account))) {
    throw new Error("set SETTLEMENT_NEAR_ACCOUNT in .env to a plain mainnet account (name.near or 64-hex implicit)");
  }
  if (NEVER.includes(account)) throw new Error(`${account} is never used by this check`);
  const hlAddress = env.HL_MAINNET_ADDRESS?.trim() ?? "";
  if (!HL.test(hlAddress)) throw new Error("set HL_MAINNET_ADDRESS in .env to the Hyperliquid account to pay");
  const key = env.SETTLEMENT_NEAR_PRIVATE_KEY?.trim() || (send ? credentialsKey(account) : null);
  if (send && (key === null || !key.startsWith("ed25519:"))) throw new Error("--send needs SETTLEMENT_NEAR_PRIVATE_KEY (ed25519:…) in .env, or ~/.near-credentials/mainnet/<account>.json");
  return { step: step as Settings["step"], send, account, key: send ? key : null, hlAddress };
}

/** 1Click's quote request, as the program asks for a v3 rescue (programs/health-check, request_as with INTENTS). */
export function quoteRequest(p: { account: string; hlAddress: string; amount: string; dry: boolean; nowMs: number }) {
  return {
    dry: p.dry,
    swapType: "EXACT_INPUT",
    slippageTolerance: 100,
    originAsset: USDC_ASSET,
    depositType: "INTENTS",
    destinationAsset: PERPS_USDC,
    amount: p.amount,
    refundTo: p.account,
    refundType: "INTENTS",
    recipient: p.hlAddress,
    recipientType: "DESTINATION_CHAIN",
    deadline: new Date(p.nowMs + 10 * 60_000).toISOString(),
  };
}

type RawQuote = { quote: Record<string, unknown>; quoteRequest: Record<string, unknown>; signature: string; timestamp: string; correlationId?: string };

/**
 * Everything wrong with a live quote before paying it, all at once; empty means pay. Checks what
 * the v3 vault checks: 1Click's signature, the request came back unchanged, the asset and exact
 * amount in, the Hyperliquid recipient and perps USDC, the refund to this account inside
 * intents, a fresh deposit address, and the least it delivers.
 */
export function quoteProblems(raw: RawQuote, sent: ReturnType<typeof quoteRequest>, minOut: bigint = MIN_OUT): string[] {
  const problems: string[] = [];
  if (!isSignedBy1Click(raw as never)) problems.push("it isn't signed by 1Click's key");
  for (const [field, value] of Object.entries(sent)) {
    if (field === "deadline") continue;
    if (JSON.stringify(raw.quoteRequest?.[field]) !== JSON.stringify(value)) problems.push(`its request's ${field} isn't what was sent`);
  }
  const q = raw.quote ?? {};
  const text = (k: string) => (typeof q[k] === "string" ? (q[k] as string) : "");
  if (text("amountIn") !== sent.amount) problems.push(`it takes ${text("amountIn") || "nothing"}, not ${sent.amount}`);
  if (!IMPLICIT.test(text("depositAddress"))) problems.push("it has no fresh NEAR deposit address");
  const min = /^\d+$/.test(text("minAmountOut")) ? BigInt(text("minAmountOut")) : 0n;
  if (min < minOut) problems.push(`it promises at least ${min}, under the ${minOut} required`);
  if (BigInt(sent.amount) > MAX_AMOUNT) problems.push(`it spends ${sent.amount}, over the 5 USDC limit`);
  return problems;
}

/**
 * The v3 vault's payment (contracts/vault-intents, send_rescue): mt_transfer on the verifier, 1 yoctoNEAR,
 * 20 Tgas. The vault also sends the memo "Lifeline rescue <quote_id>"; this check sent none.
 */
export function mtTransfer(depositAddress: string, amount: string) {
  if (!IMPLICIT.test(depositAddress)) throw new Error(`${depositAddress} isn't a deposit address`);
  if (!/^\d+$/.test(amount) || BigInt(amount) <= 0n || BigInt(amount) > MAX_AMOUNT) throw new Error(`refusing to send ${amount}`);
  return { method: "mt_transfer", args: { receiver_id: depositAddress, token_id: USDC_ASSET, amount, approval: null, memo: null }, depositYocto: 1n, gasTgas: 20 };
}

/** The account's NEAR USDC into its own intents.near balance, as a wallet does: ft_transfer_call with msg "". */
export function intoIntents(amount: string) {
  if (!/^\d+$/.test(amount) || BigInt(amount) <= 0n || BigInt(amount) > MAX_AMOUNT) throw new Error(`refusing to move ${amount}`);
  return { method: "ft_transfer_call", args: { receiver_id: INTENTS, amount, msg: "" }, depositYocto: 1n, gasTgas: 100 };
}
