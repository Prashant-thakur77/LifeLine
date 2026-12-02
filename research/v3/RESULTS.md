# v3 on testnet: a stranger's poke, a rescue paid inside NEAR Intents

Step I5 of [docs/v3-intents.md](../../docs/v3-intents.md), 2 December 2026, all on NEAR testnet with test tokens. Nothing touched mainnet; the only mainnet calls were reads (intents.near's code by `view_code`) and dry 1Click quotes, which move nothing.

## Said plainly

- **There is no intents.near on testnet**, so `lifeline-intents.testnet` is a copy: mainnet intents.near's exact bytes (code hash `BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk`, the same on both chains), initialised with no fee and no roles. The contract is MIT-licensed by NEAR Foundation; its notice is in [THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES). Nobody at NEAR Intents runs it, and 1Click doesn't watch it, so a rescue ends with the test tokens in the deposit address's balance on this copy. Whether 1Click settles a plain `mt_transfer` into an INTENTS deposit address on mainnet is still unconfirmed (design §2, R-I2).
- **The trigger was set above the account's health on purpose**, as in v2-beta's E4: the policy names a public Hyperliquid testnet trader's address (`0xb3fc…2654`, health about 1.8), with trigger 2.5. The quotes are signed by the team's testnet stand-in for 1Click.
- **wNEAR is priced from mainnet**: the program's dry quote asks 1Click for `nep141:wrap.near`, the mainnet twin of `wrap.testnet`.

## What's on chain

| | |
| --- | --- |
| Verifier | [`lifeline-intents.testnet`](https://testnet.nearblocks.io/address/lifeline-intents.testnet): mainnet's intents.near v0.4.5 bytes, `new({"config":{"wnear_id":"wrap.testnet","fees":{"fee":0,"fee_collector":"lifeline-intents.testnet"},"roles":{}}})` in the same transaction as the deploy. It still has the full-access key it was created with |
| Vault | [`lifeline-v3b.testnet`](https://testnet.nearblocks.io/address/lifeline-v3b.testnet), code hash **`ec1kkZPfGhysknrBUWwxfhSNRwW5vwcyqKCbhy6hqAb`**: `cargo near build reproducible-wasm` of `cc04483` (#85 and #87 after the review fixes below), 341,916 bytes, redeployed over its first build, `43MLKqEcuExoY9a74soUrsxCGXtyRKpaa9TtTvaMY1tT` (`b42a118`, kept on GitHub as the tag `v3-testnet-b42a118`; the rebase replaced that commit on the branch). Assets `nep141:usdc.lifeline-team.testnet` (the USD asset) and `nep141:wrap.testnet`. It keeps its key until the v3 PRs are verified |
| Program it pins | SHA-256 `e5725876caa425301e8a770b14f2731d2827af4eb2d9b061b4ba3e4535f634d2`, 564,105 bytes, the reproducible build of `85ce72e` (#86), the same bytes on two builds, served by [FastFS](https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/e5725876caa425301e8a770b14f2731d2827af4eb2d9b061b4ba3e4535f634d2.wasm). Its secret row: owner `lifeline-team.testnet`, profile `stand-in-v3b`, accessor this hash, condition `Whitelist [lifeline-v3b.testnet]` |
| First vault | [`lifeline-v3.testnet`](https://testnet.nearblocks.io/address/lifeline-v3.testnet): the same vault code, pinning I4's first build `97350f6b…942e` (profile `stand-in-v3`). It paid the first rescue inside the verifier, then showed the wNEAR pricing bug below; its reserve was moved out |
| User | `alice.lifeline-team.testnet`: warn 3.0, trigger 2.5, target 3.0, 3 USD a rescue, 10 a day, 30 s cooldown, pokes allowed, `rescue_assets` USDC then wNEAR |
| After the last poke | reserve 7 test USDC and 0.068855974854579395231744 wNEAR; `get_totals` equals the vault's `mt_balance_of` on the verifier for both, to the unit |

## The rescues

| Vault | Asset | Poked by | Transaction | Paid inside the verifier | TEE run |
| --- | --- | --- | --- | --- | --- |
| `lifeline-v3.testnet` | 3 test USDC | `lifeline-runner.testnet` | [`2pUpCE1S…`](https://testnet.nearblocks.io/txns/2pUpCE1Sa2nK55BNH5d1QpSF7CnzxGoXNQjrKo6B6LDQ) | `c7a86c1e…1b29` holds 3000000 | PROVEN, task 423916, wasm `97350f6b…942e` ([bundle](v3-usdc-attestation-bundle.json)) |
| `lifeline-v3b.testnet` | 0.963064199083565514752 wNEAR, valued 3.000000 USD | `lifeline-runner.testnet` | [`9bDZyqAi…`](https://testnet.nearblocks.io/txns/9bDZyqAikimJgbyeqE2KyeTbQR8vY56ktjXW6rR9KDsu) | `9db3f010…3e0b` holds 963064199083565514752000 | PROVEN, task 423932, wasm `e5725876…34d2` ([bundle](v3b-wnear-attestation-bundle.json)) |
| `lifeline-v3b.testnet` | 3 test USDC | `lifeline-e4-poker.testnet` | [`9iDaeaJy…`](https://testnet.nearblocks.io/txns/9iDaeaJy8TuZ5LoEavWC2zRpvZoARZZrRnYNbWL5nuDQ) | `62900b6f…a65d` holds 3000000 | PROVEN, task 423933, wasm `e5725876…34d2` ([bundle](v3b-usdc-attestation-bundle.json)) |
| `lifeline-v3b.testnet`, **the reviewed build** | 0.968079826061855090016256 wNEAR, valued 3.000000 USD | `lifeline-e4-poker.testnet` | [`ERukkbtZ…`](https://testnet.nearblocks.io/txns/ERukkbtZyp6FurjoHp3ynYyNiVopCUBbGNyCCeg8gV9M) | `1c6ab393…9be8` holds 968079826061855090016256 | PROVEN, task 424010, wasm `e5725876…34d2` ([bundle](v3b-reviewed-wnear-attestation-bundle.json)) |

Each: the poke named the asset it picked (USDC first; wNEAR when the order said so); OutLayer ran the pinned program, whose input said `"deposit_type":"INTENTS"`; the program read health about 1.78 to 1.81, under the 2.5 trigger on both reads; the vault checked the answer, the INTENTS quote and every v1 rule, then `mt_transfer`red the amount to the deposit address inside the verifier. The `rescue` events carry `asset`, `usd_value`, `"via":"poke"` and the caller; every transaction's final value is `true`, with no failed receipt.

**The wNEAR rescue** was sized in dollars: the program priced 2 wNEAR with a dry 1Click quote for `wrap.near`, sized the rescue to the 3 USD cap, and asked the stand-in for `amountIn` 0.963064 wNEAR; the vault counted it at `(amountOut + withdrawFee) / 100` = 3000000, exactly the cap, which is as large as it may be, so the "covers the target" rule passed (needed was 3 × 347.501317 − 617.987326 = 424.52 USD).

**What a poker paid.** On the first build each attached 0.03 NEAR and got back 0.02848 to 0.02879: OutLayer's unused deposit and the vault's whole 0.001 held part, so a poke cost only OutLayer's charge, 0.0012094 to 0.0015157 NEAR, plus gas. The reviewed build holds 0.003 and keeps 0.002 of it on a rescue for the records it writes (the review found the vault was paying that storage itself): its poke got back 0.0267531, so it cost 0.0012469 to OutLayer and 0.002 to storage. v2-beta's cost 0.0025 the same way, most of it USDC storage for the deposit address, which the verifier doesn't need. The reviewed build's callback burned 4.99 Tgas of its 120.

`outlayer-verify bundle research/v3/<name>-attestation-bundle.json --offline` gives PROVEN for all three, every layer PASS (Intel TCB `UpToDate`).

## What went wrong, and was fixed

1. **Hyperliquid testnet answered HTTP 502** to the first poke ([`A9D5GyCw…`](https://testnet.nearblocks.io/txns/A9D5GyCwZ3D1mJTPhBTs8BCsSqmGBxQLtHJVpozP3r95), task proven). The program answered `unknown` with `API_ERROR: HTTP 502`; nothing moved and the poker got its held part back. The poke 30 s later rescued. This is R3/R5 of the v2 design, working as designed.
2. **1Click refused the wNEAR pricing quote** ([`4REkSKVu…`](https://testnet.nearblocks.io/txns/4REkSKVu6P94FKGmFmcvshh4yhZav7H93zwJKMPhD95y)): `the dry quote was refused: HTTP 400: Internal server error`, so `unknown`, nothing moved. Reproduced by hand: an `ORIGIN_CHAIN` quote for `nep141:wrap.near` refunding `wrap.near` gets that 400; with `INTENTS` deposit and refund types the same quote prices (2 wNEAR → 5.908 USDC). On mainnet the same would hit any user not registered with the token. Fixed in #86 (`85ce72e`): another asset's pricing quote takes the rescue's deposit type. A vault's program is fixed at init, so the fixed build went on a new vault account, `lifeline-v3b.testnet`, with the same vault code; the user's reserve moved across by both withdrawal paths and both deposit paths (below).

## The independent review, and what changed

A reviewer that hadn't written the code checked contracts/vault-intents against the verifier's source at `16d04f6` and found no critical issue: no way to credit a reserve the vault didn't receive, for the ledger to exceed the vault's balance on the verifier, or to pay twice. Fixed in `38501b3` and `829933e` (#85, #87), then redeployed above:

- **A keeper could skim an app fee from a rescue in another asset.** `appFees` aren't in the text 1Click signs, and lower `amountOut`; for USDC the vault already bounds that, for wNEAR it couldn't. Now a keeper's quote for another asset must state its signed `amountInUsd`, must deliver within 0.3% of it (`amountOut + withdrawFee`), and counts the larger of the two against the caps. A poke's quote comes from the pinned program, which adds no app fee, so it needn't state it.
- **The poke callback's gas** went from 80 to 120 Tgas: it now also attaches `mt_transfer` and its callback, and may read up to 200 rescue records.
- **Storage**: the vault paid for each poke rescue's record and deposit-address entry from its own balance. It now holds 0.003 NEAR from the poker and keeps 0.002 on a rescue.
- **Tests**: the sandbox now runs NOT_KEEPER, NO_POLICY, PAUSED, COOLDOWN, OVER_DAILY and INSUFFICIENT_RESERVE against the real verifier, checks `get_totals` after rescues, a refunded rescue and a withdrawal that bounces (an account not registered with the token), the app-fee skim, and a wNEAR poke.

Left as it is, and said in the design (R-I7): a poke spends the first asset in the user's order that has any reserve, so a dust balance of another asset ahead of USDC makes pokes answer `unknown` until the user reorders or withdraws it. Also not measured: the callback's gas with a full 24-hour window.

## Every transaction, 2 December 2026

| Step | Transaction |
| --- | --- |
| Program `97350f6b…` to FastFS (fails on purpose, as `outlayer upload` does) | [`6moCBx63…`](https://testnet.nearblocks.io/txns/6moCBx63mJADgaHA8vwV9EyKVQsfBhKNRv4YXErMvRam) |
| Its secret row, profile `stand-in-v3`, whitelist `lifeline-v3.testnet` | [`7ZHCQioJ…`](https://testnet.nearblocks.io/txns/7ZHCQioJppJ7j9SFeeHByYs7uxYcqDbHCUua9qWRp4a1) |
| Create `lifeline-v3.testnet`, `lifeline-intents.testnet` (faucet) | [`2oZ4PYk8…`](https://testnet.nearblocks.io/txns/2oZ4PYk8i1Xq9FSbNheSnuYYHoui4bhhV1tP5HBkaEdm), [`G5aDZAyy…`](https://testnet.nearblocks.io/txns/G5aDZAyyZ2EVZ6FG17uo1YQK5biVCEJnjdh6kQGMM6eV) |
| 5 test NEAR to the verifier for its 1.3 MB of code | [`HS9Z1QiD…`](https://testnet.nearblocks.io/txns/HS9Z1QiDf1kP3WyJnuWCYkYcKzwYnhRsko2z8Yn4PwdU) |
| Deploy and `new` the verifier, one transaction | [`2BRvyJ57…`](https://testnet.nearblocks.io/txns/2BRvyJ57Th9teJnKVaH8QERQEkB9DmpaHX9ysU5EtgrL) |
| Deploy and `new` `lifeline-v3.testnet` | [`3VKDTWqc…`](https://testnet.nearblocks.io/txns/3VKDTWqczgSvVimttuWjDgxL4uNHruhi4zDVasH8TEEM) |
| 3 test NEAR to the user | [`3NJoXpnJ…`](https://testnet.nearblocks.io/txns/3NJoXpnJGu7RM2T6wjpzsavUKbB9VYrK5LUXxgCeLsjT) |
| `pnpm v3 register` (the verifier and vault on both tokens) | [`8VAoW5sM…`](https://testnet.nearblocks.io/txns/8VAoW5sMKK6p7BJUBtivcsTQWV79JUsMPp47TpYUQgzo), [`3QmuKofH…`](https://testnet.nearblocks.io/txns/3QmuKofHoKZGJVd2NUr84h26gHxrHoCniVBUe8roaiHj) |
| `fund`: 13 test USDC minted, 2 NEAR wrapped | [`5jPzz8QE…`](https://testnet.nearblocks.io/txns/5jPzz8QEW7TqnqoJX3V1jtdTsLprA2wkgoHva8ajXD7d), [`A7gRBVw2…`](https://testnet.nearblocks.io/txns/A7gRBVw2DUhYmZJnw1QpFcfgDtevRonBrYgwaQVkFLNj) |
| `into-intents`: 10 USDC and 2 wNEAR into the user's account on the verifier | [`AuHDzpvW…`](https://testnet.nearblocks.io/txns/AuHDzpvWETeS56M9EKhdLV71HWgA6GFySkMNisPA8Gp7), [`6ZYL3mvX…`](https://testnet.nearblocks.io/txns/6ZYL3mvXzex27YTamkGwY27nSL1FCwZGHxTE6wS5XC5F) |
| `policy` | [`G53L4vgN…`](https://testnet.nearblocks.io/txns/G53L4vgNjmKRgKDhHKpvMZY2zsLXLcvvgGmMSiffY3to) |
| `deposit`: `mt_transfer_call` 10 USDC, 2 wNEAR into the vault | [`GU7cjkJo…`](https://testnet.nearblocks.io/txns/GU7cjkJoBLyjb5Z7McGZgT73qfWC3ErRArS8FupTSrip), [`FK1mnCWV…`](https://testnet.nearblocks.io/txns/FK1mnCWVpNzUn5yLFgoRB7G7oshJxdWztjQR6xyHfmTt) |
| `wallet-deposit`: 3 USDC by `ft_transfer_call` to the vault, forwarded into the verifier | [`58ErdbPw…`](https://testnet.nearblocks.io/txns/58ErdbPwECCZbc3LdGe83n2K4UxvLxrRTgQX3dqb5XXr) |
| Poke: Hyperliquid 502, `unknown` | [`A9D5GyCw…`](https://testnet.nearblocks.io/txns/A9D5GyCwZ3D1mJTPhBTs8BCsSqmGBxQLtHJVpozP3r95) |
| **Poke: 3 USDC rescued inside the verifier** | [`2pUpCE1S…`](https://testnet.nearblocks.io/txns/2pUpCE1Sa2nK55BNH5d1QpSF7CnzxGoXNQjrKo6B6LDQ) |
| `order wnear only` | [`Aybd3xZn…`](https://testnet.nearblocks.io/txns/Aybd3xZnHHiH3komP4EHUjHXmeaTjAbAsfTBnDJADsgK) |
| Poke: wNEAR pricing quote refused, `unknown` | [`4REkSKVu…`](https://testnet.nearblocks.io/txns/4REkSKVu6P94FKGmFmcvshh4yhZav7H93zwJKMPhD95y) |
| Program `e5725876…` to FastFS | [`FF8TDKCY…`](https://testnet.nearblocks.io/txns/FF8TDKCYTJwLoNEZvBAehA9zSCRv9Cv6xnc1z1K9JHAU) |
| Create `lifeline-v3b.testnet` | [`n6AMFNKJ…`](https://testnet.nearblocks.io/txns/n6AMFNKJ9RZ92NFwKbtUoVrERuVrhnLiPx8JQoHkStU) |
| Its secret row, profile `stand-in-v3b`, whitelist `lifeline-v3b.testnet` | [`DAg4qtQz…`](https://testnet.nearblocks.io/txns/DAg4qtQzAbrtR6zHnRJ8jxG5YxHbYd88YZKmKSyJ5ejN) |
| Deploy and `new` `lifeline-v3b.testnet` | [`Cpf4JEjz…`](https://testnet.nearblocks.io/txns/Cpf4JEjzdbELQwBg8zvL8g7izTMxvPLuNgm5THUWHfUJ) |
| `register`, `policy` on v3b | [`CShmWwku…`](https://testnet.nearblocks.io/txns/CShmWwkuzXkM9Zu2cd6q8qSFyz3q7JVJm99SEVK7GgTt), [`C1QnSFBD…`](https://testnet.nearblocks.io/txns/C1QnSFBDzMQQg53mp62poG7NWV8y6DtMgbnhnhQPrT3d), [`5NrFA8gi…`](https://testnet.nearblocks.io/txns/5NrFA8giqwGGzhCw31Fbzuvev83jubc5h2afs4N5Pai1) |
| `move`: withdraw 10 USDC to the user's intents account and 2 wNEAR to their NEAR account from v3; `mt_transfer_call` the USDC and wallet-deposit the wNEAR into v3b | [`61s2SyD1…`](https://testnet.nearblocks.io/txns/61s2SyD1XWdPWByvHUyxNZ1kQWn1fcgvHyv9f9epvwVm), [`HupCNMUr…`](https://testnet.nearblocks.io/txns/HupCNMUrrcekCWQCtVoe7m7RgrYaspBR23AWyyKc9PUE), [`ADZ6bx5S…`](https://testnet.nearblocks.io/txns/ADZ6bx5SK6Rats2vsZJLDEC2Gx7Pz3dhEc4Nfd2tocEf), [`EVEpmdRX…`](https://testnet.nearblocks.io/txns/EVEpmdRXvzhXfNtcQhe8FAJVEve8vQC1f9h31zuZQPaZ) |
| `order wnear only` | [`GP8H8wcK…`](https://testnet.nearblocks.io/txns/GP8H8wcKDr2jANoDxrdVZZgCk86HowEubTqnpszcMu5V) |
| **Poke: 0.963 wNEAR rescued inside the verifier** | [`9bDZyqAi…`](https://testnet.nearblocks.io/txns/9bDZyqAikimJgbyeqE2KyeTbQR8vY56ktjXW6rR9KDsu) |
| `order usdc` | [`fTWqLRDE…`](https://testnet.nearblocks.io/txns/fTWqLRDEpMQcpGwaDoTM5zRXYrYQHD1vYX14zsX7DKx) |
| **Poke: 3 USDC rescued inside the verifier** | [`9iDaeaJy…`](https://testnet.nearblocks.io/txns/9iDaeaJy8TuZ5LoEavWC2zRpvZoARZZrRnYNbWL5nuDQ) |
| Redeploy `lifeline-v3b.testnet` with the reviewed build (code only, state kept) | [`Gci3jmBL…`](https://testnet.nearblocks.io/txns/Gci3jmBLZxWEFfq8Kd3utT8dUzR5PHSVn72BZtbSge8r) |
| `order wnear only` | [`DHuvD4uH…`](https://testnet.nearblocks.io/txns/DHuvD4uHawhZYXGv6V3BBLS2w9YYDekGQ1zmoK3AkuoD) |
| **Poke on the reviewed build: 0.968 wNEAR rescued inside the verifier** | [`ERukkbtZ…`](https://testnet.nearblocks.io/txns/ERukkbtZyp6FurjoHp3ynYyNiVopCUBbGNyCCeg8gV9M) |
| `order usdc`, so the 0.0689 wNEAR left (R-I7's dust) doesn't stand ahead of USDC | [`ApNoBU8f…`](https://testnet.nearblocks.io/txns/ApNoBU8fRqWPgK5Z2haNXKVdSQPeapyG15B5DMsuwcmm) |

## Check it yourself

```sh
pnpm v3 check     # the verifier copy's code hash (mainnet's), the vault's build, program, reserve, totals and intents balances
outlayer-verify bundle research/v3/v3b-wnear-attestation-bundle.json --offline
outlayer-verify tx 9bDZyqAikimJgbyeqE2KyeTbQR8vY56ktjXW6rR9KDsu --network testnet --api https://testnet-api.outlayer.ai
cd contracts/vault-intents && git checkout cc04483 && cargo near build reproducible-wasm   # code hash ec1kkZPf…hqAb (b42a118, tag v3-testnet-b42a118: 43MLKqEc…Y1tT)
```
