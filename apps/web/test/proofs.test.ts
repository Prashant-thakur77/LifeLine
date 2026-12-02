import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { MAINNET_RESCUE_TX, REAL_PROOFS } from "../src/lib/proofs";
import { MAINNET_SETTLEMENT, V3_KEYLESS_POKE } from "../src/lib/v3";

const verifyPage = readFileSync(new URL("../src/components/VerifyView.tsx", import.meta.url), "utf8");

test("the homepage leads with the four real proofs, in order", () => {
  expect(REAL_PROOFS.map((p) => [p.network, p.title])).toEqual([
    ["Mainnet", "A real rescue on mainnet"],
    ["Mainnet", "Five attacks, all refused"],
    ["Testnet", "A keyless vault, poked by a stranger"],
    ["Mainnet", "1Click settles the v3 payout"],
  ]);
});

test("each proof links its own transaction on the right explorer", () => {
  expect(REAL_PROOFS[0]!.chain.href).toBe(`https://nearblocks.io/txns/${MAINNET_RESCUE_TX}`);
  expect(REAL_PROOFS[2]!.chain.href).toBe(`https://testnet.nearblocks.io/txns/${V3_KEYLESS_POKE.txHash}`);
  expect(REAL_PROOFS[3]!.chain.href).toBe(`https://nearblocks.io/txns/${MAINNET_SETTLEMENT.payTx}`);
  expect(MAINNET_RESCUE_TX).toBe("Dz7iBdE4Rouk9ECTUxutCUbvjCAVwMFw7XArmrgxzTcZ");
});

test("every link to the verify page lands on a section that exists", () => {
  for (const p of REAL_PROOFS) {
    for (const { href } of [p.chain, p.check]) {
      if (!href.startsWith("/verify#")) continue;
      expect(verifyPage, href).toContain(`id="${href.slice("/verify#".length)}"`);
    }
  }
});

test("every proof says what happened and where", () => {
  for (const p of REAL_PROOFS) {
    expect(p.fact.length).toBeGreaterThan(20);
    expect(p.date).toMatch(/^\d{1,2} (Nov|Dec) 2026$/);
  }
});
