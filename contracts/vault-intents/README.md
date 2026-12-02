# Lifeline vault v3: reserves in NEAR Intents

The design is [docs/v3-intents.md](../../docs/v3-intents.md). This vault keeps every rule of [contracts/vault](../vault/README.md) (v1 and v2-beta), and holds the reserves inside the NEAR Intents verifier (`intents.near` on mainnet) as NEP-245 balances, paying rescues there.

| Method | Who | What it does |
| --- | --- | --- |
| `new(intents, assets, quote_signer, setup)` | the vault account, once | The verifier, the reserve assets (`nep141:<account>`, the first is the USD asset the caps are in), 1Click's key, and optionally the pinned OutLayer program |
| `set_policy(policy)` | the user | v2-beta's policy plus `rescue_assets`: which assets a rescue may spend, in order |
| `mt_on_transfer` (via the verifier's `mt_transfer_call`) | the verifier only | Credits the sender's reserve with listed assets; hands back anything else |
| `ft_on_transfer` (via a token's `ft_transfer_call`) | any user | Forwards the tokens into the vault's intents balance and credits what the verifier accepted |
| `withdraw(asset, amount, to_near)` | the user | Back to the user's intents account, or with `to_near` to their NEAR account; credited back if it doesn't arrive |
| `rescue(user, asset, amount, deposit_address, recipient, quote_id, quote, signature)` | the user's keeper | Every v1 rule, an INTENTS quote (refunds to the user's intents account), caps counted in dollars at 1Click's signed price, then `mt_transfer` to the deposit address inside the verifier |
| `poke(user, mirror)` | anyone | v2-beta's poke; the answer must also cover the target health (`UNDERSIZED` otherwise) |
| `pause`, `unpause` | the user | As v1 |
| `get_policy`, `get_reserve`, `get_totals`, `get_rescues`, `get_rescue_count`, `get_users`, `get_assets`, `get_program`, `get_pending_poke`, `get_config` | anyone | Views. `get_totals` is what the vault's balance on the verifier must hold at least |

```sh
cargo test --manifest-path contracts/vault-intents/Cargo.toml   # unit tests, then the sandbox tests
cd contracts/vault-intents && cargo near build non-reproducible-wasm
```

The sandbox tests run against the verifier's own compiled contract, which `scripts/intents-wasm.mjs` reads from mainnet `intents.near` and doesn't commit. It is MIT-licensed by NEAR Foundation; its notice is in [THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES).
