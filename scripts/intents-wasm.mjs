#!/usr/bin/env node
// The exact bytes mainnet intents.near runs (NEAR Intents verifier v0.4.5, near/intents at
// 16d04f6), for the v3 vault's sandbox tests (docs/v3-intents.md §5). There is no testnet
// intents.near, so the tests deploy the real contract locally. The bytes are read with the
// RPC's `view_code`, a read that sends no transaction, and refused unless their SHA-256 is
// the one below (its base58 is intents.near's code hash). They aren't committed. The
// contract is MIT-licensed by NEAR Foundation: its notice is in THIRD_PARTY_NOTICES.
//
//   node scripts/intents-wasm.mjs    prints the cached file's path, fetching it the first time
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export const INTENTS_ACCOUNT = "intents.near";
export const INTENTS_SHA256 = "a1afab98916d9f213746544dcf8e4e6bdb22c0be6bc5dfbd8ea8814c9922b547";
export const INTENTS_CODE_HASH = "BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk";
const RPCS = ["https://rpc.mainnet.fastnear.com", "https://free.rpc.fastnear.com", "https://rpc.mainnet.near.org"];

export const intentsWasmPath = () => join(homedir(), ".near-sandbox", `intents-${INTENTS_SHA256.slice(0, 16)}.wasm`);
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

/** The cached wasm's path, fetched and checked if it isn't there yet. */
export async function ensureIntentsWasm() {
  const path = intentsWasmPath();
  if (existsSync(path) && sha256(readFileSync(path)) === INTENTS_SHA256) return path;
  const body = JSON.stringify({ jsonrpc: "2.0", id: "intents-wasm", method: "query", params: { request_type: "view_code", finality: "final", account_id: INTENTS_ACCOUNT } });
  const errors = [];
  for (const rpc of RPCS) {
    try {
      const response = await fetch(rpc, { method: "POST", headers: { "content-type": "application/json" }, body, signal: AbortSignal.timeout(60_000) });
      const json = await response.json();
      if (!json.result?.code_base64) throw new Error(JSON.stringify(json.error ?? json).slice(0, 200));
      if (json.result.hash !== INTENTS_CODE_HASH) throw new Error(`intents.near now runs ${json.result.hash}, not ${INTENTS_CODE_HASH}`);
      const bytes = Buffer.from(json.result.code_base64, "base64");
      if (sha256(bytes) !== INTENTS_SHA256) throw new Error("the bytes don't hash to the pinned SHA-256");
      mkdirSync(join(homedir(), ".near-sandbox"), { recursive: true });
      writeFileSync(path, bytes);
      return path;
    } catch (error) {
      errors.push(`${rpc}: ${error.message}`);
    }
  }
  throw new Error(`couldn't fetch intents.near's wasm:\n${errors.join("\n")}`);
}

if (process.argv[1]?.endsWith("intents-wasm.mjs")) console.log(await ensureIntentsWasm());
