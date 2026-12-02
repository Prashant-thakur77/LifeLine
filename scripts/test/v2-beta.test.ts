import { describe, expect, it } from "vitest";
import { DEPOSIT, HL_ADDRESS, INIT_ARGS, POKE_MIN_DEPOSIT, POLICY, PROGRAM_SHA256, PROGRAM_URL, SETUP, USER, VAULT, crossHealth, pokeOutcome, vaultEvents } from "../src/v2-beta";

const ev = (event: string, data: Record<string, unknown>) => ({ executor: VAULT, line: `EVENT_JSON:${JSON.stringify({ standard: "lifeline", version: "1.0.0", event, data: [data] })}` });

describe("v2-beta on testnet", () => {
  it("pins the program B1 uploaded, on the account B2's secret names", () => {
    expect(VAULT).toBe("lifeline-v2beta.testnet");
    expect(PROGRAM_SHA256).toMatch(/^[0-9a-f]{64}$/);
    expect(PROGRAM_URL.endsWith(`/${PROGRAM_SHA256}.wasm`)).toBe(true);
    expect(SETUP.program).toEqual({ sha256: PROGRAM_SHA256, build_target: "wasm32-wasip2", urls: [PROGRAM_URL] });
  });

  it("sets the vault up the way contracts/vault/src/program.rs accepts it", () => {
    expect(SETUP.outlayer).toBe("outlayer.testnet");
    expect(SETUP.hl_api).toBe("https://api.hyperliquid-testnet.xyz");
    expect(SETUP.secrets_ref).toEqual({ account_id: "lifeline-team.testnet", profile: "stand-in" });
    expect(SETUP.limits.max_instructions).toBeGreaterThanOrEqual(1e9);
    expect(SETUP.limits.max_execution_seconds).toBeGreaterThanOrEqual(10);
    expect(BigInt(SETUP.poke_min_deposit)).toBe(POKE_MIN_DEPOSIT);
    expect(INIT_ARGS.quote_signer).toBe("ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U");
  });

  it("reads the vault's events and ignores everyone else's", () => {
    const logs = [ev("poke", { user: "a" }), { executor: "outlayer.testnet", line: 'EVENT_JSON:{"standard":"lifeline","event":"rescue","data":[{}]}' }, { executor: VAULT, line: "plain log" }];
    expect(vaultEvents(logs).map((e) => e.event)).toEqual(["poke"]);
  });

  it("says how a poke ended", () => {
    expect(pokeOutcome(vaultEvents([ev("poke", {}), ev("rescue", { amount: "3000000", deposit_address: "ab", via: "poke", caller: "p.testnet" })]))).toBe("rescued 3000000 to ab (via poke, poked by p.testnet)");
    expect(pokeOutcome(vaultEvents([ev("health_checked", { decision: "none", health: "3" })]))).toBe("health checked: none, health 3");
    expect(pokeOutcome(vaultEvents([ev("poke_rescue_refused", { code: "BAD_QUOTE" })]))).toBe("poke_rescue_refused: BAD_QUOTE");
    expect(pokeOutcome(vaultEvents([ev("poke_answer_rejected", { reason: "NOT_BELOW_TRIGGER" })]))).toBe("poke_answer_rejected: NOT_BELOW_TRIGGER");
    expect(pokeOutcome(vaultEvents([ev("poke_refused_by_outlayer", {})]))).toBe("poke_refused_by_outlayer");
    expect(pokeOutcome(vaultEvents([ev("poke", {})]))).toBe("poked; no settlement in this transaction");
  });

  it("gives E3's user a policy inside the vault's ranges, with pokes allowed", () => {
    expect(POLICY.allow_poke).toBe(true);
    expect(POLICY.hl_address).toBe(HL_ADDRESS);
    expect(HL_ADDRESS).toMatch(/^0x[0-9a-f]{40}$/);
    expect(POLICY.trigger).toBeGreaterThanOrEqual(1.2);
    expect(POLICY.trigger).toBeLessThanOrEqual(2.5);
    expect(POLICY.warn).toBeGreaterThan(POLICY.trigger);
    expect(POLICY.warn).toBeLessThanOrEqual(3.0);
    expect(POLICY.target).toBeGreaterThan(POLICY.trigger);
    expect(POLICY.target).toBeLessThanOrEqual(4.0);
    expect(POLICY.cooldown_sec).toBeGreaterThanOrEqual(30);
    expect(BigInt(POLICY.max_per_rescue)).toBeGreaterThanOrEqual(2_000_000n);
    expect(BigInt(POLICY.max_per_day)).toBeGreaterThanOrEqual(BigInt(POLICY.max_per_rescue));
    expect(BigInt(DEPOSIT)).toBeGreaterThanOrEqual(BigInt(POLICY.max_per_rescue) * 2n);
    expect(POLICY.keeper).not.toBe(VAULT);
    expect(USER.endsWith(".testnet")).toBe(true);
  });

  it("reads cross health the way the program does", () => {
    expect(crossHealth({ crossMarginSummary: { accountValue: "656.37" }, crossMaintenanceMarginUsed: "344.51" })).toBe(656.37 / 344.51);
    expect(crossHealth({ crossMarginSummary: { accountValue: "10" }, crossMaintenanceMarginUsed: "0" })).toBe(Infinity);
  });
});
