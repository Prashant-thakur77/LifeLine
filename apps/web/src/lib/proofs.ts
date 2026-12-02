import { nearblocksTx } from "./links";
import { MAINNET_SETTLEMENT, V3_KEYLESS_POKE } from "./v3";

/** The first rescue by the mainnet vault, 14 November 2026 (research/mainnet/RESCUE.md). */
export const MAINNET_RESCUE_TX = "Dz7iBdE4Rouk9ECTUxutCUbvjCAVwMFw7XArmrgxzTcZ";

export type Proof = {
  network: "Mainnet" | "Testnet";
  date: string;
  title: string;
  fact: string;
  chain: { label: string; href: string };
  check: { label: string; href: string };
};

/** What Lifeline has done on chain, real transactions only, oldest first. The homepage leads with these. */
export const REAL_PROOFS: Proof[] = [
  {
    network: "Mainnet",
    date: "14 Nov 2026",
    title: "A real rescue on mainnet",
    fact: "The vault sent 2 USDC through 1Click; 1.684355 USDC reached the Hyperliquid perps balance 48.6 s later.",
    chain: { label: "The rescue", href: nearblocksTx(MAINNET_RESCUE_TX, "mainnet") },
    check: { label: "Every step", href: "https://github.com/Prashant-thakur77/LifeLine/blob/main/research/mainnet/RESCUE.md" },
  },
  {
    network: "Mainnet",
    date: "30 Nov 2026",
    title: "Five attacks, all refused",
    fact: "The keeper's own key tried a wrong recipient, an over-cap amount, a paid address, a rewritten and a replayed quote. The vault refused every one; no USDC moved.",
    chain: { label: "The vault", href: "https://nearblocks.io/address/vault.lifeline-hq.near" },
    check: { label: "Check it live", href: "/verify#refusals" },
  },
  {
    network: "Testnet",
    date: "2 Dec 2026",
    title: "A keyless vault, poked by a stranger",
    fact: "No keys on the vault or its verifier. An account with no role poked it; it paid 3 test USDC inside NEAR Intents, proven by an Intel TDX enclave.",
    chain: { label: "The poke", href: nearblocksTx(V3_KEYLESS_POKE.txHash, "testnet") },
    check: { label: "Check it live", href: "/verify#v3" },
  },
  {
    network: "Mainnet",
    date: "2 Dec 2026",
    title: "1Click settles the v3 payout",
    fact: "3 USDC paid inside NEAR Intents; 2.683794 USDC landed in a Hyperliquid perps balance.",
    chain: { label: "The payment", href: nearblocksTx(MAINNET_SETTLEMENT.payTx, "mainnet") },
    check: { label: "Check it live", href: "/verify#v3" },
  },
];
