# v3: reserves held in NEAR Intents (NEP-245)

Design for a new vault version whose reserves live **inside `intents.near`** as NEP-245 balances, and whose rescues are paid **inside `intents.near`** to 1Click's deposit address, so NEAR Intents is in the rescue path. Written 2 December 2026. The keyless v2-beta vault `lifeline-v2beta.testnet` stays exactly as it is; this is a new contract (`contracts/vault-intents`) on a new account.

Sources are cited as `repo@commit path:line`. **[I]** is [`near/intents@16d04f6ec4401263f8914638710260da50bb46b0`](https://github.com/near/intents/tree/16d04f6ec4401263f8914638710260da50bb46b0), tag `defuse/v0.4.5`: the commit mainnet `intents.near` reports in `contract_source_metadata` (version 0.4.5), code hash `BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk`, read 2 December 2026. None of the cited files differ at the repo's head that day (`d6b0a75`). **[L]** is this repo at `d8680d2`. **[1C]** is 1Click's OpenAPI, `https://1click.chaindefuser.com/docs/v0/openapi.yaml` (version 0.1.10), and **[D]** the NEAR Intents docs (docs.near-intents.org).

## 1. What intents.near does, read from its source

### 1.1 Depositing a NEP-141 token

A token reaches an account's intents balance through `ft_transfer_call` to `intents.near` with 1 yoctoNEAR ([D] verifier-contract/deposits-and-withdrawals/deposits). Its `ft_on_transfer` ([I] contracts/defuse/src/contract/tokens/nep141/deposit.rs:19-39):

- names the token `nep141:<the token contract>`, from the predecessor (deposit.rs:27; crates/primitives/token-id/src/lib.rs:56-60). NEAR USDC is `nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1`.
- credits `sender_id` when `msg` is empty, or the account named in `msg` (a bare account ID, or JSON `{"receiver_id", "execute_intents", "refund_if_fails"}`) (deposit.rs:29-36; src/tokens/mod.rs:55-66).
- creates the receiving account if it's new; intents.near pays its own storage and has no storage-management methods (src/contract/tokens/mod.rs:24-29).
- **tells the receiver nothing.** Deposit-time notification was removed in this very commit, "fix(verifier): remove notifications on deposits (#374)"; the `Notify` branch is commented out (deposit.rs:46-61).

So a vault can't learn who funded it from a plain deposit. §3.2 uses `mt_transfer_call` instead, which does call the receiver.

### 1.2 NEP-245 transfers

[I] contracts/defuse/src/contract/tokens/nep245/core.rs:

| Method | Lines |
| --- | --- |
| `mt_transfer(receiver_id, token_id, amount: U128, approval: Option<(AccountId,u64)>, memo: Option<String>)` | 17-32 |
| `mt_batch_transfer(receiver_id, token_ids, amounts, approvals, memo)` | 36-56 |
| `mt_transfer_call(receiver_id, token_id, amount, approval, memo, msg) -> PromiseOrValue<Vec<U128>>` | 60-77 |
| `mt_balance_of(account_id, token_id) -> U128`, `mt_batch_balance_of(account_id, token_ids) -> Vec<U128>` | 122-136 |

Every transfer: exactly 1 yoctoNEAR (44, 90); `approvals` must be `None` (45, 91); the sender is `ensure_auth_predecessor_id()` (48, 94); refused if sender = receiver, lengths differ, an amount is 0, or the sender has no account (173-185); a locked sender can't send, a locked receiver can still receive (186-194); all are pausable (`#[pause(name = "mt_transfer")]`).

`mt_transfer_call` calls the receiver's `mt_on_transfer(sender_id, previous_owner_ids, token_ids, amounts, msg) -> PromiseOrValue<Vec<U128>>` ([I] crates/near/nep245/src/receiver.rs:7-14), handing it all remaining gas (core.rs:302-312). The return is the amount of each token to give back; `mt_resolve_transfer` refunds `min(returned, amount, receiver's balance)`, and a receiver that panics or returns something malformed has the whole amount refunded ([I] …/nep245/resolver.rs:32-36, 51, 74).

**A contract with no keys can move its own balance.** `ensure_auth_predecessor_id` accepts the predecessor while "auth by predecessor" is enabled, which it is for every account that hasn't switched it off ([I] src/contract/intents/state.rs:88-93; src/accounts.rs:31-36). Mainnet answers `is_auth_by_predecessor_id_enabled("wrap.near") = true`. The vault must never call `disable_auth_by_predecessor_id`: with no public keys registered in intents, that would lock it out of its own balance (accounts.rs:38-45). The vault has no method that calls it.

### 1.3 Withdrawing

`ft_withdraw(token: AccountId, receiver_id, amount: U128, memo, msg) -> PromiseOrValue<U128>`, 1 yoctoNEAR, sender by predecessor ([I] contracts/defuse/src/contract/tokens/nep141/withdraw.rs:25-50). `token` is the bare token account, not `nep141:…`. It sends `ft_transfer` (or `ft_transfer_call` if `msg` is set) and resolves to the amount actually withdrawn; a failed transfer is credited back by `ft_resolve_withdraw` (withdraw.rs:111, 141-193). The direct call can't attach a `storage_deposit` (it's `None`, withdraw.rs:44), so the receiver must already be registered with the token.

### 1.4 Fees, admins and pauses

`mt_transfer` and `ft_withdraw` charge no fee; the 1-pip fee applies only to negative `token_diff` intents ([I] core/src/intents/token_diff.rs:56-76). Roles can force-lock accounts, force-disable predecessor auth, force-withdraw and force-transfer, and transfers, deposits and withdrawals can be paused ([I] src/accounts.rs:48-83; nep141/withdraw.rs:197-200). Mainnet's `pa_all_paused` was `null` on 2 December 2026. **This is a new trust point** (§6, R-I1).

## 2. 1Click's INTENTS deposit type

[1C] `QuoteRequest.depositType`: `INTENTS` means "the account ID within NEAR Intents to which you should transfer assets"; `Quote.depositAddress` is then "the deposit address inside NEAR Intents (the verifier smart contract)". `refundType: INTENTS` refunds "to the `refundTo` Intents account". `recipientType` takes `DESTINATION_CHAIN`, `INTENTS` or `CONFIDENTIAL_INTENTS`.

Dry quotes on 2 December 2026 (no funds, no API key), NEAR USDC 3 → Hyperliquid perps USDC, `EXACT_INPUT`, slippage 100:

| depositType / refundType | amountOut (8 dp) | withdrawFee | timeEstimate |
| --- | --- | --- | --- |
| `ORIGIN_CHAIN` / `ORIGIN_CHAIN` | 268384058 | 31530000 | 30 s |
| `INTENTS` / `ORIGIN_CHAIN` | 268384058 | 31530000 | 20 s |
| `INTENTS` / `INTENTS` | 268384058 | 31530000 | 20 s |
| wNEAR 1.5 (`nep141:wrap.near`), `INTENTS` / `INTENTS` | 432903962 | 31530000 | 22 s |

Same price and flat fee, 10 s faster. With `refundType: INTENTS`, `refundTo` needn't exist as a NEAR account; with `ORIGIN_CHAIN` it must (a nonexistent one gave HTTP 400). One non-dry `INTENTS` quote (it commits to nothing) gave `depositAddress` `d8cb4180…2fb4`, a 64-hex implicit account, `deadline` 3 days out, and on intents.near that account has its implicit key registered and a zero balance. **1Click's signature covers `depositType`**: the repo's `signedQuotePayload` hash equals the SDK's `quoteHash` on all of these quotes, so [L] contracts/vault/src/quote.rs's signature check carries over unchanged.

**Confirmed on mainnet, 2 December 2026: 1Click settles a plain `mt_transfer` into an INTENTS deposit address.** [D] 1click-api/quickstart/making-a-request, step 3, describes funding an INTENTS quote through `/v0/generate-intent` and `/v0/submit-intent`, which a keyless contract can't sign. Step I8 paid a live INTENTS quote with a plain `mt_transfer` on intents.near instead: 3 USDC in, `SUCCESS`, 2.683794 USDC in the Hyperliquid perps balance 43.2 s after the payment's block, nothing refunded ([research/mainnet/SETTLEMENT.md](../research/mainnet/SETTLEMENT.md)). The payer was a plain account; the vault's transfer also carries the memo `"Lifeline rescue <quote_id>"`, which that run didn't send.

## 3. The vault, version 3

A new crate, `contracts/vault-intents`, forked from [L] contracts/vault. Everything v1 and v2-beta check stays; what changes is where the money sits and how it moves.

### 3.1 Set-up

```
new(intents: AccountId, assets: Vec<String>, quote_signer: String, setup: Option<PokeSetup>)
```

`intents` is the verifier (`intents.near` on mainnet). `assets` are the NEP-245 token IDs a reserve may hold, `nep141:<account>`, 1 to 8 of them, no repeats; **`assets[0]` is the USD stablecoin** (NEAR USDC on mainnet), and caps are in its base units. `setup` is v2-beta's `PokeSetup` ([L] contracts/vault/src/program.rs), checked the same way; without it the vault can't be poked. `get_config` shows all of it.

### 3.2 Deposits

1. **From an intents balance (the native path).** The user calls `intents.mt_transfer_call(receiver_id: vault, token_id, amount, msg: "")`. intents.near calls the vault's `mt_on_transfer`; the vault accepts only calls from `intents`, credits `sender_id` for each token that is in `assets` when the user has a policy, and returns the amount of any other token so intents.near refunds it. A panic would also refund everything, so the vault never panics after crediting.
2. **From a plain NEP-141 wallet.** The user calls `token.ft_transfer_call(receiver_id: vault, amount, msg: "")` as with v1. The vault's `ft_on_transfer` forwards the tokens into its own intents balance with `token.ft_transfer_call(intents, amount, msg: "")` and resolves to the unused amount: it credits only what intents.near accepted, and the token returns the rest to the user. Users don't need an intents account to start.

Either way the vault keeps **its own per-user ledger** and a per-asset total (`get_totals`). Anyone can push tokens to the vault's intents account without telling it (§1.1), so `mt_balance_of(vault)` may exceed the ledger, never the other way round; that inequality is what a reader checks.

### 3.3 Withdrawals

`withdraw(asset, amount, to_near: Option<bool>)`, 1 yoctoNEAR, any time:

- default: `intents.mt_transfer(user, asset, amount)`: the funds land in the user's own intents account.
- `to_near: true`: `intents.ft_withdraw(token, user, amount)` to the user's NEAR account (the user must be registered with that token).

The ledger is debited first; a callback credits back whatever didn't arrive (all of it on a failed `mt_transfer`, `amount − withdrawn` on `ft_withdraw`).

### 3.4 Rescues

```
rescue(user, asset, amount, deposit_address, recipient, quote_id, quote, signature)
```

The v1 rules, in v1's order ([L] contracts/vault/src/lib.rs:442-504), with `token` replaced by `asset`, plus:

- the asset must be in the user's `rescue_assets` (policy, §3.6);
- the quote check ([L] quote.rs:110-180) with these differences:

| Field | v1 / v2-beta | v3 |
| --- | --- | --- |
| `depositType` | `ORIGIN_CHAIN` | **`INTENTS`** |
| `refundType` | `ORIGIN_CHAIN` | **`INTENTS`**: a failed swap refunds the user's own intents account, never the vault's (1Click's refunds don't notify the receiver either, so a refund to the vault would sit outside its ledger) |
| `refundTo` | the user | the user |
| `originAsset` | `nep141:<tokens[0]>` | **exactly `asset`, which is in `assets` and the user's `rescue_assets`** |
| `amount`, `amountIn` | = amount | = amount |
| price | out + fee ≥ 99.7% of the 8-dp value; fee ≤ 1 USDC and ≤ ⅕ of the value | the same for `assets[0]`; for any other asset 1Click's signed price stands (the vault has no price feed), and fee ≤ 1 USDC and ≤ ⅕ of `amountOut + fee` |
| slippage | floor ≤ 1% below `amountOut`, `slippageTolerance` ≤ 100 | the same |
| everything else | `dry: false`, `EXACT_INPUT`, `DESTINATION_CHAIN`, Hyperliquid perps USDC, recipient = policy address, `depositAddress` = the one paid, ≤ 120 s old, no redirecting fields, signed by `quote_signer` | the same |

- **Caps in dollars.** A rescue's value is `amount` for `assets[0]`, and for any other asset the larger of `(amountOut + withdrawFee) / 100` (1Click's signed 8-dp price, in 6-dp USDC) and the signed `amountInUsd`. `max_per_rescue`, `max_per_day` and the 24 h window count that value.
- **No app-fee skim on other assets.** `appFees` aren't in the signed text and lower `amountOut`. For `assets[0]` the 99.7% check bounds them; for another asset a keeper's quote must state `amountInUsd` and deliver within 0.3% of it. A poke's quote comes from the pinned program, which adds no app fee. (Added after the independent review.)
- **Paying.** `intents.mt_transfer(deposit_address, asset, amount, memo: "Lifeline rescue <quote_id>")` with 1 yoctoNEAR, then `on_rescue_transfer`, which credits the ledger back and marks the record `refunded` if the transfer failed. No `storage_deposit` is needed: intents.near creates the account (§1.1), where v1 paid USDC's storage for every fresh deposit address ([L] lib.rs:548-551).
- The `rescue` event adds `asset` and `usd_value`, and `via`/`caller` for pokes as in v2-beta.

### 3.5 Pokes

v2-beta's `poke` and `on_health_result` ([L] contracts/vault/src/poke.rs), with:

- **Gas and storage.** The callback has 120 Tgas (v2-beta's 80, plus `mt_transfer` and its callback). The vault holds 0.003 NEAR from the poker and keeps 0.002 on a rescue for the records it writes; nothing is paid for the deposit address.

- **Which asset (I7, fixing R-I7).** The vault offers every asset in the user's `rescue_assets` whose reserve is above zero, in the user's order, stopping at `assets[0]` when it holds at least 2 USDC: a USD reserve of that size is never dust, so nothing after it can be needed. The vault can't price the other assets, so the program passes over any that are dust (§4) and spends the first that isn't. The answer must name an offered asset (`WRONG_ASSET` otherwise). Before I7 the vault offered only the first asset with anything in it, so a leftover of wNEAR ahead of USDC stopped every poke.
- **Input to the program** (§4): the first offered asset at the top level (`origin_asset`, `max_amount`, `min_amount`, and for another asset `max_usd`/`min_usd`), the rest in `fallbacks`, and `deposit_type` is `"INTENTS"`. For `assets[0]`, `max_amount` is `min(max_per_rescue, left today, reserve)` as before. For another asset, `max_amount` is the reserve in its units and `max_usd`/`min_usd` are `min(max_per_rescue, left today)` and 2 USDC. With one asset offered the input is exactly I4's.
- **"Covers the target."** The vault already recomputes health from the answer's `account_value` and `maintenance_margin`. It now also computes `needed = target × maintenance_margin − account_value` (6-dp USDC) and refuses a rescue answer with `UNDERSIZED` unless the quote's `minAmountOut / 100 ≥ needed`, or the rescue is as large as it may be: its value is within 1 USDC of `min(max_per_rescue, left today)`, or it spends the whole reserve of that asset. A program that asks for less than the account needs, when more was allowed, is refused.
- Then `check_rescue` with the asset, exactly as the keeper path.

### 3.6 Policy

v2-beta's policy plus `rescue_assets: Option<Vec<String>>`: the order in which assets are spent, each in `assets`, no repeats; missing means `[assets[0]]`. A user who holds wNEAR must list it to let a rescue sell it.

### 3.7 Storage

Unchanged per user (0.05 NEAR at the first `set_policy`). Reserves are keyed `(user, asset)` with asset IDs up to 128 bytes; `totals` adds one entry per asset; a rescue record adds `asset` and `usd_value`. Nothing is paid per rescue for token storage any more.

## 4. The program

`programs/health-check` keeps its answer format (the vault reads the same fields). New optional input fields:

```json
{"deposit_type":"INTENTS","max_usd":"3000000","min_usd":"2000000",
 "fallbacks":[{"origin_asset":"nep141:<usd token>","max_amount":"3000000","min_amount":"2000000"}]}
```

- `deposit_type: "INTENTS"`: the live quote (mainnet) and the stand-in quote (testnet) use `depositType: INTENTS` and `refundType: INTENTS`. Absent means `ORIGIN_CHAIN`, as today.
- `max_usd` present means the origin isn't the USD asset: the program sizes the rescue in USD (the same `size_rescue`, capped by `max_usd`, floored at `min_usd`), prices the asset with a dry 1Click quote for `max_amount` of it, and asks for `amountIn = ceil(usd × 100 / price)`, at most `max_amount`. **That pricing quote has the rescue's deposit type (INTENTS).** Found on testnet (I5): 1Click answers an `ORIGIN_CHAIN` quote for `nep141:wrap.near` that refunds `wrap.near` with HTTP 400 "Internal server error", because the refund account isn't registered with the token; the same quote with `INTENTS` deposit and refund prices normally. The USDC fee quote stays `ORIGIN_CHAIN`, as in v2-beta.
- `fallbacks` (I7): up to 4 further assets, each with its own `origin_asset`, `max_amount`, `min_amount` and optional `max_usd`/`min_usd`, no asset twice. The program tries the assets in order and skips one only when it is dust: its whole reserve is worth less than `min_usd` (or less than 1Click's fee) at its dry quote's price, or 1Click refuses that quote with HTTP 400 "Amount is too low…" (seen live on 2 December 2026: "…for bridge, try at least …" for 0.001 wNEAR, "…for the destination chain" for 0.1 wNEAR). Any other miss is still `unknown`, and no further asset is tried, so a flaky quote can't move a rescue to another asset. A rescue answer that skipped assets lists them in `skipped`. When every asset is dust the answer is `unknown`, naming each.
- Testnet: 1Click doesn't list testnet tokens, so the dry quotes price the mainnet twin (`usdc.lifeline-team.testnet` → NEAR USDC, `wrap.testnet` → `wrap.near`), and the stand-in signs a quote at that price: `amountOut = amountIn × price − withdrawFee`, a 1% floor.

**A new build means a new hash**: a new FastFS upload, a new OutLayer secret row (accessor `WasmHash` of the new hash, condition `Whitelist [<the v3 vault>]`), and the v3 vault pins that hash at init.

## 5. Testnet: there is no intents.near

[D] verifier-contract/introduction ("Deployment"): "There is no testnet deployment." On testnet `intents.testnet` and `defuse.testnet` exist but hold no code; the other likely names don't exist (checked 2 December 2026).

So, rather than a mock, **the real contract**: the exact bytes of mainnet `intents.near` (1,297,551 bytes, SHA-256 `a1afab98916d9f213746544dcf8e4e6bdb22c0be6bc5dfbd8ea8814c9922b547`, base58 = the code hash `BtA1BEFN…othk`), read with the RPC's `view_code` (a read, no transaction), are:

- **in the sandbox tests**, deployed by `near-workspaces`. `scripts/intents-wasm.mjs` fetches them and refuses any bytes whose hash differs; they aren't committed (MIT-licensed, NEAR Foundation, [I] LICENSE).
- **on testnet at `lifeline-intents.testnet`**: deployed and initialised in one transaction (`new` isn't `#[private]`, so a separate call could be front-run), with `{"config":{"wnear_id":"wrap.testnet","fees":{"fee":0,"fee_collector":"lifeline-intents.testnet"},"roles":{}}}` ([I] src/contract/mod.rs:119-131; config.rs:11-27): no fee and **no roles at all**, so nobody can lock, pause or force-move anything, and then its key may be deleted. Its code hash on chain equals mainnet's, which anyone can compare. (It still has its key on 2 December 2026; with no roles it has no admin either way, and deleting the key is left for after review.)

The test assets are `nep141:usdc.lifeline-team.testnet` (the team's stand-in USDC, as on every testnet vault) and `nep141:wrap.testnet` (testnet wNEAR). Nothing on testnet watches the deposit addresses, so a testnet rescue ends with the test USDC in the deposit address's intents balance (`mt_balance_of`), which is what the end-to-end checks.

## 6. Risks

- **R-I1, intents.near's admins (new).** On mainnet, intents.near's roles can lock the vault's account, force-withdraw or force-transfer from it, and pause transfers. A v1 vault holds plain NEP-141 tokens that only USDC's own admin could freeze; v3 adds intents.near's DAO and role holders as a trust point over the reserves themselves. They are named on chain (`acl_*` views) and the verify page should show them, as it shows OutLayer's keys.
- **R-I2, 1Click and contract deposits (answered in I8).** §2. 1Click settled a plain `mt_transfer` into an INTENTS deposit address on mainnet, 2 December 2026 ([research/mainnet/SETTLEMENT.md](../research/mainnet/SETTLEMENT.md)). The vault's own transfer adds a memo naming the quote; the first mainnet rescue by the v3 vault will show that too. `/v0/deposit/submit`, callable by anyone from the transaction hash, stays available as a nudge.
- **R-I3, refunds outside the ledger.** 1Click refunds a failed swap to the user's intents account (`refundType: INTENTS`); the user then sees it there, not in the vault's reserve. This is by design, and safer than refunding the vault silently.
- **R-I4, pricing other assets.** The vault can't price wNEAR itself. A rescue in it is bounded by the user's dollar caps measured at 1Click's signed price, and by the reserve. A bad 1Click price is the same trust as v1's.
- **R-I5, pauses.** If intents.near pauses `mt_transfer`, rescues and withdrawals fail and are credited back; deposits by `mt_transfer_call` stop too. Money stays in the vault's intents account.
- **R-I6, a live quote over the dollar cap (mainnet).** The program prices a non-USD asset with a dry quote for the whole reserve, then asks for the amount worth the cap. A live quote for that smaller amount may be priced slightly better, or the market may move, so its value can land a little above `max_per_rescue` and the vault refuses it (`OVER_PER_RESCUE`). Safe, but a missed rescue; a small headroom in the program's sizing would fix it. On testnet the stand-in quote is held to the cap exactly.
- **R-I7, a dust balance ahead of USDC stopped pokes (fixed in I7).** Before I7 a poke spent the first asset in the user's `rescue_assets` that held anything, so a leftover worth under 2 USD of another asset ahead of USDC was still picked; the program couldn't quote it and answered `unknown`. Found by the independent review, 2 December 2026. Now the vault offers every asset up to the USD one and the program passes over dust (§3.5, §4). What is left: the vault can't check that a skipped non-USD asset really was dust, so it trusts the pinned program to skip only dust, as it already trusts its reading of Hyperliquid; every v1 rule still applies to the asset it spends.
- Everything in [docs/v2-design.md §5](v2-design.md#5-risks-and-unknowns) still applies to pokes (R1 OutLayer's keys, and the rest).

## 7. Build plan

| Step | What | Check |
| --- | --- | --- |
| I1 | This design | — |
| I2 | `contracts/vault-intents`: init, ledger, `mt_on_transfer`, forwarded `ft_on_transfer`, withdraw both ways, the INTENTS quote check, dollar caps, rescue by `mt_transfer`, poke with `UNDERSIZED` | unit tests for each path and every refusal |
| I3 | Sandbox with the real intents.near wasm: deposit both ways, withdraw both ways, a rescue paid inside intents, and every v1 refusal again on the intents path (wrong recipient, over cap, reused deposit address, rewritten quote, replayed quote, an asset not allowed), plus a poke through the mock OutLayer | `cargo test` |
| I4 | The program's `deposit_type`, `max_usd`, wNEAR pricing; reproducible build | `cargo test`; the build's hash |
| I5 | Testnet: `lifeline-intents.testnet` (mainnet's bytes, no roles), the program on FastFS with its secret row, `lifeline-v3b.testnet` (after `lifeline-v3.testnet` showed the pricing bug above), a user with USDC and wNEAR reserves, pokes from unrelated accounts | rescues paid from the intents balance; `outlayer-verify`. Done 2 December 2026: [research/v3/RESULTS.md](../research/v3/RESULTS.md) |
| I6 | `THIRD_PARTY_NOTICES`: the verifier's MIT notice, linked where its wasm is fetched and deployed | — |
| I7 | R-I7: the vault offers every asset up to the USD one, the program passes over dust; a new program hash, FastFS upload, secret row and vault account (`lifeline-v3c.testnet`) | unit and sandbox tests; a testnet poke with wNEAR dust ahead of USDC that rescues in USDC |
| I8 | R-I2 on mainnet: a plain account pays a live INTENTS quote with `mt_transfer` on intents.near, as the vault does | Done 2 December 2026: `SUCCESS`, 2.683794 USDC on Hyperliquid ([research/mainnet/SETTLEMENT.md](../research/mainnet/SETTLEMENT.md)) |
| I9 | `lifeline-v3d.testnet` keyless, then a poke from an account made for it with no role | Done 2 December 2026: rescue paid inside the verifier, OutLayer task 426926 PROVEN ([research/v3/RESULTS.md](../research/v3/RESULTS.md)) |
| I10 | `lifeline-intents.testnet` keyless, after reading back mainnet intents.near's code hash | Done 2 December 2026: both accounts at 0 keys |
| I11 | The vault's setup check holds every v3 vault to a poke minimum of at least 0.05 NEAR | unit tests; step F's init arguments pass it |
| F | v3 on mainnet, keyless, as `vault-v3.lifeline-hq.near` | Prepared and dry-run ([scripts/step-f](../scripts/step-f/README.md)); `--send` stays locked until approval |

Every step above is merged and released as v1.16.0, and both testnet runs and the mainnet payment are checked live on the [verify page](https://lifeline.prashantthakur.dev/verify#v3).
