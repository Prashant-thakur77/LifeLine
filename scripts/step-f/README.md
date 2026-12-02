# Step F: the v3 vault on NEAR mainnet, keyless

Prepared, not run. `pnpm step-f` is a dry run: it reads mainnet, checks every input and prints what each transaction costs. `pnpm step-f --send` is refused in code. Soham approves step F after reading the dry run's results, and the lock comes off in its own reviewed PR.

Step F puts `contracts/vault-intents` on mainnet as `vault-v3.lifeline-hq.near`, holding reserves inside `intents.near`, poked by anyone through OutLayer, paying rescues with a plain `mt_transfer` into a 1Click INTENTS deposit address. That payout path is already proven on mainnet ([research/mainnet/SETTLEMENT.md](../../research/mainnet/SETTLEMENT.md)). Testnet ran the same vault and program keyless (`lifeline-v3d.testnet`, [research/v3/RESULTS.md](../../research/v3/RESULTS.md)). `vault.lifeline-hq.near` and `keeper.lifeline-hq.near` are not touched.

## What gets deployed

| | |
| --- | --- |
| Account | `vault-v3.lifeline-hq.near`, a new sub-account of the team account |
| Code | `cargo near build reproducible-wasm` of a commit on GitHub's `main`, after the v3 PRs merge. Its NEP-330 metadata names that commit and the pinned image, so SourceScan can rebuild it |
| `new` arguments | [init-args.json](init-args.json), which the vault's own unit test (`step_f_mainnet_init_args_are_accepted`) runs through `new` and `scripts/test/step-f.test.ts` holds equal to what the script sends |
| Verifier | `intents.near`, code hash `BtA1BEFNS619KkvXFsgcpQ21Tb5yMm32aaUkn7xNothk`, the code testnet's copy runs |
| Assets | native USDC (`nep141:17208628…133a1`, the USD asset), then `nep141:wrap.near` |
| Quote signer | 1Click's real key, `ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc`. No stand-in key exists on mainnet: `secrets_ref` is null, so the program runs in mainnet mode and asks 1Click for live quotes |
| OutLayer | `outlayer.near`, results only from `worker.outlayer.near`; limits 2 billion instructions, 128 MB, 30 s; a poke attaches at least 0.05 NEAR, the floor the vault's setup check now holds every v3 vault to (OutLayer's own estimate for a run is 0.0245) |
| Program | SHA-256 `f29f9c8a…6cb`, 569,773 bytes, the reproducible build testnet's v3d runs. Mirrors: `https://lifeline-hq.near.fastfs.io/outlayer.near/<sha>.wasm` (uploaded in F3), then testnet's served copy. The worker refuses bytes that don't match the hash |

FastFS serves mainnet files at `https://{signer}.fastfs.io/{receiver}/{path}`, and its certificate covers one name under `.near.fastfs.io`: `lifeline-hq.near.fastfs.io` works over https and `vault-v3.lifeline-hq.near.fastfs.io` fails TLS (checked 3 December 2026). So the team account uploads the program, not the vault.

## The steps

Each step is one transaction and is checked before the next starts. Nothing after F7 can change the vault's code or settings.

| Step | Signer | What | Check before going on |
| --- | --- | --- | --- |
| F1 | `lifeline-hq.near` | `CreateAccount`, `Transfer` of the funding, `AddKey` (one full-access key, made for this and saved under `~/.near-credentials/mainnet`) | the account exists with that balance and one key |
| F2 | `lifeline-hq.near` | `storage_deposit` for the vault on USDC and on `wrap.near`, `registration_only`, 0.00125 NEAR each | `storage_balance_of` is set on both |
| F3 | `lifeline-hq.near` | the FastFS upload: `__fastdata_fastfs` on `outlayer.near`, a call that fails on purpose while FastFS reads its arguments | the mainnet URL serves 569,773 bytes with SHA-256 `f29f9c8a…`. If it isn't served within 30 minutes, stop: a vault's program is fixed at `new` |
| F4 | the vault | `DeployContract` of the reproducible wasm, then `new(init-args.json)`, 100 Tgas | code hash equals the build's |
| F5 | read only | code hash, `get_config`, `get_program`, `contract_source_metadata` | each equals the plan; `build_info` names the commit on GitHub |
| F6 | none | SourceScan verification: NearBlocks' Verify and Publish, which posts the account to `api-v2.sourcescan.dev`; SourceScan rebuilds the commit and records the match | `v2-verifier.sourcescan.near`'s `get_contract` has the deployed code hash |
| F7 | the vault | `DeleteKey` of its only key | `view_access_key_list` is empty |

After F7 a user can set a policy, deposit and be rescued, and anyone can poke. That first mainnet rescue is not part of step F.

## What it costs

From the dry run on 2 December 2026, about 21:00 UTC (gas price 1e8 yoctoNEAR, gas held at the 1e9 purchase floor while a transaction runs, storage 1 NEAR per 100 kB, an account creation charge of 0.007 NEAR, the vault planned at v3d's 347,864 bytes; `--wasm` re-plans with the real build):

| Step | Signer | Deposits and charges (NEAR) | Gas, at most (Tgas) | Spent, at most (NEAR) | Held while it runs (NEAR) | USDC |
| --- | --- | --- | --- | --- | --- | --- |
| F1 create and fund | `lifeline-hq.near` | 3.689268 | 8.350 | 3.690103 | 3.697618 | 0 |
| F2 USDC registration | `lifeline-hq.near` | 0.001250 | 11.200 | 0.002371 | 0.012451 | 0 |
| F2 wNEAR registration | `lifeline-hq.near` | 0.001250 | 11.200 | 0.002371 | 0.012451 | 0 |
| F3 FastFS upload | `lifeline-hq.near` | 0 | 29.646 | 0.002965 | 0.029646 | 0 |
| F4 deploy and `new` | the vault | 0 | 126.402 | 0.012641 | 0.126402 | 0 |
| F5 read back | - | 0 | 0 | 0 | 0 | 0 |
| F6 SourceScan | - | 0 | 0 | 0 | 0 | 0 |
| F7 delete the key | the vault | 0 | 0.406 | 0.000041 | 0.000407 | 0 |

- `lifeline-hq.near` needs **3.726309 NEAR**: 3.697808 spent (the vault's funding, the 0.007 creation charge, two registrations, the upload), up to 0.026682 held while one of its transactions runs, and 0.001820 for its own storage. It holds 0.035770, so it is **3.690539 NEAR short**.
- The vault's funding is 3.682268 NEAR: storage for 182 + 347,864 + 2,500 bytes (3.505460), its own F4 and F7 holds, and 0.05 to spare. F4 and F7 spend about 0.0127 of it. The rest stays in the keyless vault, where it can only pay for storage.
- **USDC: none.** No step moves USDC.
- "Spent, at most" counts each call's whole prepaid gas at the gas price, so the real spend is lower. "Held" is prepaid gas bought at the protocol's purchase floor (`min_gas_purchase_price`, ten times the gas price today); what isn't burnt is refunded.

## Before --send

1. The v3 PRs merged, and a reproducible build of the merged commit: `cd contracts/vault-intents && cargo near build reproducible-wasm`, then `pnpm step-f --wasm target/near/lifeline_vault_intents.wasm` to re-plan with its real size and see its code hash.
2. `lifeline-hq.near` funded with the shortfall the dry run prints, and its key available where the script will look for it.
3. Soham reads the dry run's output and approves. The `--send` lock comes off in its own PR, which adds the signing steps with tests and gets an independent review.

## What step F trusts

- OutLayer's operator. On 29 November 2026 `outlayer.near` and `worker.outlayer.near` still shared one full-access key, which could post any output as a worker's (docs/v2-design.md §1.4, R1). The vault bounds what any answer can do: it pays only what a quote signed by 1Click's key allows, to the user's own Hyperliquid address, within the user's caps.
- 1Click's quote key, and its settlement of INTENTS deposits, proven once with 3 USDC from a plain account. That payment sent no memo; the vault's `mt_transfer` carries `"Lifeline rescue <quote_id>"`, which wasn't tried on mainnet.
- OutLayer's price. A poke must attach at least 0.05 NEAR (raised from testnet's 0.03, approved by Soham on 2 December 2026); the vault keeps 0.003 for its records and forwards the rest, 0.047, to OutLayer, whose estimate for a run is 0.0245 today: about 1.9 times headroom. A poker can always attach more, up to 4 times the minimum, and what a run doesn't use is refunded. The minimum is fixed once the vault is keyless, so if OutLayer's price ever rose past what 4 times the minimum forwards, pokes would stop for good; users could still withdraw.
- FastFS or testnet FastFS staying up to serve the program. If both mirrors go away, pokes stop and the vault can't be changed; users can still withdraw.
