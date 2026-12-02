import { describe, expect, it } from "vitest";
import { FUNDER, PREVIOUS_VAULT, INIT_ARGS, INTENTS, INTENTS_CODE_HASH, POKER, POLICY, PROGRAM_SHA256, PROGRAM_URL, SETUP, USDC_ASSET, USDC_FROM_WALLET, USDC_MINT, USDC_VIA_INTENTS, USER, VAULT, VAULT_CODE_HASH, WNEAR_ASSET, freshPokerName, intentsKeylessProblems, keylessProblems, pokerRole } from "../src/v3";

describe("v3 on testnet", () => {
  it("points the vault at the intents copy, holding test USDC first and testnet wNEAR", () => {
    expect(INIT_ARGS.intents).toBe(INTENTS);
    expect(INIT_ARGS.assets).toEqual(["nep141:usdc.lifeline-team.testnet", "nep141:wrap.testnet"]);
    expect(INIT_ARGS.quote_signer).toBe("ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U");
    expect(INTENTS_CODE_HASH).toBe("BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk");
  });

  it("pins I7's program on a vault separate from the previous one", () => {
    expect(VAULT).not.toBe(PREVIOUS_VAULT);
    expect(PREVIOUS_VAULT).toBe("lifeline-v3c.testnet");
    expect(PROGRAM_SHA256).toBe("f29f9c8a03a13de0e04d6d7de39f32a250eead156b08d1ff1b3bc772846ad0cb");
    expect(PROGRAM_URL.endsWith(`/${PROGRAM_SHA256}.wasm`)).toBe(true);
    expect(SETUP.program).toEqual({ sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: [PROGRAM_URL] });
    expect(SETUP.hl_api).toBe("https://api.hyperliquid-testnet.xyz");
    expect(SETUP.secrets_ref).toEqual({ account_id: "lifeline-team.testnet", profile: "stand-in-v3d" });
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

describe("v3d keyless", () => {
  const key = (public_key: string, permission: unknown = "FullAccess") => ({ public_key, access_key: { permission } });
  const ok = { codeHash: VAULT_CODE_HASH, program: SETUP, keys: [key("ed25519:local")], localKey: "ed25519:local" };

  it("deletes only the one full-access key it holds, on the expected build and program", () => {
    expect(keylessProblems(ok)).toEqual([]);
  });

  it("refuses another build, another program, or keys it can't account for", () => {
    expect(keylessProblems({ ...ok, codeHash: "other" })).toEqual([`code hash other, not the expected ${VAULT_CODE_HASH}`]);
    expect(keylessProblems({ ...ok, program: { ...SETUP, hl_api: "https://api.hyperliquid.xyz" } })).toEqual(["get_program isn't the program this script pins"]);
    expect(keylessProblems({ ...ok, keys: [] })).toEqual(["the vault has 0 keys, not exactly 1"]);
    expect(keylessProblems({ ...ok, keys: [key("ed25519:local"), key("ed25519:other")] })).toEqual(["the vault has 2 keys, not exactly 1"]);
    expect(keylessProblems({ ...ok, keys: [key("ed25519:local", { FunctionCall: {} })] })).toEqual(["its one key isn't a full-access key"]);
    expect(keylessProblems({ ...ok, keys: [key("ed25519:other")] })).toEqual(["its one key isn't the key in ~/.near-credentials/testnet"]);
  });

  it("names a fresh poker as a top-level testnet account", () => {
    expect(freshPokerName(Date.UTC(2026, 11, 3, 9, 5, 30))).toBe("v3d-poker-202612030905.testnet");
  });

  it("only lets an account with no role poke", () => {
    expect(pokerRole("v3d-poker-202612030905.testnet", POLICY)).toBeNull();
    expect(pokerRole(POKER, POLICY)).toBeNull();
    expect(pokerRole(VAULT, POLICY)).toBe("it is the vault");
    expect(pokerRole(USER, POLICY)).toBe("it is the user");
    expect(pokerRole(POLICY.keeper, POLICY)).toBe("it is the user's keeper");
    expect(pokerRole(INTENTS, POLICY)).toBe("it is the verifier");
    expect(pokerRole(SETUP.secrets_ref.account_id, POLICY)).toBe("it owns the program's secrets");
    expect(pokerRole(FUNDER, POLICY)).toBeNull();
  });
});

describe("the verifier copy keyless", () => {
  const key = (public_key: string, permission: unknown = "FullAccess") => ({ public_key, access_key: { permission } });
  const ok = { codeHash: INTENTS_CODE_HASH, keys: [key("ed25519:local")], localKey: "ed25519:local" };

  it("deletes its one key only while it still runs mainnet intents.near's code", () => {
    expect(intentsKeylessProblems(ok)).toEqual([]);
    expect(intentsKeylessProblems({ ...ok, codeHash: "other" })).toEqual([`code hash other, not mainnet intents.near's ${INTENTS_CODE_HASH}`]);
  });

  it("refuses keys it can't account for", () => {
    expect(intentsKeylessProblems({ ...ok, keys: [] })).toEqual(["the verifier copy has 0 keys, not exactly 1"]);
    expect(intentsKeylessProblems({ ...ok, keys: [key("ed25519:local", { FunctionCall: {} })] })).toEqual(["its one key isn't a full-access key"]);
    expect(intentsKeylessProblems({ ...ok, keys: [key("ed25519:other")] })).toEqual(["its one key isn't the key in ~/.near-credentials/testnet"]);
  });
});
