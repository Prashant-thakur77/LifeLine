import { describe, expect, it } from "vitest";
import { PREVIOUS_VAULT, INIT_ARGS, INTENTS, INTENTS_CODE_HASH, POLICY, PROGRAM_SHA256, PROGRAM_URL, SETUP, USDC_ASSET, USDC_FROM_WALLET, USDC_MINT, USDC_VIA_INTENTS, VAULT, WNEAR_ASSET } from "../src/v3";

describe("v3 on testnet", () => {
  it("points the vault at the intents copy, holding test USDC first and testnet wNEAR", () => {
    expect(INIT_ARGS.intents).toBe(INTENTS);
    expect(INIT_ARGS.assets).toEqual(["nep141:usdc.lifeline-team.testnet", "nep141:wrap.testnet"]);
    expect(INIT_ARGS.quote_signer).toBe("ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U");
    expect(INTENTS_CODE_HASH).toBe("BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk");
  });

  it("pins I7's program on a vault separate from the previous one", () => {
    expect(VAULT).not.toBe(PREVIOUS_VAULT);
    expect(PREVIOUS_VAULT).toBe("lifeline-v3b.testnet");
    expect(PROGRAM_SHA256).toBe("5d1be2480831d2ec9ccefee3868aa62a10d862cd855dd36e8205461e789797ad");
    expect(PROGRAM_URL.endsWith(`/${PROGRAM_SHA256}.wasm`)).toBe(true);
    expect(SETUP.program).toEqual({ sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: [PROGRAM_URL] });
    expect(SETUP.hl_api).toBe("https://api.hyperliquid-testnet.xyz");
    expect(SETUP.secrets_ref).toEqual({ account_id: "lifeline-team.testnet", profile: "stand-in-v3c" });
  });

  it("gives the user a policy inside the vault's ranges that lets a rescue spend both assets", () => {
    expect(POLICY.allow_poke).toBe(true);
    expect(POLICY.rescue_assets).toEqual([USDC_ASSET, WNEAR_ASSET]);
    expect(POLICY.trigger).toBeLessThanOrEqual(2.5);
    expect(POLICY.warn).toBeGreaterThan(POLICY.trigger);
    expect(POLICY.target).toBeGreaterThan(POLICY.trigger);
    expect(POLICY.target).toBeLessThanOrEqual(4);
    expect(BigInt(POLICY.max_per_day)).toBeGreaterThanOrEqual(BigInt(POLICY.max_per_rescue));
    expect(BigInt(POLICY.max_per_rescue)).toBeGreaterThanOrEqual(2_000_000n);
  });

  it("deposits the minted USDC through both paths, all of it", () => {
    expect(BigInt(USDC_VIA_INTENTS) + BigInt(USDC_FROM_WALLET)).toBe(BigInt(USDC_MINT));
  });
});
