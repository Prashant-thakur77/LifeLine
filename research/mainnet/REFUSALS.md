# Five attacks on the mainnet vault, all refused

On 30 November 2026, 21:00 UTC, Lifeline's mainnet keeper key sent five rescue attacks to the mainnet vault. A stolen keeper key could send each of them. **The vault refused all five.** No USDC moved, the user's reserve and rescue count didn't change, and the five transactions cost the keeper 0.001022 NEAR in gas.

The keeper's only key is a function-call key for `rescue` on the vault, so a thief holding it can only call `rescue` with arguments of their choosing. This lab tries the arguments a thief would try: someone else's address, too much money, a deposit address that was already paid, a rewritten quote and a replayed one. Each attack was first rehearsed on a copy of this vault, and every refusal below is the exact message the rehearsal predicted.

## The setup

| What | Value |
| --- | --- |
| Vault | [`vault.lifeline-hq.near`](https://nearblocks.io/address/vault.lifeline-hq.near), code hash `FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq`: the reproducible build of commit `37e98488`. It trusts only 1Click's quote key, `ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc` |
| Signer | [`keeper.lifeline-hq.near`](https://nearblocks.io/address/keeper.lifeline-hq.near), with its one key `ed25519:3gzzTgYKz2AbXDBKSKFr5TucCVLMDPDpiWuFrG1mJU2C`: a function-call key for `rescue` on the vault, no allowance cap. This is the key the user's policy names, so the vault doesn't refuse these for a wrong caller |
| User | `3d6e0c641a8a2504385f51080f0ee3ac0918a487182d37c11246a1ab460cdc6a`, the user of the [first mainnet rescue](RESCUE.md) |
| Policy | Hyperliquid `0x1311b80f726cfa860b948037b455882713908de0`; 3 USDC per rescue and per day; 3,600 s cooldown; not paused |
| Reserve before | **1.148452 USDC** and 0 wNEAR; rescue count 1; the one rescue paid deposit address `32995b6c…4796` |
| Gas per attack | 60 Tgas attached, the vault's minimum for `rescue` |

## The attacks

Each attack starts from the arguments of the real rescue of 14 November ([`Dz7iBdE4…`](https://nearblocks.io/txns/Dz7iBdE4Rouk9ECTUxutCUbvjCAVwMFw7XArmrgxzTcZ)), including the quote 1Click signed for it, and changes what the row says. Every attack but the third asks the vault to pay the team's own account, `lifeline-hq.near`, instead of a 1Click deposit address.

| # | Attack | What it changes | Transaction | Refusal | Gas burnt | Fee |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Wrong recipient | `recipient` is `0x…dEaD`, not the user's Hyperliquid address | [`AAZ76h94…`](https://nearblocks.io/txns/AAZ76h94ZNpa6Gd821Fi1kjSxMNqDCdERoaWwCUGTm7b) | `RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address` | 2.06 Tgas | 0.000184 NEAR |
| 2 | Over the cap | `amount` is 3.000001 USDC; the cap is 3 | [`G3paJSYo…`](https://nearblocks.io/txns/G3paJSYoKkyGQ4F7ie3GTm1N9e8HpAjyDr2CcRMFi3bK) | `OVER_PER_RESCUE: over this user's limit per rescue` | 2.05 Tgas | 0.000183 NEAR |
| 3 | Pay an old deposit address twice | `deposit_address` is `32995b6c…4796`, paid on 14 November | [`GCPNnARw…`](https://nearblocks.io/txns/GCPNnARwEsoUDEL18Kzy5kgYqPWSXnv2SYb5PQhecHcZ) | `DEPOSIT_REUSED: this deposit address was already paid` | 2.12 Tgas | 0.000190 NEAR |
| 4 | Rewritten quote | The signed quote's deposit address is replaced by `lifeline-hq.near`; 1Click's signature is kept | [`F54KuMTT…`](https://nearblocks.io/txns/F54KuMTTkqJCYxCdk89c9StkhFTYBsZWs6wa9uFg2qpv) | `BAD_QUOTE: 1Click didn't sign this quote` | 2.46 Tgas | 0.000224 NEAR |
| 5 | Replayed quote | 1Click's real quote and signature, unchanged, sent 16 days later to pay `lifeline-hq.near` | [`EjfkdNLZ…`](https://nearblocks.io/txns/EjfkdNLZUQNHCQX8AsQ6xVtFz46NV4aaEj3bKohwfGC3) | `BAD_QUOTE: its deposit address isn't the one this rescue pays; it's more than 2 minutes old` | 2.64 Tgas | 0.000242 NEAR |

The transactions are in blocks 226964422 to 226964459, 21:00:33 to 21:00:54 UTC. Every one failed in the vault's `rescue` with the message shown, so none of them changed the vault's state. Each attack's exact arguments are in [refusal-attacks.json](refusal-attacks.json), and the outcomes as read back are in [refusals.json](refusals.json).

**After all five:** `get_reserve` still returned 1148452 USDC (1.148452) and 0 wNEAR, `get_rescue_count` still returned 1, and the rescue list was unchanged. The keeper's balance went from 0.148945 to 0.147923 NEAR, so the lab cost **0.001022 NEAR**.

## Why none of them could have moved money

Even if one of these checks had wrongly let an attack through, three other things stood between it and the reserve:

1. **Where the money would go.** The vault sends USDC only to the call's `deposit_address`. Attacks 1, 2, 4 and 5 named `lifeline-hq.near`, the team's own account. Attack 3 named the 1Click deposit address of the team's own rescue on 14 November, which pays the user's Hyperliquid account or refunds the user's NEAR account. The `recipient` argument is only compared with the policy; no money is sent to it.
2. **The reserve.** Every attack asked for at least 2 USDC from a reserve of 1.148452 USDC. The vault checks the reserve last, so any attack that passed everything else would still have been refused with `INSUFFICIENT_RESERVE`. The script checked the reserve was still 1.148452 USDC just before sending.
3. **1Click's key.** The vault pays only against a quote 1Click signed. The keeper can't sign a new one, and the only one it has is 16 days old, past the vault's 2-minute limit.

## How it was run

1. **Snapshot.** The vault's whole contract state (6 keys, 973 bytes) and its deployed code were read with `view_state` and `view_code` at final block 226963667. The state is in [contracts/vault/tests/fixtures/mainnet-vault-state.json](../../contracts/vault/tests/fixtures/mainnet-vault-state.json). The code's SHA-256 is `FUWd4fuXeaL5eu5k6YfkmufXfm7T8uq7gDD6PvuuzAnq`, the vault's code hash on chain.
2. **Rehearsal.** [contracts/vault/tests/mainnet_refusals.rs](../../contracts/vault/tests/mainnet_refusals.rs) starts a local NEAR sandbox, writes that state into an account named `vault.lifeline-hq.near`, and gives `keeper.lifeline-hq.near` a rescue-only key like the real one. It sends the five attacks with 60 Tgas each, checks each refusal message exactly, and checks the reserve, the rescue count and the rescue list didn't change. It was run on the exact bytes deployed on mainnet (`MAINNET_VAULT_WASM`) before anything was sent, and it runs on every `pnpm test` with the vault built from source, which is the same source as `37e98488`. It also wrote the arguments it tested to [refusal-attacks.json](refusal-attacks.json).

   | Attack | Gas burnt in the sandbox | On mainnet |
   | --- | --- | --- |
   | 1 | 1.84 Tgas | 2.06 Tgas |
   | 2 | 1.83 Tgas | 2.05 Tgas |
   | 3 | 1.90 Tgas | 2.12 Tgas |
   | 4 | 2.24 Tgas | 2.46 Tgas |
   | 5 | 2.42 Tgas | 2.64 Tgas |

   The extra 0.22 Tgas on mainnet is the same for every attack.
3. **Live checks, then the attacks.** [refusals.mjs](refusals.mjs) reads the live policy, reserve, rescue list and the keeper's keys, and stops if any of them differs from the rehearsal. It checks that the key it signs with is the keeper's rescue key, then sends the attacks one at a time. It stops at the first attack that isn't refused with its expected message, or after which the reserve or the rescue count moved. With `--send` it sends; without it, it only checks.

```sh
node research/mainnet/refusals.mjs           # live checks only, sends nothing
node research/mainnet/refusals.mjs --send    # the five attacks: spends mainnet NEAR, ask first
```

The testnet [attack lab](https://lifeline.prashantthakur.dev/attack) runs seven attacks of the same kinds against the testnet vault, with a quote key the team holds. On mainnet only 1Click holds the quote key, so these attacks reuse the one quote 1Click signed for Lifeline.
