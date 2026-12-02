# v2-beta status and handover

Written 1 December 2026 for Prashant, who now owns every remaining step: running the program on OutLayer (B), the vault (C), the TypeScript (D) and the verify page. Soham reviews and approves at the gates. The design is [docs/v2-design.md](v2-design.md); the step names (A1, C3, …) are from its §6. Everything is testnet; **nothing in v2-beta touches mainnet.**

## Working agreement for v2-beta

Agreed by Soham and Prashant on 1 December 2026. It applies to every v2-beta step, whoever does it (CLAUDE.md, "How to work", points here).

1. **One step per session** (C1, then C2, …), each on its own branch and pull request. Never start the next step unasked.
2. **End every step with a report:** what changed (the files); the check's real output (test counts, sandbox output); the PR link and its CI status; anything uncertain or different from [docs/v2-design.md](v2-design.md); and the next step proposed.
3. **Soham approves at five gates: B2 (the stand-in key secret's accessor and condition), C4 (`on_health_result`), C5 (the sandbox poke to rescue), C6 (forged answers) and E2 (deleting the vault's key, which can't be undone).** Open the PR and report, but **do not merge or act until Soham replies "approved"**.
4. **Testnet only.** Never send a transaction to mainnet, and never touch `vault.lifeline-hq.near` or `keeper.lifeline-hq.near`.
5. **The answer JSON is the only interface between `programs/` and `contracts/vault`:** §3.5 of the design and [the contract below](#the-contract-between-the-vault-and-the-program). Change it only through a docs PR both approve.
6. **Honest claims.** Say it the way it is: "anyone can start a rescue; a pinned program in a TEE via OutLayer decides; OutLayer's operator keys are still a trust point."

## What's done

### The OutLayer program (`programs/health-check`): A1–A7

| Step | What | State |
| --- | --- | --- |
| A1 | Crate skeleton: JSON on stdin, one JSON answer on stdout | merged, #60 |
| A2 | `health()` from `clearinghouseState`, held to `packages/hyperliquid`'s recorded fixtures | merged, #60 |
| A3 | `size()`, held to every case of `sizing.test.ts` | merged, #60 |
| A4 | Hyperliquid reads over `wasi:http` (requests 1–3). The health matched `pnpm --filter hyperliquid live` to the last digit on 4 live accounts | merged, #60 |
| A5 | 1Click quote request and checks, and the testnet stand-in signer (a port of `signTestnetQuote`, held to the TypeScript's exact bytes and signatures). One live dry quote matched `pnpm --filter intents live-quote` | merged, #62 |
| A6 | The full answer (§3.5 and below). The text 1Click signs, ported, gives exactly the text the vault's fixture holds; 1Click's signature is checked inside the program; answers stay under 2048 bytes | merged, #63 |
| A7 | Reproducible build: `programs/health-check/build-reproducible.sh`. Three clean builds gave the same 564,132 bytes, SHA-256 `c53420f90fa6ac055c8e5d360c9291d783812ab1b9c956fc4f7f4806e58759bc` | merged, #63 |
| B0 | The two fixes before any testnet run: the fee's dry quote prices mainnet USDC (refunding `wrap.near` in testnet mode), and the Hyperliquid API comes from the input (`hl_api`). New build: 564,970 bytes, SHA-256 `86401636d24561ea7707a3fb6bfd3e8af510fc2b40d828ef3e9a9e2d7b9eb50a`, the same on two clean builds | merged, #66 |

### On OutLayer testnet: B1–B6

| Step | What | State |
| --- | --- | --- |
| B1 | The B0 build (Rust 1.100) went up first, on 1 December 2026: `86401636…b50a`, transaction [`Hp9FJ4NQ…`](https://testnet.nearblocks.io/txns/Hp9FJ4NQEBUgDYNe1yQGURbt1D1PfRYck4BpGRdM6zKJ). B3 showed OutLayer can't start it (below), so the build that counts is the Rust 1.96 one from `289c460`: 559,967 bytes, SHA-256 **`4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b`**, the same on two clean builds, sent from `lifeline-team.testnet` in [`6p3TVeJQ…`](https://testnet.nearblocks.io/txns/6p3TVeJQJBf8rWEFAki1P47nw4WKzgGK3Yjncg3sEhUz) and fetched back byte for byte from **https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b.wasm**. Each upload is the transaction `outlayer upload` sends (`__fastdata_fastfs` on `outlayer.testnet`, the file in its Borsh arguments, 1 Ggas so it fails on purpose; FastFS indexes the arguments), sent with the NEAR CLI so the key never left its keychain; about 0.003 testnet NEAR each | done |
| B2 | The testnet stand-in key (public key `ed25519:82Dd…ej8U`, the testnet vault's `quote_signer`) stored as an OutLayer secret on 1 December 2026, before Soham's approval, and approved by him afterwards, on 2 December 2026: owner `lifeline-team.testnet`, profile `stand-in`, value `{"STAND_IN_QUOTE_KEY": …}`, accessor `{"WasmHash": {"hash": "4a4299fb…209b"}}`, condition `{"Predecessor": {"condition": {"Whitelist": {"accounts": ["lifeline-v2beta.testnet"]}}}}`. Encrypted on this machine to the keystore's key from `testnet-api.outlayer.ai/secrets/pubkey` (X25519, HKDF-SHA256 `outlayer-keystore-v1`, ChaCha20-Poly1305, as the CLI does) and never printed; [`3KnfziQD…`](https://testnet.nearblocks.io/txns/3KnfziQD4KWwGxvFeqfpFjHahnD7nM2y2Jy9UnxsSwGF), 0.00584 NEAR of storage. The first row, for the B0 hash ([`5oGuTNo5…`](https://testnet.nearblocks.io/txns/5oGuTNo5Ug27eFgnFgaU3tBe5F5nznwqw1M4Ev94nmnH)), was deleted ([`7mjqmwRp…`](https://testnet.nearblocks.io/txns/7mjqmwRp3DZ3JZ4phcLEMRdePCGYdRo8eqGrPThajUmA)), so `list_user_secrets` shows one row. **The vault account's name is now fixed: `lifeline-v2beta.testnet` (E1).** Its `poke` must pass `secrets_ref: {"account_id": "lifeline-team.testnet", "profile": "stand-in"}` | done |
| B3 | `request_execution` from `lifeline-runner.testnet` (a faucet account for the B runs), mainnet mode, a healthy mainnet account, so no quote at all. **The B0 build didn't start:** "Failed to instantiate component" ([`Ho21hXph…`](https://testnet.nearblocks.io/txns/Ho21hXph1qzcDpsfwyXjjgCXgsGF6khBvH7HNeZiXvx2), 0.001256 NEAR charged). OutLayer's workers run Wasmtime 36, which provides WASI 0.2.6, and Rust 1.100's std imports WASI 0.2.12. Rebuilt with Rust 1.96 (`check-imports.py`, now in CI), it ran: [`3dwZMeN7…`](https://testnet.nearblocks.io/txns/3dwZMeN7gFNrWPWAbNF9TxpNVhEAwvBjgYm4xwQH4sKs), `success: true`, 288,230 instructions, 1,258 ms, 964 ms to compile, charged 0.0012222 NEAR, the rest refunded. It returned `{"decision":"none","health":"Infinity",…,"reason":"at or above the trigger"}` | done |
| B4 | That run's TEE attestation, checked with `outlayer-verify` (built from `out-layer/outlayer-verify` at `90c27d9`, `--api https://testnet-api.outlayer.ai`; its default host answered HTTP 525). **Every layer PASS:** Intel signature chain valid, TCB `UpToDate`; the worker's measurements approved on `worker.outlayer.testnet`; `report_data` commits to exactly this task; input and output equal the transaction's. `wasm_hash` and `executed_wasm_sha256` are ours, `4a4299fb…209b`. The evidence is in [research/v2/b4-attestation-bundle.json](../research/v2/b4-attestation-bundle.json): `outlayer-verify bundle research/v2/b4-attestation-bundle.json --offline` gives `PROVEN task 420014` | done |
| B5 | Limits. A run with a 1 s time limit still succeeded in 1,789 ms ([`CDe5zUnN…`](https://testnet.nearblocks.io/txns/CDe5zUnNSAJfx65jvxrw2Qb4QwWie9r9ZqJfL5AzBi7R)): time spent waiting on HTTP doesn't seem to count, so the vault can't rely on the time limit to cut a slow run short. A run capped at 100,000 instructions failed ([`FmB2HSNi…`](https://testnet.nearblocks.io/txns/FmB2HSNijEMDMu9rDazmzH87kEZEP4iSx8N5iH3fBC9)): the result was `null`, which a callback sees as `Ok(None)`, and it was charged only what it used, 0.0011493 NEAR, the rest refunded. So a failed run isn't charged the whole deposit, which settles §1.5's two readings of the docs. An unreachable host can't be tried: the program accepts only the two Hyperliquid APIs, and the vault sets `hl_api` | done |

| B6 | Ten measured runs from `lifeline-runner.testnet`, 2 December 2026, mainnet mode, `max_amount` 0 so none could ever ask 1Click for a live quote, across three mainnet accounts and triggers 1.2 and 2.5. **10 of 10 succeeded**, every one `none` (the accounts were healthy or flat). OutLayer charged 0.0011363 to 0.0011944 NEAR (median 0.0011766); each cost the caller 0.0019886 to 0.0020712 NEAR with gas; gas burnt 8.68 to 9.61 Tgas; run time 1,363 to 1,944 ms (median 1,766), 285,439 to 347,626 instructions; answers 247 to 273 bytes; 11 to 88 s from send to final. The first, [`8zX9W5yf…`](https://testnet.nearblocks.io/txns/8zX9W5yfHQJYmbbq1yeBQ5nHgSpAoPabk5hAk5p4wHDQ); all ten are in the PR. A `rescue` answer can't come from a plain account (only runs the vault requests read the stand-in key), so its size stays the measured 1,390 to 1,694 bytes (A6) | done |

**What B6 sets for C3 to C5:**

- `POKE_MIN_DEPOSIT` = **0.03 NEAR**: OutLayer's deposit for these limits with `output_len` 2048 (0.0244802 NEAR, all but about 0.0012 refunded), plus 0.00125 NEAR for the deposit address's USDC storage, plus the pending poke's storage, with headroom. A run costs a poker about 0.002 NEAR in the end.
- The callback's gas stays **80 Tgas**, the design's figure: OutLayer's own settlement used under 10 Tgas in every run, and the v1 rescue needs at least 60 Tgas. C5 measures the callback in the sandbox.
- The vault can't use the time limit to cut a slow run short (B5): waiting on HTTP doesn't count against it. A run that fails is charged only what it used.

The crate has 74 tests. CI runs them in its own `health-check` job (`cargo test --offline`, clippy on native and `wasm32-wasip2`), approved by you and added in #60.

### Pull requests since the design

| PR | What | State |
| --- | --- | --- |
| #57 | v2-beta design (docs/v2-design.md) | merged 28 Nov |
| #58 | OutLayer's answers: R1 open as an accountable trust point, R4 resolved (TLS ends inside the CVM) | merged 30 Nov |
| #59 | Mainnet refusal lab: five attacks with the v1 keeper's key, all refused, no funds moved ([research/mainnet/REFUSALS.md](../research/mainnet/REFUSALS.md)). Also the changelog parser's CRLF fix | merged 30 Nov |
| #60 | `programs/health-check` A1–A4, and its CI job | merged 30 Nov |
| #61 | `Policy.allowPoke` in `packages/shared` (your Q1 approval) | merged 30 Nov |
| #62 | A5 | merged 30 Nov |
| #63 | A6 and A7 | merged 30 Nov |
| #64 | This handover | merged 30 Nov |

### The vault and the TypeScript: C1–C7, D1–D2

| Step | What | State |
| --- | --- | --- |
| C1 | `rescue` split into `check_rescue` (returns the refusal, never panics) and `send_rescue`; every existing test passed unedited | merged, #69 |
| C2 | `new_with_program(tokens, quote_signer, setup)` and `get_program`: OutLayer account, the program pin (hash, target, 1 to 3 mirrors), limits, `hl_api`, testnet `secrets_ref`, `poke_min_deposit`, all checked at init and stored under their own key, so the v1 state layout is unchanged | merged, #70 |
| C7 | `allow_poke` in `PolicyInput`, optional and off unless asked for, stored per user under its own key | merged, #72 |
| C3 | `poke(user, mirror)`: every pre-check a refusal code; the input built from chain state only; `request_execution` with all the unreserved gas and the poker as payer. An independent review found four problems, all fixed before merging: the deposit is capped at 4× the minimum, the callback no longer takes half the spare gas, a stale poke's late callback still settles it, and a refusal at OutLayer's door frees the user's 30 s | merged, #73 |
| C4 | `on_health_result`: never panics after clearing the pending poke; checks the answer's user, address and freshness, recomputes health itself, then runs `check_rescue`; `rescue` gains `via: "poke"`. Before merging, at Soham's request, it checks `allow_poke` again just before `check_rescue` (the user may switch pokes off while one is in flight), with a unit test that fails without it | approved by Soham on 2 December 2026, merged, #75 |
| C5 | A mock OutLayer and sandbox tests of a whole poke: USDC at the deposit address, the vault keeps none of the poker's NEAR, the callback burns about 4 Tgas of its 80 | approved 2 December 2026, merged, #76 |
| C6 | Sandbox: paying someone else, a redirected genuine quote, a quote from another key, an answer for another user and a reused deposit address, each refused with nothing moved | approved 2 December 2026, merged, #77 |
| D1 | `pnpm v2-beta check`, `init-args` and `poke` | merged, #78 |
| D2 | /verify: the program's bytes hashed in the browser (proven), the attested run (trusted, with the `outlayer-verify` command), OutLayer's keys live (R1), and the vault's pin once it's deployed | merged, #79, live |

### The keyless testnet deploy: E1–E5

Everything is in [research/v2/KEYLESS-POKE.md](../research/v2/KEYLESS-POKE.md), with every transaction.

| Step | What | State |
| --- | --- | --- |
| E1 | `lifeline-v2beta.testnet` created through the faucet ([`Ch1JUp8j…`](https://testnet.nearblocks.io/txns/Ch1JUp8jniLyHoVoGQbwsutqvsiBtZRhCT72mRqPNqLJ)), then the reproducible build of `468a6b6` (code hash `7qWz9VGfT9NSgZPD5MT66phUTJog4u8d1V3TWoNCP3aE`) deployed with `new_with_program`, pinned to `4a4299fb…209b` ([`8T7HP9vy…`](https://testnet.nearblocks.io/txns/8T7HP9vywrBbVYpfYYqYtEKycPrVoSqttcosdCzmRWZc)) | done, 2 December 2026 |
| E3 | `alice.lifeline-team.testnet`: 10 test USDC reserve, `allow_poke: true`, trigger 2.5 set above her Hyperliquid testnet address's health (a public trader's, at about 1.9) on purpose (#81) | done |
| Rehearsal | One poke from `lifeline-runner.testnet` with the key still on: `rescue`, `via: "poke"`, 3 test USDC at the deposit address, poker refunded ([`8pXp6HiR…`](https://testnet.nearblocks.io/txns/8pXp6HiR6vcXT7Td3qLNWCXRvAFQJsLdsvFx5GCzpUhA)) | done |
| E2 | Code hash and `get_program` read back, then the vault's only key deleted ([`AeUWiZ3q…`](https://testnet.nearblocks.io/txns/AeUWiZ3qSds2M9uF2ph8mJYJ3BntLfiPiK6cnMBtLyqX)); `view_access_key_list` is `[]`. Approved by Soham on 2 December 2026 | done |
| E4 | The official poke, from `lifeline-e4-poker.testnet` on the keyless vault ([`F4UdQ8mo…`](https://testnet.nearblocks.io/txns/F4UdQ8mov38HrtMKj4ovRYD4arShhHSAkJPMw7Fx4uuk)): `rescue`, `via: "poke"`, 3 test USDC, poker refunded; `outlayer-verify` PROVEN, task 423685 ([bundle](../research/v2/e4-attestation-bundle.json)) | done |
| E5 | The write-up, a verify-page card for the keyless poke-rescue, changelog v1.15.0 | this PR |

## What's next for you

From [§6 of the design](v2-design.md#6-build-plan-in-micro-steps). B, C and D are Prashant's; Soham reviews every PR and approves the gates in the working agreement. Two constants in C come from B6.

**C. The vault (`contracts/vault`, a new version)**

1. **C1.** Split `rescue` into `check_rescue` (returns the refusal code, never panics) and `send_rescue`, with no behaviour change. Check: every existing unit and sandbox test passes unedited.
2. **C2.** The new init arguments and `get_program`. The program's hash is fixed at init and, once the key is deleted, for life: use the hash of the commit you deploy with (see Gotchas).
3. **C3.** `poke(user, mirror)` pre-checks, each refusal code with a unit test. `poke` builds the program's input (the next section) from chain state only.
4. **C4.** `on_health_result`, one unit test per branch: `Err`, `None`, a wrong user, a stale `observed_at_ms`, `none`, a refused rescue, a sent rescue. It recomputes health as `account_value / maintenance_margin` and refuses `"rescue"` with `NOT_BELOW_TRIGGER` unless that's strictly below the trigger. A lying answer (`decision: "rescue"`, `health: "1.1"`, numbers above the trigger) is refused and moves nothing.
5. **C5.** A mock OutLayer contract for the sandbox, the way `tests/mock-ft` stands in for USDC, that yields and resumes with a fixed answer. Check: `poke` to USDC at the deposit address, deposits refunded, and the callback fits 80 TGas (R8).
6. **C6.** Sandbox: a forged answer that pays someone else, or a reused deposit address, is refused by the v1 rules.
7. **C7.** `allow_poke` (optional, default `false`) in the vault's `PolicyInput` and `set_policy`. The `packages/shared` side is merged (#61): `Policy.allowPoke?`, `ALLOW_POKE_DEFAULT`, `allowsPoke()`. It's deliberately not in `POLICY_DEFAULTS`, which `sim.ts`, `attack.ts` and the keeper's tests spread into policies sent to today's vaults.

**Depends on B6:** `POKE_MIN_DEPOSIT` (C3) and the callback's gas (C4/C5) come from the measured charge and gas of 10 real OutLayer runs. Use the design's estimates (0.0245 NEAR plus storage; 80 TGas) as placeholders until then.

**D. TypeScript**

1. **D1.** `scripts/src/v2-beta.ts`: `check` and `poke` steps, on the same pattern as `v2-alpha.ts`, with tests.
2. **D2.** A verify-page card: the pinned program hash, OutLayer's operator and contract keys (R1, live), and the latest poke with its attestation link.

E (the keyless testnet deploy) comes after both of us are done.

## The contract between the vault and the program

### Input: what `poke` sends (`input_data`, §3.3)

```json
{"v":1,"user":"<NEAR account>","hl_address":"0x…","hl_api":"https://api.hyperliquid-testnet.xyz","trigger":"1.5","target":"2",
 "max_amount":"<min(max_per_rescue, left today, reserve), USDC base units>","min_amount":"2000000",
 "origin_asset":"nep141:<tokens[0]>","destination_asset":"1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054",
 "refund_to":"<the same NEAR account as user>"}
```

`hl_api` is a vault init argument (design §3.2), the same in every poke: `https://api.hyperliquid.xyz` on mainnet, `https://api.hyperliquid-testnet.xyz` on testnet. It must never come from the poker.

The program answers `unknown` (and calls nothing) unless all of these hold: `hl_api` is exactly one of those two values; in mainnet mode (no stand-in key) it is mainnet's; `hl_address` is `0x` plus 40 hex characters; `trigger` is a positive number (a JSON number or a numeric string); `target` is above the trigger; `max_amount` and `min_amount` are digit strings; `origin_asset` starts with `nep141:`; `destination_asset` is exactly Hyperliquid perps USDC; `refund_to` equals `user`. It uses `hl_address` as given for the quote and the answer, so pass the policy's lowercase address, the form the vault compares against.

### Output: the answer (stdout, one JSON value, §3.5)

| Field | Type | Present |
| --- | --- | --- |
| `v` | number, `1` | always |
| `user`, `hl_address` | strings, echoed from the input | whenever the input had them |
| `observed_at_ms` | number: Hyperliquid's `time` for the reading the decision rests on | when a reading succeeded |
| `account_value`, `maintenance_margin`, `health` | decimal strings. `health` is `"Infinity"` when the margin is 0 (no positions), always with `decision: "none"` | with `observed_at_ms` |
| `decision` | `"rescue"`, `"none"` or `"unknown"` | always |
| `reason` | string: why (list below) | always |
| `rescue` | object, below | only with `"rescue"` |

`rescue` holds exactly `rescue`'s arguments: `token` (the account ID, `nep141:` removed), `amount` (USDC base units, string), `deposit_address`, `recipient` (= `hl_address`), `quote_id` (1Click's `correlationId`, or `stand-in-<16 hex>` on testnet), `quote` (the exact text that was signed) and `signature` (`ed25519:<base58>`).

**Reasons** the program gives: `at or above the trigger`; `recovered above the trigger on the second read`; `under the trigger on both reads` (the only `rescue`); and for `unknown`: an input error (above), `INVALID_ADDRESS`, `API_ERROR: <detail>`, `MALFORMED_RESPONSE`, `ISOLATED_ONLY`, `INCONSISTENT_MARGIN`, `UNKNOWN_MARGIN_MODE`, `PORTFOLIO_MARGIN`, `the vault's limits leave less than the smallest rescue`, `the dry quote was refused: …`, `the live quote was refused: …`, `the stand-in quote can't be signed: …`, `the dry quote's fee can't be read`, `the live quote has no deposit address`, `the answer would be over 2048 bytes`, `the Hyperliquid API isn't one a vault can name`, `a live 1Click quote pays Hyperliquid mainnet, not the API this vault names`.

**The fee's dry quote** always prices mainnet USDC (1Click has no testnet and doesn't list the testnet token; the fee is the same) and, in testnet mode, refunds `wrap.near` (1Click refuses refund accounts that don't exist on mainnet). It is dry, so it has no deposit address and nothing can be paid through it. The quote in `rescue` still names the vault's `origin_asset` and the user.

**What the vault must still check itself** (the program's word is not enough): `user` and `hl_address` against the pending poke and policy; `observed_at_ms` within 60 s of block time; health recomputed from the two numbers, strictly below the trigger; then every v1 rule through `check_rescue`, including the quote's signature against the vault's own `quote_signer`. Answers measured: 130 to 1,390 bytes; with 1Click's real live quote text, 1,694 bytes.

### A real answer from the program

Made by the A6 build (before B0 added `hl_api` to the input; the answer's format didn't change). Run live on 30 November 2026, 21:32 UTC, with `wasmtime run -S http` against a public Hyperliquid account under a 1.5 trigger. It ran in testnet mode with a **throwaway stand-in key** (seed bytes 7, 7, 7, …; `programs/health-check/tests/fixtures/stand-in-quote.json`), so the only 1Click call was a dry quote, and no real vault would accept this quote. Input: user `demo.near`, trigger 1.5, target 2, `max_amount` 25 USDC.

```json
{"account_value":"490088.787987","decision":"rescue","health":"1.3336883421705927","hl_address":"0x1f250df59a777d61cb8bd043c12970f3afe4f925","maintenance_margin":"367468.75","observed_at_ms":1796074357269,"reason":"under the trigger on both reads","rescue":{"amount":"25000000","deposit_address":"b74fc2bf1167825d5cd7de0d8800dbbfbe530497a1ff3226da31e8b6930304d0","quote":"{\"amount\":\"25000000\",\"amountIn\":\"25000000\",\"amountOut\":\"2468220000\",\"minAmountOut\":\"2443220000\",\"withdrawFee\":\"31530000\",\"depositAddress\":\"b74fc2bf1167825d5cd7de0d8800dbbfbe530497a1ff3226da31e8b6930304d0\",\"depositType\":\"ORIGIN_CHAIN\",\"destinationAsset\":\"1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054\",\"dry\":false,\"originAsset\":\"nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1\",\"recipient\":\"0x1f250df59a777d61cb8bd043c12970f3afe4f925\",\"recipientType\":\"DESTINATION_CHAIN\",\"refundTo\":\"demo.near\",\"refundType\":\"ORIGIN_CHAIN\",\"slippageTolerance\":100,\"swapType\":\"EXACT_INPUT\",\"timestamp\":\"2026-11-30T21:32:31.486Z\"}","quote_id":"stand-in-b74fc2bf1167825d","recipient":"0x1f250df59a777d61cb8bd043c12970f3afe4f925","signature":"ed25519:52uQUwUc4syWjaK9LKb1sGrxZJmwc1VU83ckBPUu4qBpzDQF6caADRzTGvabHBpiA7xBmvBPcv9hJkxV1M9qYQuj","token":"17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1"},"user":"demo.near","v":1}
```

1,390 bytes. `490088.787987 / 367468.75` is exactly `1.3336883421705927`, and the signature verifies over `quote` with Node's own Ed25519. The same run against a healthy account gave `{"…","decision":"none","health":"3.0691773843448966",…,"reason":"at or above the trigger",…}` (267 bytes), and against an account holding only an isolated position, `{"decision":"unknown","hl_address":"0xf081…e39e","reason":"ISOLATED_ONLY","user":"demo.near","v":1}` (130 bytes). For C4's unit tests, `programs/health-check/tests/answer.rs` builds a mainnet-mode answer from 1Click's recorded real quote, whose `quote` and `signature` equal `contracts/vault/tests/fixtures/quote-real.json`.

## Decisions

- **Q1, opt-in:** `allow_poke`, optional, default `false`. **Approved by you on 1 December 2026**; the shared type is merged (#61); C7 is unblocked.
- **Q2, testnet quote source:** option (A). The team's stand-in key is an OutLayer secret only this build can read, only for runs the vault requests. The program reads it from the `STAND_IN_QUOTE_KEY` environment variable; when it's set, the program signs the quote itself and asks 1Click for nothing live.
- **Q3, bounty:** none. Anyone can poke, but nobody is paid to; nothing is taken from the user's reserve to pay a poker. The poker pays OutLayer's run and gas, and gets back the unused part and the held storage (§3.4).
- **Q4, OutLayer:** answered 1 December 2026. R1 (OutLayer's operator and contract still have full-access keys) has no date and stays open as an accountable trust point, shown live on the verify page (D2). R4 is resolved: TLS runs inside the CVM.

## Gotchas

- **Toolchain.** Use Rust 1.100 or newer (`rustup update stable`): near-sdk 5.30.1 needs at least 1.95, CI uses current stable, and the program's reproducible image is **Rust 1.96.0, on purpose**: OutLayer's workers run Wasmtime 36, which provides WASI 0.2.6, and Rust 1.100 builds import WASI 0.2.12, which they refuse before the program starts (B3, 2 December 2026). `check-imports.py` runs after every reproducible build, and CI runs that build, so a newer image can't slip in. The vault's tests build with **cargo-near 0.23.0**; CI installs that release binary and checks its SHA-256 (`.github/workflows/ci.yml`). The vault's *reproducible* build is a different thing: the `sourcescan/cargo-near:0.22.0-rust-1.99.1` image pinned in `contracts/vault/Cargo.toml`. Changing that image changes the vault's bytes and code hash, so change it only on purpose, for a new vault version.
- **Sandbox tests need Linux or WSL.** NEAR publishes no Windows sandbox node, so on Windows `near-workspaces`' build script panics and the vault's tests don't compile. There, run the unit tests with `NEAR_SANDBOX_BIN_PATH=unused cargo test --lib` and everything in WSL Ubuntu: Rust stable with the wasm32 target, cargo-near 0.23.0 installed as CI does, `node scripts/near-sandbox.mjs`, and `CARGO_TARGET_DIR` in the WSL home. Calling WSL from Git Bash, use a script file with `MSYS_NO_PATHCONV=1 wsl -d Ubuntu -e bash /mnt/…/script.sh` and `source $HOME/.cargo/env` in it: `wsl -- bash -lc '…'` expands `$VARIABLES` too early. If Node in WSL can't reach S3, set `NODE_OPTIONS=--network-family-autoselection-attempt-timeout=5000`.
- **CRLF.** Windows checkouts with `core.autocrlf=true` get `\r\n` line endings. The changelog parser read them as part of the line and failed `pnpm test`; fixed in #59 (it splits on `\r?\n`). Write parsers for either ending. `.gitattributes` keeps `*.sh` files LF (in #63), so `build-reproducible.sh` runs from a Windows checkout.
- **The keyless testnet accounts can't be reused.** `lifeline-keyless.testnet` (24 Nov, no rescues) and `vault-v2.soham-lifeline.testnet` with `keeper-v2.soham-lifeline.testnet` (28 Nov, one 2 test USDC rescue for `soham-lifeline.testnet`) have no keys. Nobody can deploy new code to them, so the v2-beta vault needs a **new account** (E1). Their records are in [research/v2/RESULTS.md](../research/v2/RESULTS.md), and the verify page reads them.
- **Never touch mainnet v1.** `vault.lifeline-hq.near` (code `FUWd4fuX…`, still with its full-access key) holds the team's own mainnet user's 1.148452 USDC reserve, in real USDC, and `keeper.lifeline-hq.near`'s only key can call `rescue`. v2-beta deploys nothing there and sends nothing there; any mainnet transaction needs the human's OK first (CLAUDE.md, rule 5).
- **The program's hash changes with every change to its source, lockfile or image.** C2 pins one hash at init, fixed for life once the key is gone, so build the program from the exact commit you deploy with (`build-reproducible.sh` prints it) and only after the program is final.
- **The two program fixes for testnet are in B0 (#66).** The fee's dry quote prices mainnet USDC and, in testnet mode, refunds `wrap.near`. The Hyperliquid API comes from the vault's `hl_api` init argument. So the new vault needs `hl_api` among its init args (C2) and in every `input_data` (C3). Checked live on 30 November 2026 with a testnet-shaped input: Hyperliquid testnet `0xabed…a161` read health 64.317 (`none`), and with the trigger set to 70, above its health on purpose, answered `rescue` in `usdc.lifeline-team.testnet`.

## Who owns what in v2-beta

As agreed for v2-beta on 1 December 2026, and handed over in full the same evening:

| Folder | Owner |
| --- | --- |
| Every code folder, `programs/` included | Prashant writes; Soham reviews every PR and approves the gates |
| `packages/shared` | both approve every change |
| `README.md`, `docs/` | both write |

CLAUDE.md's "Who owns what" table shows the same split.
