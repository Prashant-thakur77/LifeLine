# Changelog

Every release, newest first. Dates are UTC. Up to v1.1.0 the date is the tagged commit's; those releases were published together on 14 November 2026.

## After the hackathon

- 2026-12-03 · v1.16.0 · Reserves held inside NEAR Intents: v3 reserves live inside intents.near (on testnet, a copy of mainnet's exact intents.near contract). The payout path, a plain mt_transfer into a 1Click INTENTS deposit address, is proven on mainnet: 3 USDC in, 2.683794 USDC landed on Hyperliquid (research/mainnet/SETTLEMENT.md); a plain account paid it, not the vault, and without the memo the vault adds. On testnet the v3 vault has no keys left, and a poke from an account with no role made it pay 3 test USDC inside the verifier; since then the verifier copy under it has no keys either (research/v3/RESULTS.md). The mainnet vault is unchanged.
- 2026-12-02 · v1.15.0 · A stranger's poke, a rescue from a keyless vault, on testnet: the v2-beta vault pins a health-check program, its last key was deleted, and an account with no role in it poked it. OutLayer ran the program in an Intel TDX enclave (outlayer-verify: PROVEN), and the vault checked the answer and every v1 rule itself before it paid 3 test USDC. The trigger was set above the test account's health on purpose, and the quote key is the team's testnet stand-in. Every transaction is in research/v2/KEYLESS-POKE.md. Mainnet is unchanged.
- 2026-11-30 · v1.14.0 · Five attacks on the mainnet vault, all refused: the mainnet keeper's own rescue-only key sent a wrong recipient, an amount over the cap, an already-paid deposit address, a rewritten quote and a replayed one. No USDC moved and the reserve didn't change; the five cost 0.001022 NEAR in gas. Each was rehearsed first on a copy of the vault's mainnet state. Every transaction is in research/mainnet/REFUSALS.md.
- 2026-11-28 · v1.13.0 · First rescue by a keyless vault, on testnet: a second keyless vault with the same code, a keeper that can only call rescue on it, and one 2 test USDC rescue, checked on the verify page. Every transaction is in research/v2/RESULTS.md. Mainnet and the earlier vaults are unchanged.
- 2026-11-24 · v1.12.0 · Keyless vault on testnet: the same code, its last key deleted, checked on the verify page. Mainnet is unchanged.
- 2026-11-24 · v1.11.0 · Public changelog: this list, on the site and in the repo.
- 2026-11-24 · v1.10.0 · Waitlist numbers: the form keeps only an email, a role and the link someone came by, and the team can count sign-ups by channel.
- 2026-11-24 · v1.9.0 · Shareable storm test: a link whose preview card shows where an address is liquidated, with and without Lifeline.
- 2026-11-23 · v1.7.0 · Decision receipts: every keeper decision chained by hash, relinked in your browser.
- 2026-11-23 · v1.6.0 · Liquidation autopsy: an address's past liquidations and the margin that would have carried each one through.
- 2026-11-23 · v1.5.0 · Say your rules: write the policy in plain words.
- 2026-11-23 · v1.4.0 · MCP server: AI agents read accounts, run storm tests and prepare unsigned transactions.
- 2026-11-23 · v1.3.0 · Storm test on any Hyperliquid address.
- 2026-11-23 · v1.2.0 · The waitlist.

## Submitted for NEAR HACKATHON

- 2026-11-14 · hackathon-submission · The submitted version, commit a54e698. The tag was added on 23 November 2026 to mark it.
- 2026-11-14 · v1.1.0 · Live on NEAR mainnet, first real rescue.
- 2026-11-14 · v1.0.1 · Roadmap, security policy and contributor guide.
- 2026-11-14 · v1.0.0 · Submission candidate.
- 2026-11-14 · v0.7.0 · The money path on mainnet.
- 2026-11-14 · v0.6.0 · Demo films.
- 2026-11-14 · v0.5.0 · The money path on testnet.
- 2026-11-09 · v0.4.0 · Reproducible vault and the attack lab.
- 2026-11-09 · v0.3.0 · Verify page.
- 2026-11-08 · v0.2.0 · Vault on NEAR testnet and dashboard.
- 2026-11-06 · v0.1.0 · Keeper, policy engine and backtest.
