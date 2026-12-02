#!/usr/bin/env node
// Runs the vaults' Rust tests as part of `pnpm test`, so one command covers the whole
// repo: unit tests on a mocked chain, then sandbox tests on a real local NEAR node.
// contracts/vault is v1 and v2-beta; contracts/vault-intents is v3 (docs/v3-intents.md).
// A laptop without the Rust toolchain skips with a warning. CI never skips: a missing
// toolchain there is a failure.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { ensureIntentsWasm } from "./intents-wasm.mjs";
import { ensureSandbox } from "./near-sandbox.mjs";

const manifests = ["contracts/vault/Cargo.toml", "contracts/vault-intents/Cargo.toml"].filter((m) => existsSync(m));
const ci = Boolean(process.env.CI);

function skip(reason) {
  if (ci) {
    console.error(`contract tests: FAILED, ${reason} on CI`);
    process.exit(1);
  }
  console.warn(`contract tests: NOT RUN, ${reason}. These results do not cover the vault.`);
  process.exit(0);
}

if (manifests.length === 0) {
  console.log("contract tests: skipped, no contract exists yet");
  process.exit(0);
}

if (spawnSync("cargo", ["--version"], { stdio: "ignore" }).error) skip("cargo is not installed");

const targets = spawnSync("rustup", ["target", "list", "--installed"], { encoding: "utf8" });
const hasWasm = targets.stdout?.split("\n").includes("wasm32-unknown-unknown") ?? false;

const env = { ...process.env };
let extra = [];
if (!hasWasm) {
  // The unit tests need no wasm; the sandbox tests deploy the real contract.
  if (ci) skip("the wasm32-unknown-unknown target is not installed");
  console.warn("contract tests: unit tests only. For the sandbox tests: rustup target add wasm32-unknown-unknown");
  extra = ["--lib"];
} else if (!env.NEAR_SANDBOX_BIN_PATH) {
  const path = await ensureSandbox();
  if (path !== null) env.NEAR_SANDBOX_BIN_PATH = path;
}
// v3's sandbox tests run against mainnet intents.near's exact bytes (read, never sent to).
if (hasWasm && !env.INTENTS_WASM && manifests.some((m) => m.includes("vault-intents"))) env.INTENTS_WASM = await ensureIntentsWasm();

for (const manifest of manifests) {
  const { status } = spawnSync("cargo", ["test", "--manifest-path", manifest, ...extra], { stdio: "inherit", env });
  if (status !== 0) process.exit(status ?? 1);
}
