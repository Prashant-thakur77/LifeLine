import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { ACCOUNT_BYTES, ASSETS, FUNDING_BUFFER, INIT_ARGS, POKE_HELD, POKE_MIN_DEPOSIT, PARENT, PROGRAM_URLS, SETUP, STATE_BYTES, VAULT, actionGas, codeHash, fastfsPayload, fastfsUrl, near, plan, readMode, type Costs } from "../src/step-f";
import { NEVER } from "../src/settlement";
import { PROGRAM_SHA256, PROGRAM_URL as TESTNET_PROGRAM_URL } from "../src/v3";

const fee = (execution: number, send_not_sir: number, send_sir = send_not_sir) => ({ execution, send_not_sir, send_sir });
/** Mainnet's runtime costs on 3 December 2026 (protocol 88). */
const COSTS: Costs = {
  receipt: fee(108059500000, 108059500000),
  createAccount: fee(7200000000000, 500000000000),
  transfer: fee(115123062500, 115123062500),
  addFullKey: fee(101765125000, 101765125000),
  deleteKey: fee(94946625000, 94946625000),
  deploy: fee(184765750000, 184765750000),
  deployPerByte: fee(64572944, 47683715, 6812999),
  call: fee(780000000000, 200000000000),
  callPerByte: fee(2235934, 47683715, 2235934),
};

describe("step F's mainnet vault", () => {
  it("is a new sub-account of the team account, never the v1 vault or keeper", () => {
    expect(VAULT).toBe("vault-v3.lifeline-hq.near");
    expect(NEVER).toEqual(["vault.lifeline-hq.near", "keeper.lifeline-hq.near"]);
    expect(NEVER).not.toContain(VAULT);
    expect(NEVER).not.toContain(PARENT);
  });

  it("holds mainnet USDC first and wNEAR inside intents.near, and trusts only 1Click's real key", () => {
    expect(INIT_ARGS.intents).toBe("intents.near");
    expect(ASSETS).toEqual(["nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1", "nep141:wrap.near"]);
    expect(INIT_ARGS.quote_signer).toBe("ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc");
  });

  it("runs testnet's program in mainnet mode on outlayer.near: no secret, Hyperliquid mainnet", () => {
    expect(SETUP.outlayer).toBe("outlayer.near");
    expect(SETUP.secrets_ref).toBeNull();
    expect(SETUP.hl_api).toBe("https://api.hyperliquid.xyz");
    expect(SETUP.program.sha256).toBe(PROGRAM_SHA256);
    expect(SETUP.program.build_target).toBe("wasm32-wasip2");
    expect(SETUP.limits).toEqual({ max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 });
    expect(BigInt(SETUP.poke_min_deposit)).toBeGreaterThan(0n);
  });

  it("sends exactly the init arguments the vault's own Rust tests accept (scripts/step-f/init-args.json)", () => {
    expect(JSON.parse(readFileSync(new URL("../step-f/init-args.json", import.meta.url), "utf8"))).toEqual(INIT_ARGS);
  });

  it("names the program by a mainnet FastFS upload from the team account, with testnet's copy as a mirror, within the vault's 3", () => {
    expect(PROGRAM_URLS).toEqual([`https://lifeline-hq.near.fastfs.io/outlayer.near/${PROGRAM_SHA256}.wasm`, TESTNET_PROGRAM_URL]);
    expect(PROGRAM_URLS.length).toBeLessThanOrEqual(3);
    for (const url of PROGRAM_URLS) expect(url.startsWith("https://") && url.length <= 2048).toBe(true);
  });
});

describe("FastFS", () => {
  it("builds testnet's URL as v3 does, and mainnet's under the signer's name", () => {
    expect(fastfsUrl("testnet", "lifeline-team.testnet", "outlayer.testnet", `${PROGRAM_SHA256}.wasm`)).toBe(TESTNET_PROGRAM_URL);
    expect(fastfsUrl("mainnet", "mob.near", "fastfs.near", "fastnear.png")).toBe("https://mob.near.fastfs.io/fastfs.near/fastnear.png");
  });

  it("refuses a mainnet signer whose name is too deep for FastFS's certificate", () => {
    expect(() => fastfsUrl("mainnet", VAULT, "outlayer.near", "x.wasm")).toThrow(/top-level/);
  });

  it("encodes an upload as testnet's uploads were: 99 bytes around the program", () => {
    const body = new Uint8Array([1, 2, 3]);
    const payload = fastfsPayload(`${PROGRAM_SHA256}.wasm`, "application/wasm", body);
    expect(payload.length - body.length).toBe(99);
    expect(payload[0]).toBe(0);
    expect(Buffer.from(payload.slice(1, 5)).readUInt32LE()).toBe(69);
    expect(payload[5 + 69]).toBe(1);
    expect([...payload.slice(-3)]).toEqual([1, 2, 3]);
  });
});

describe("the dry run's mode", () => {
  it("is dry by default and with --dry, and takes a wasm to measure", () => {
    expect(readMode([])).toEqual({ wasm: null });
    expect(readMode(["--dry"])).toEqual({ wasm: null });
    expect(readMode(["--dry", "--wasm", "vault.wasm"])).toEqual({ wasm: "vault.wasm" });
  });

  it("refuses --send, wherever it appears", () => {
    expect(() => readMode(["--send"])).toThrow(/locked/);
    expect(() => readMode(["--dry", "--send"])).toThrow(/locked/);
    expect(() => readMode(["--wasm", "v.wasm", "--send"])).toThrow(/locked/);
  });

  it("refuses anything it doesn't know", () => {
    expect(() => readMode(["--yes"])).toThrow(/usage/);
    expect(() => readMode(["--wasm"])).toThrow(/needs a path/);
  });
});

describe("the cost plan", () => {
  it("charges a transaction by size from the protocol's costs, cheaper when the signer is the receiver", () => {
    expect(actionGas(COSTS, [{ kind: "delete-key" }], true)).toBe(2n * 108059500000n + 2n * 94946625000n);
    const deploy = (sir: boolean) => actionGas(COSTS, [{ kind: "deploy", bytes: 1000 }], sir);
    expect(deploy(true)).toBe(2n * 108059500000n + 2n * 184765750000n + 1000n * (6812999n + 64572944n));
    expect(deploy(false)).toBeGreaterThan(deploy(true));
  });

  it("funds the vault for its storage, its own two transactions and a buffer, and spends no USDC", () => {
    const { steps, funding, storage } = plan({ costs: COSTS, gasPrice: 100_000_000n, purchasePrice: 1_000_000_000n, accountCreationCharge: 7n * 10n ** 21n, storagePerByte: 10n ** 19n, wasmBytes: 347_864, programBytes: 569_773 });
    expect(steps.map((s) => s.id)).toEqual(["F1", "F2", "F2", "F3", "F4", "F5", "F6", "F7"]);
    expect(storage).toBe(BigInt(ACCOUNT_BYTES + 347_864 + STATE_BYTES) * 10n ** 19n);
    const vaultHolds = steps.filter((s) => s.signer === VAULT).reduce((sum, s) => sum + s.held, 0n);
    expect(funding).toBe(storage + vaultHolds + FUNDING_BUFFER);
    expect(steps[0]!.deposit).toBe(funding);
    expect(steps.every((s) => s.usdc === 0n)).toBe(true);
    expect(steps.filter((s) => s.signer === PARENT).map((s) => s.id)).toEqual(["F1", "F2", "F2", "F3"]);
    // Gas is held at the 1e9 purchase floor and spent at most at the 1e8 gas price; F1 also pays the creation charge.
    for (const s of steps) expect(s.held - s.deposit - (s.charge ?? 0n)).toBe((s.spent - s.deposit - (s.charge ?? 0n)) * 10n);
    expect(steps[0]!.charge).toBe(7n * 10n ** 21n);
    expect(steps.slice(1).every((s) => (s.charge ?? 0n) === 0n)).toBe(true);
    // About 3.5 NEAR in all: almost all of it the vault's storage.
    expect(Number(near(funding))).toBeGreaterThan(3.5);
    expect(Number(near(funding))).toBeLessThan(3.8);
  });

  it("prices the program upload by its bytes: the upload fails on purpose, so only its size costs", () => {
    const { steps } = plan({ costs: COSTS, gasPrice: 100_000_000n, purchasePrice: 1_000_000_000n, accountCreationCharge: 7n * 10n ** 21n, storagePerByte: 10n ** 19n, wasmBytes: 347_864, programBytes: 569_773 });
    const upload = steps.find((s) => s.id === "F3")!;
    expect(upload.deposit).toBe(0n);
    expect(Number(upload.gas) / 1e12).toBeGreaterThan(28);
    expect(Number(upload.gas) / 1e12).toBeLessThan(30);
  });

  it("holds gas at the gas price when it is above the purchase floor", () => {
    const { steps } = plan({ costs: COSTS, gasPrice: 2_000_000_000n, purchasePrice: 1_000_000_000n, accountCreationCharge: 0n, storagePerByte: 10n ** 19n, wasmBytes: 347_864, programBytes: 569_773 });
    for (const s of steps) expect(s.held).toBe(s.spent);
  });

  it("asks a poke for the vault's 0.05 NEAR floor, so OutLayer gets 0.047 of it: about twice its estimate for a run", () => {
    expect(POKE_MIN_DEPOSIT).toBe(50n * 10n ** 21n);
    expect(SETUP.poke_min_deposit).toBe("50000000000000000000000");
    expect(POKE_MIN_DEPOSIT - POKE_HELD).toBe(47n * 10n ** 21n);
  });

  it("rounds NEAR up to the micro-NEAR, so a budget never falls short", () => {
    expect(near(1n)).toBe("0.000001");
    expect(near(10n ** 24n)).toBe("1.000000");
    expect(near(1_250_000_000_000_000_000_000n)).toBe("0.001250");
  });

  it("reports a code hash the way NEAR does", () => {
    expect(codeHash(new Uint8Array())).toBe("GKot5hBsd81kMupNCXHaqbhv3huEbxAFMLnpcX2hniwn");
  });
});
