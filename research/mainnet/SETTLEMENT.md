# 1Click settles a plain `mt_transfer` into an INTENTS deposit address (mainnet)

On 2 December 2026, 18:02 UTC, 3 USDC held inside `intents.near` was paid to a live 1Click INTENTS deposit address with a plain NEP-245 `mt_transfer`, the call the v3 vault (`contracts/vault-intents`, `send_rescue`) makes, without its memo (see below). 1Click settled it: **2.683794 USDC reached the Hyperliquid perps balance 43.2 s after the payment's block**, by Hyperliquid's ledger time, and 1Click reported `SUCCESS` at 102.6 s. Nothing was refunded.

This closes the open question R-I2 in [docs/v3-intents.md](../../docs/v3-intents.md): on testnet the vault can only pay the stand-in settler, because 1Click has no testnet.

## The setup

| What | Value |
| --- | --- |
| Paying account | NEAR implicit account [`6ec40459…5b07`](https://nearblocks.io/address/6ec40459e3361fc31f17be1c7cdaed2f6104b4f22fb59b097f28ac09bdd85b07), created for this check. A plain account: no contract. `vault.lifeline-hq.near` and `keeper.lifeline-hq.near` were not used or touched |
| Funding | 4.963623 native USDC and about 0.62 NEAR sent to it by the team |
| Recipient | Hyperliquid `0x1311b80F726cfA860b948037b455882713908De0`, perps balance 4.146673 USDC before |
| Quote | Non-dry, `depositType: INTENTS`, origin `nep141:17208628…133a1` (native USDC inside `intents.near`), destination `1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054`, `refundType: INTENTS` to the paying account, 3 USDC in |
| Command | `pnpm settlement check`, then `fund --send`, then `pay --send` ([scripts/src/intents-settlement.ts](../../scripts/src/intents-settlement.ts)) |

## What happened

| Step | When (UTC) | Transaction |
| --- | --- | --- |
| Register the account on USDC (`storage_deposit`, 0.00125 NEAR) | 17:33:01.5, block 227246495 | [`NdA9GUKf…`](https://nearblocks.io/txns/NdA9GUKfP1jzrhwR1vca5V8D7aX7e3LayLmbL5sJsL2) |
| `ft_transfer_call` of 3 USDC to `intents.near`, msg `""`: `mt_mint` 3 USDC to the account | 18:01:56.6, block 227249433 | [`DiM72MzM…`](https://nearblocks.io/txns/DiM72MzMensSzuX6WzfvsgntGnEFqKZ2QyikPHMdfeu4) |
| Live quote `18c0a223-7da9-4f86-a0d5-d0f5f84529f8`, checked: signed by 1Click's key, recipient, asset, amount, INTENTS refund and minimum as asked | just before 18:02:11 | |
| `mt_transfer` of 3 USDC on `intents.near` to deposit address `52a94c1d…3174`, 1 yoctoNEAR, 20 Tgas | 18:02:11.2, block 227249456 | [`7SL7qocA…`](https://nearblocks.io/txns/7SL7qocAFqkziMV8xW9iqESQjCgyDKvABqLSH1QMp5ZD) |
| 1Click status `PENDING_DEPOSIT` | +4.7 s | |
| 1Click status `PROCESSING` | +7.3 s | |
| Hyperliquid credits 2.683794 USDC to the perps balance (18:02:54.4 on Hyperliquid's ledger), seen by the script as 4.146673 → 6.830467 USDC | +43.2 s on Hyperliquid's clock, +44.9 s seen | [`0x3185a1d1…`](https://app.hyperliquid.xyz/explorer/tx/0x3185a1d1d7a5e50232ff044a1750ed010100b9b772a903d4d54e4d2496a9beec) |
| 1Click status `SUCCESS` | +102.6 s | |

1Click's final status for the deposit address: `amountIn` 3000000, `amountOut` 268379400 (2.683794 USDC), `withdrawFee` 31530000 (0.3153 USDC), `slippage` 0, `refundedAmount` 0. Its intent hashes were `3LGSvXLFGQvRNQPDrsHcv41ApxubV6RLAMpHX2QChqik` and `CRRs6C3RxXC4U9uAYaRwnaxcEC5vbZQzBBsbZU8KTG6s`, its NEAR transactions `7SL7qocA…` (ours), `EW8Tie1J…`, `5P1XbATM…` and `GsNmTVZf…`, and its destination hash `0x9c847ca22e54ddbfe37be81885aeba5aef453e9405c90c6664f9727bdb628ab3`.

## Checked independently

- The Hyperliquid balance rose by 2.683794 USDC, exactly 1Click's `amountOut`, read from Hyperliquid's `clearinghouseState` after the run. Hyperliquid's `userNonFundingLedgerUpdates` records it as a `send` of 2.683794 USDC, fee 0, from `0x6b9e773128f453f5c2c60935ee2de2cbc5390a24` (the account 1Click paid the mainnet rescue of 14 November from too) to `0x1311…8De0`, hash `0x3185a1d1…beec`.
- The account's `intents.near` balance is 0 afterwards (`mt_balance_of`), so no part of the 3 USDC was refunded or left behind.
- 1Click's `/v0/status` still reports `SUCCESS` for `52a94c1d…3174` after the run.

## Cost

3 USDC in, 2.683794 USDC out: 0.3153 USDC flat withdraw fee and about 0.0009 USDC (0.03%) beyond it. NEAR spent: about 0.0029, of which 0.00125 is the USDC storage deposit. The account still holds 1.963623 USDC and about 0.6159 NEAR.

## What this doesn't prove

- The payer was a plain account, not the v3 vault, and the call differs in one field. Both are `mt_transfer` on `intents.near` with 1 yoctoNEAR, the token, the exact amount, the deposit address and no approval; this check sent `memo: null`, while the vault sends `memo: "Lifeline rescue <quote_id>"` (`contracts/vault-intents/src/lib.rs`, `send_rescue`). A memo is free text in the verifier's `mt_transfer` event, and this check didn't test whether 1Click reads it. The v3 vault itself has only run on testnet.
- One payment of one size on one route (NEAR USDC inside `intents.near` to Hyperliquid perps USDC). Dust, other assets and refunds weren't exercised on mainnet.

## Run it yourself

Needs a plain mainnet account with at least 3 native USDC and some NEAR, its key in `.env` (`SETTLEMENT_NEAR_ACCOUNT`, `SETTLEMENT_NEAR_PRIVATE_KEY`) or in `~/.near-credentials/mainnet/`, and `HL_MAINNET_ADDRESS`. `check` only reads; the other two spend real money (3 USDC, capped at 5).

```sh
pnpm settlement check
pnpm settlement fund --send
pnpm settlement pay --send
```
