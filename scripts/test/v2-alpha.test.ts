import { KeyPair } from "near-api-js";
import { describe, expect, it } from "vitest";
import { CODE_HASH, DEPOSIT, INIT_ARGS, KEEPER, KEEPER_ALLOWANCE, KEEPER_FUNDING, POLICY, RESCUE, RPC, USDC, USER, VAULT, assertTestnet, keeperKeyAction } from "../src/v2-alpha";

describe("v2-alpha on testnet", () => {
  it("names only testnet accounts and a testnet RPC", () => {
    expect(() => assertTestnet(RPC, [USER, VAULT, KEEPER, USDC])).not.toThrow();
  });

  it("refuses a mainnet account or RPC", () => {
    expect(() => assertTestnet(RPC, [USER, "vault.lifeline-hq.near"])).toThrow(/isn't a testnet account/);
    expect(() => assertTestnet("https://free.rpc.fastnear.com", [USER])).toThrow(/isn't a testnet RPC/);
    expect(() => assertTestnet("https://rpc.mainnet.near.org/test", [USER])).toThrow(/isn't a testnet RPC/);
  });

  it("initialises like vault.lifeline-team.testnet, with the same build", () => {
    expect(INIT_ARGS).toEqual({ tokens: ["usdc.lifeline-team.testnet"], quote_signer: "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U" });
    expect(CODE_HASH).toBe("FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq");
  });

  it("sets alice's testnet policy, naming keeper-v2, within the vault's ranges", () => {
    expect(POLICY.keeper).toBe(KEEPER);
    expect(POLICY.trigger).toBeLessThan(POLICY.warn);
    expect(POLICY.target).toBeGreaterThan(POLICY.trigger);
    expect(BigInt(POLICY.max_per_day)).toBeGreaterThanOrEqual(BigInt(POLICY.max_per_rescue));
    expect(BigInt(RESCUE)).toBeLessThanOrEqual(BigInt(POLICY.max_per_rescue));
    expect(BigInt(RESCUE)).toBeLessThanOrEqual(BigInt(DEPOSIT));
  });

  it("gives the keeper one key that can only call rescue on this vault", () => {
    const action = keeperKeyAction(KeyPair.fromRandom("ed25519").getPublicKey());
    const permission = action.addKey!.accessKey.permission.functionCall!;
    expect(permission.receiverId).toBe(VAULT);
    expect(permission.methodNames).toEqual(["rescue"]);
    expect(permission.allowance).toBe(KEEPER_ALLOWANCE);
    expect(action.addKey!.accessKey.permission.fullAccess).toBeUndefined();
    expect(KEEPER_FUNDING).toBeLessThan(KEEPER_ALLOWANCE);
  });
});
