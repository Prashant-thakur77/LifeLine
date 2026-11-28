# v2-alpha: a keyless vault that has paid a rescue (testnet)

On 28 November 2026 a new testnet vault, [`vault-v2.soham-lifeline.testnet`](https://testnet.nearblocks.io/address/vault-v2.soham-lifeline.testnet), was deployed with the same reproducible build as every other Lifeline vault, and its only key was deleted. Then a keeper whose only key can call `rescue` on it paid one test rescue. Everything here is NEAR testnet, with test USDC. Mainnet and the v1 vaults weren't touched.

It is the second keyless vault. The first, [`lifeline-keyless.testnet`](https://testnet.nearblocks.io/address/lifeline-keyless.testnet) (24 November, [contracts/vault](../../contracts/vault/README.md#a-keyless-vault)), has no rescues: the keeper its policy names holds a key for the v1 testnet vault only. This one adds a keeper that can rescue on it, and the rescue.

## What's on chain

| | Read back on 28–29 November 2026 |
| --- | --- |
| Vault | [`vault-v2.soham-lifeline.testnet`](https://testnet.nearblocks.io/address/vault-v2.soham-lifeline.testnet) |
| Code hash | `FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq`: the reproducible build of commit `37e98488` ([how to rebuild](../../contracts/vault/README.md)), the same as `vault.lifeline-team.testnet` and `vault.lifeline-hq.near`. The wasm was hash-checked before it was deployed |
| Set up with | `new(tokens: ["usdc.lifeline-team.testnet"], quote_signer: "ed25519:82DdwitgHq5bvhASvXLPn2Anwc2YtJthFYXv616pej8U")`, exactly what `get_config` shows for `vault.lifeline-team.testnet` |
| Vault's keys | **none** (`view_access_key_list` returns `[]`). Its only key, the full-access key `ed25519:HSTTaa69bg8R9s8rowry26gZQKM6VS62YUaMHjW6oXTs`, was deleted in [HMQc4jRJ…](https://testnet.nearblocks.io/txns/HMQc4jRJbpMg1ijZV6hHwvTzZJhuC2naFzsQe4Wdonp4) |
| Keeper | [`keeper-v2.soham-lifeline.testnet`](https://testnet.nearblocks.io/address/keeper-v2.soham-lifeline.testnet). One key, `ed25519:AG5QE7xQJoduwJvqAtCm4JLcm442UwBZpuJBqARNNtEg`: a function-call key for `rescue` on `vault-v2.soham-lifeline.testnet`, nothing else, with a 0.25 NEAR gas allowance. It never had a full-access key and has no contract code |
| User | `soham-lifeline.testnet`. Policy: alice's testnet policy, naming keeper-v2 (warn 1.8, trigger 1.5, target 2.0, at most 25 USDC per rescue and 50 a day, 30 s cooldown) |
| After the rescue | `get_rescue_count` = **1**, reserve 8 of the 10 test USDC, the record shows `refunded: false` |

With no keys on the vault account, nobody, the team included, can deploy other code to it, act as it, or delete it. Its contract still runs for everyone: the user can deposit, change or pause their policy and withdraw, and only the keeper the user names can call `rescue`, within the policy's limits.

## Every transaction, 28 November 2026 (UTC)

All are final, and none has a failed receipt (checked on testnet's archival node).

| Time | Step | Signed by | Transaction | Result |
| --- | --- | --- | --- | --- |
| 10:42:51 | Create the vault account, 2.6 NEAR, one full-access key | soham-lifeline.testnet | [DjDPFoGt…](https://testnet.nearblocks.io/txns/DjDPFoGtJvnq8qqCms8dRbWxGgpWxToF1NLEHJLbbHX9) | ok |
| 10:43:04 | Deploy the wasm and call `new` | vault-v2 (its own key) | [BTj81isM…](https://testnet.nearblocks.io/txns/BTj81isMydszazDVzqm2ArXV4MSxXP4TrwjC9npwFnAv) | code hash `FUWd4f…uzAnq` |
| 10:43:30 | Delete the vault's only key | vault-v2 (that key) | [HMQc4jRJ…](https://testnet.nearblocks.io/txns/HMQc4jRJbpMg1ijZV6hHwvTzZJhuC2naFzsQe4Wdonp4) | no keys left |
| 10:53:43 | Create keeper-v2, 0.1 NEAR, with only the rescue key | soham-lifeline.testnet | [9JvxpgPX…](https://testnet.nearblocks.io/txns/9JvxpgPX1mJiMbSHJa1RrrKzETSjEpxQ6fLwP3ymshXE) | ok |
| 10:53:53 | Register the vault with test USDC (`storage_deposit`), and mint 10 test USDC to the user | soham-lifeline.testnet | [7i2T2mBK…](https://testnet.nearblocks.io/txns/7i2T2mBK3HMdXqvspALag1xeAo7Y2EdCzGEReBWXSp5v) | ok |
| 10:54:04 | `set_policy`, with the 0.05 NEAR registration | soham-lifeline.testnet | [EZzjS9yM…](https://testnet.nearblocks.io/txns/EZzjS9yMais6VXxmT5THZcezkfQsVSEAQRJCiEXoUgBR) | `policy_set` event, keeper `keeper-v2.soham-lifeline.testnet` |
| 10:54:14 | Deposit 10 test USDC (`ft_transfer_call`) | soham-lifeline.testnet | [83WvLzq6…](https://testnet.nearblocks.io/txns/83WvLzq6RvdtHC9qh28v2uLNvdATVdcoA45n8wjHQb47) | `deposit` event, 10000000 |
| 10:54:41 | Top up keeper-v2's gas, 0.15 NEAR | soham-lifeline.testnet | [72XMZ1P9…](https://testnet.nearblocks.io/txns/72XMZ1P911ATpfzhKs6GegHNnTJFZSQSqyqGTBgKrbFg) | ok |
| 10:54:47 | **The rescue**: 2 test USDC | keeper-v2 (its rescue-only key) | [843r27sp…](https://testnet.nearblocks.io/txns/843r27spfDANk54gHEA9qcQsNKK6C6AqgAtgTo4kM9gF) | **returned `true`** in 4.35 s |

## The rescue

`rescue` was called the way the latency benchmark called it for the v1 testnet vault's rescues ([scripts/src/latency.ts](../../scripts/src/latency.ts)): a quote shaped and signed like 1Click's, by the team's testnet stand-in key, then the keeper package's own `rescue` call, signed with the keeper's key. Inside one transaction the vault checked the signature and every field of the quote, its policy limits and the reserve, paid the fresh deposit address's USDC storage, sent it 2 test USDC and recorded the rescue:

- `rescue` event: user `soham-lifeline.testnet`, amount 2000000, recipient `0x1111111111111111111111111111111111111111`, quote id `v2-alpha-1795863285008`, deposit address `50f37bfa739e4ffeb5bbcf8a38d89ab25b4aa4afbdcd3330a5222b50f08e9ef8`.
- `ft_transfer` of 2000000 from the vault to that deposit address, memo `Lifeline rescue v2-alpha-1795863285008`.
- The vault's answer: `true`. `get_rescue_count(soham-lifeline.testnet)` is 1.

The first try never reached the chain: keeper-v2 held 0.1 NEAR and the rescue's prepaid gas reserves about 0.101 NEAR up front, so the node turned it away ("Not enough balance"). After the 0.15 NEAR top-up, the second try, with a fresh quote and deposit address, is the one above. The mainnet keeper's first rescue ran into the same limit.

## What this does and doesn't show

- **Testnet, test USDC.** The token is `usdc.lifeline-team.testnet`, the mock token from the vault's tests, whose `mint` is open to anyone. Nothing here has any value.
- **A team key in place of 1Click.** 1Click has no testnet, so this vault, like the v1 testnet vault, trusts the team's stand-in quote key. Locking the account fixes which key it trusts for good, but the quote itself was signed by the team, not by 1Click.
- **A placeholder payout address.** The policy's Hyperliquid address is `0x1111…1111`, as in alice's testnet policy, and the deposit address is random. No solver picks the money up, so nothing reaches Hyperliquid. The money path to Hyperliquid is shown on mainnet ([research/mainnet/RESCUE.md](../mainnet/RESCUE.md)) and on Hyperliquid testnet through Tidepool ([research/tidepool/RESULTS.md](../tidepool/RESULTS.md)).
- **No price drop.** The rescue was sent on purpose to show the keyless vault paying one. The keeper's watch loop didn't decide it.
- **Locked testnet NEAR.** Neither account can ever be deleted, so their NEAR stays where it is: about 2.65 NEAR in the vault (2.42 of it paying for 241,558 bytes of storage) and about 0.25 NEAR in keeper-v2, which only its rescue key can spend, as gas.

## Rerun the checks

```sh
pnpm v2-alpha check     # read-only: code hash, config, policy, reserve, rescues, and both accounts' keys
```

The verify page checks the same things from your browser: https://lifeline.prashantthakur.dev/verify, under "A keyless vault, on NEAR testnet". The other steps (`keeper`, `fund`, `policy`, `deposit`, `rescue`) are the transactions above. They need the keys in `~/.near-credentials/testnet` and `TESTNET_QUOTE_SIGNER_KEY` in `.env`, and `keeper` refuses to run again once its key file exists.
