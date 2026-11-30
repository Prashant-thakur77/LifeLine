# Lifeline v2-beta: permissionless verified rescue (design)

Status: design only, 29 November 2026, with the team's decisions on Q1–Q4 recorded in §5 (Q1 approved by both teammates on 1 December 2026), and OutLayer's answers on R1 and R4 added on 1 December 2026. Nothing here is built, deployed or sent. Testnet first; mainnet is out of scope until the team decides otherwise.

**The idea.** Today a rescue happens only when Lifeline's keeper, the one account a user's policy names, calls `rescue`. In v2-beta **anyone** may call `poke(user)` on the vault. The vault then asks [OutLayer](https://app.outlayer.ai/docs/getting-started) to run one pinned WebAssembly program inside an Intel TDX enclave. That program reads the user's Hyperliquid health and, if it is under the trigger, fetches a signed 1Click quote. The result comes back to the vault in a callback. The vault then runs **the same rescue checks as v1**, unchanged, before any money moves.

**What this changes, in one line.** Who may start a rescue changes: anyone, instead of one keeper. Who decides "health is below the trigger" changes too: a pinned program in a TEE reached through OutLayer, instead of Lifeline's keeper. Where the money can go doesn't change. It is still checked on chain against 1Click's signature, the user's Hyperliquid address and the user's caps.

Sources are listed at the end. **[D-…]** marks an OutLayer docs page, **[S-…]** the OutLayer source repository at commit `44af6e9`, **[C-…]** a view call made on 29 November 2026, and **[L-…]** a file in this repo. Where the docs disagree with each other or with the chain, this note says so and follows the chain.

> `outlayer.fastnear.com/docs` answered HTTP 525 on 29 November 2026. The same docs are served at `app.outlayer.ai/docs`, which is what is cited. NEAR's page [D-NEAR] links to OutLayer's GitHub repository as the source; the repository was read at a fixed commit so every line citation stays valid.

---

## 1. The OutLayer flow from a NEAR contract on testnet

### 1.1 Accounts

| Role | Testnet | Mainnet | Source |
| --- | --- | --- | --- |
| Main contract (`request_execution`) | `outlayer.testnet` | `outlayer.near` | [D-NI], [S-C L7-8] |
| Operator: the only account the main contract takes results from | `worker.outlayer.testnet` | `worker.outlayer.near` | [S-C L10-14], [S-RC L8-11], [C-1] |
| Governance (keystore DAO) | `dao.outlayer.testnet` | `dao.outlayer.near` | [S-C L246-250], [C-2] |
| Owner (ops) | `owner.outlayer.testnet` | `owner.outlayer.near` | [S-RC L8-11], [C-1] |

On testnet `get_config` answers `["owner.outlayer.testnet","worker.outlayer.testnet"]`, `get_governance` answers `"dao.outlayer.testnet"`, and `is_paused` is `false` [C-1], [C-2].

### 1.2 `request_execution`: the arguments

A contract calls `request_execution` on `outlayer.testnet` as a payable function call [D-NI], [S-C L40-56], [S-PX L57-93]:

```
request_execution(source, resource_limits?, input_data?, secrets_ref?, response_format?, payer_account_id?, params?)
```

| Argument | What v2-beta passes | Notes, with sources |
| --- | --- | --- |
| `source` | `{"WasmUrl": {"url": "https://test.fastfs.io/<owner>/outlayer.testnet/<sha256>.wasm", "hash": "<sha256>", "build_target": "wasm32-wasip2"}}` | `url` must be `https://`, at most 2048 bytes. `hash` is SHA-256 as 64 lowercase hex characters, and the worker refuses bytes that don't match [S-C L62-68], [S-PX L218-249], [D-DG]. `Project` also exists, but `version_key: null` runs whatever version the project's owner has made active (`set_active_version`), so it doesn't pin code [S-C L59-61], [S-C L364-370]. `GitHub {repo, commit}` is accepted by the contract, but builds are off by default on OutLayer's coordinator (`BUILDS_ENABLED`) and refused off chain [S-C L69-72]. The docs pages don't cover a GitHub source [D-GS], [D-DG]. NEAR's overview says OutLayer "clones, compiles, and caches" from GitHub [D-NEAR]; the repo says otherwise today, so v2-beta uses `WasmUrl` |
| `resource_limits` | fixed by the vault, e.g. `{"max_instructions": 2000000000, "max_memory_mb": 128, "max_execution_seconds": 30}` | **Must always be passed**, even as `{}`. Without it the request compiles only and runs nothing [S-C L73-76], [D-GS]. Defaults are 1 billion instructions, 128 MB and 60 s [S-C L73-76] |
| `input_data` | the JSON the vault builds (§3.3) | Arrives as the program's stdin; at most 1.5 MiB [S-C L77-79], [D-GS] |
| `secrets_ref` | `null` (mainnet); on testnet the stand-in key row (§3.7) | `{profile, account_id}` [S-C L80-83] |
| `response_format` | `"Json"` | `Text` (default), `Json` or `Bytes` [S-C L84] |
| `payer_account_id` | the account that called `poke` | Gets the unused NEAR back. Defaults to the caller of `request_execution`, which would be the vault [S-C L85], [S-PX L92] |
| `params` | `null` | `attached_usd` and the build flags; not needed [S-C L86-96] |

**Gas.** Attach at least 100 TGas to `request_execution`; 200 TGas is recommended. OutLayer creates its own settlement callback with 50 TGas taken from that [S-C L136-139], [D-GS]. OutLayer's proxy example gives `request_execution` all the unreserved gas (`with_unused_gas_weight(1)`) and a fixed share to the caller's own callback. It asks users to attach 300 TGas to the outer call [S-PX L333-350].

### 1.3 How the program is pinned

- The vault names the program by `WasmUrl` and its SHA-256. "A version is a file named by its hash ... The worker refuses a file whose bytes do not match the hash" [D-DG]. The contract checks the hash format and the worker checks the bytes [S-C L62-68]. The worker fetches the URL over `https://`, port 443, public addresses only, with a 10 MB cap [S-WK L98].
- The per-execution attestation records the SHA-256 of the bytes that ran (`wasm_hash`) [S-WA L123-150], [D-TEE].
- The attestation "identifies which binary ran, not which source it was compiled from"; linking it to source needs a reproducible build [D-TV]. OutLayer suggests `build_github_wasm.sh` in a pinned Docker image, and a committed `Cargo.lock` [D-WASI], [D-SEC], [D-TEE]. A different toolchain gives different bytes and so a different hash [D-WASI].
- The file is uploaded with `outlayer upload` (FastFS by default; on testnet `test.fastfs.io`). Any `https` URL works [S-WT L1236-1241], [D-GS].

**For v2-beta:** the vault is keyless (like `vault-v2.soham-lifeline.testnet`), so the program's hash, mirror URLs, build target and resource limits are init arguments that can never change. A new program means a new vault.

### 1.4 The callback, and how the vault knows the answer came from a TEE worker

**Shape.** `request_execution` yields until a worker resolves the run, and its return value is the run's output. The caller chains its own callback with `.then(...)` [S-PX L17-19], [D-DG]. The callback receives **only the program's output**: for `Json`, the JSON the program printed. "There is no envelope of OutLayer's around the output" [S-PX L251-266], [S-C L141-143].

| The callback gets | Meaning | The deposit | Source |
| --- | --- | --- | --- |
| `Ok(Some(output))` | the run succeeded and printed `output` | the unused part goes to `payer_account_id` | [S-PX L404-412] |
| `Ok(None)` | the run failed, timed out or printed nothing | charged what it used (the base fee if it never started), the rest to `payer_account_id` | [S-PX L411], [S-C L149-159] |
| `Err(PromiseError)` | `request_execution` panicked: refused at the door (too little deposit, a limit over its cap, a bad source, paused) | NEAR returns **the whole deposit to the calling contract**, which must forward it | [S-PX L412] |

**No proof reaches the contract.** The callback carries no attestation, quote or signature. Checking an Intel TDX quote on chain for each call is "deliberately avoided; it is prohibitively expensive in gas" [D-TEE]. The per-execution TDX quote is uploaded to OutLayer's coordinator and is publicly readable at `GET https://api.outlayer.ai/attestations/by-request/{request_id}` (also by job, call or tx) [S-WA L176-187]. Anyone can verify it off chain with the dashboard or the `outlayer-verify` CLI [D-TV], [D-TEE].

**So on chain the trust is a chain of accounts, not a proof**:

1. Our callback is `#[private]`, so only the vault's own promise can call it. Its input is the value `outlayer.testnet`'s `request_execution` resolved to [S-PX L17-19].
2. `outlayer.testnet` takes a result only from its operator (`predecessor == operator_id`) through `resolve_execution` or `submit_execution_output_and_resolve` [S-C L202-228], [S-WA L113-117].
3. The operator `worker.outlayer.testnet` gets a worker key only through `register_worker_key`. That method verifies the TDX quote with Intel's DCAP and Intel collateral it caches, and requires TCB `UpToDate`. All five measurements (MRTD, RTMR0–3) must match a DAO-approved build, and the key must be the quote's `report_data`. The key is then added as a function-call key on `outlayer.testnet` for four methods, with a 10 NEAR allowance [S-WA L31-73], [S-RC L43-61], [D-TEE].
4. On 29 November 2026 `worker.outlayer.testnet` held 27 keys. 26 are function-call keys with receiver `outlayer.testnet` and exactly those four methods [C-3].

**The gap (see §5, R1).** Step 3 holds only if nothing else can put a key on `worker.outlayer.testnet` or change `outlayer.testnet`'s code. On 29 November 2026 `outlayer.testnet`, `worker.outlayer.testnet` and `dao.outlayer.testnet` each held **one full-access key**, the same one: `ed25519:4fs2U8sGGkPfLSSCBfVN7HfZCL9pMnKdbuMgeCeETXcE`. Mainnet is the same: `outlayer.near` and `worker.outlayer.near` share `ed25519:FsjyGtuP4d1LTFAzv1Gm5uBF8P29oZtSG6GAFJrndje7` [C-3]. OutLayer's own threat model says the operator account "holds none" and notes the main contract "would accept results signed with it" [S-WA L202]. Its contract README calls the v14 migration "the last deploy made with the contract account's full-access key" [S-C L915-917]. Today, whoever holds that key can post any output as if a worker had produced it. OutLayer's team says the keys are an unused transition-period backup with no deletion date yet, and that any use would be a public transaction on chain [O-1].

### 1.5 Cost per execution and who pays

Testnet prices on 29 November 2026 (`get_pricing`, yoctoNEAR) [C-4]:

| Item | Value | In NEAR |
| --- | --- | --- |
| `base_fee` | `1000000000000000000000` | 0.001 per run |
| `per_million_instructions_fee` | `100000000000000` | 0.0000000001 per million instructions |
| `per_ms_fee` | `100000000000000000` | 0.0001 per second of run time |
| `per_compile_ms_fee` | `100000000000000000` | 0.0001 per second, when the worker compiled |

- **Attach** `estimate_execution_cost(resource_limits, input_len, output_len)`. That covers the compute for the limits asked, plus 0.00001 NEAR per byte of input above 32 KB and per byte of stored output; both are held and returned at settlement [S-C L112-118], [D-GS], [D-PR].
- **Charged** `base_fee + instructions/1e6 × per_million_instructions_fee + time_ms × per_ms_fee` (+ compile time when compiled), capped at the deposit [S-C L149-159], [D-PR]. A run that outlived the 200-block yield window pays the base fee [S-C L155-156].
- **Refunds.** The rest goes to `payer_account_id` [S-C L85], [D-DG]. The docs disagree on failed runs: "failed executions are not refunded (anti-DoS protection)" [D-PR] versus "charged for the resources it used; the rest ... refunded" [D-NI], [S-C L151-154]. v2-beta's poker must budget for losing the whole compute part on a failure.
- **Output size matters.** An output of 1024 bytes or more is stored in the contract until settlement, and its bytes must fit in the deposit (0.00001 NEAR per byte, held then returned). Otherwise the request fails with `output_storage_unpaid:` [S-C L120-134], [D-WASI]. A real signed 1Click quote is about 1.2 KB ([L-quote]), so the program's answer will be stored.

**Live estimates** for the limits in §1.2 (2 billion instructions, 128 MB, 30 s), with 512 bytes of input [C-5]:

| `output_len` | Deposit to attach | Of which held for output storage (returned) |
| --- | --- | --- |
| 2048 | 0.0244802 NEAR | 0.02048 |
| 4096 | 0.0449602 NEAR | 0.04096 |

For the same limits with no output, the estimate is 0.0040002 NEAR [C-5]. **Charged** for a run of about 5 s, with five HTTPS calls (§2): about 0.001 + 0.0005 = **0.0015 NEAR**, plus compile time on a cold worker. This is an estimate to measure in step B6 (§6), not a figure from the docs.

**Who pays in v2-beta:** whoever calls `poke` (§3.4). The user's reserve pays nothing extra in NEAR; the user's USDC pays 1Click's fee only when a rescue happens, as in v1.

### 1.6 Timing

- A request lives in a 200-block yield window. After 400 blocks anyone can cancel it as stale (`cancel_stale_execution`), and the payer is refunded above the base fee [S-C L155-156], [S-C L161-184]. The docs pages don't cover this [D-DG].
- Limits: `get_max_limits` = `[500000000000, 180, 300]` on testnet [C-4], matching [S-C L145-147] and [D-PR]. The WASI page states 100 billion and 60 s [D-WASI]; the chain is what the contract enforces.

---

## 2. Can the program do HTTPS from the enclave?

**Yes, with the `wasm32-wasip2` target only.** Outbound HTTP goes through `wasi:http`, for example with the `wasi-http-client` crate. WASI P1 has no network [D-WASI], [S-WT L94-113], [S-WT L230-311]. There are no raw sockets: TCP, UDP and name lookup are refused [S-WT L71-73], [S-EX L20-26], [S-WK L164-168].

| Limit | Value | Source |
| --- | --- | --- |
| Hosts | Public addresses only: loopback, private and link-local ranges are refused. A manifest's `capabilities.network` can make it an exact-host allowlist | [S-WT L521-524] |
| Per-request timeout | 30 s, or the `timeout_secs` of the host's manifest entry, never past the run's end. **Two requests over their timeout fail the run** | [S-WT L85-89], [S-WK L224] |
| Run time | default 60 s, at most 180 s; the worker never times a run below 5 s | [S-WT L78-81], [C-4] |
| Output | stdout up to 10 MiB; up to 1.5 MiB to a NEAR contract | [S-WT L321], [D-WASI] |
| Egress record | Every run's outbound connections go through an "egress audit" | [S-WK L164-168] |
| Region | A worker operator may refuse routes its node can't reach ("a venue that geofences the country the node sits in"). An unclaimed task waits until the caller's timeout | [S-WK L172-182] |
| Not documented | Where TLS terminates (in the workload or a gateway), proxies, response-size caps per request, rate limits | [D-TEE], [D-TV] cover none of these; [D-TV] lists a "TLS-in-TEE" gateway for self-hosted nodes without saying it applies to outbound calls |

**What v2-beta's program calls**: five requests, all well inside these limits.

| # | Request | Why |
| --- | --- | --- |
| 1 | `POST https://api.hyperliquid.xyz/info` `{"type":"clearinghouseState","user":<hl_address>}` | Health, as today: `crossMarginSummary.accountValue / crossMaintenanceMarginUsed` ([L-health], CLAUDE.md "Facts checked against live APIs") |
| 2 | `POST …/info` `{"type":"userAbstraction","user":…}` | Margin mode. An account with only isolated positions reads 0 maintenance margin, which must be **unknown, never safe** ([L-account]) |
| 3 | `POST …/info` `clearinghouseState` again, after the quote | Health is still under the trigger when the quote is in hand. The keeper doesn't do this today; it's cheap here and narrows the time window |
| 4 | `POST https://1click.chaindefuser.com/v0/quote` with `dry: true` | Read `withdrawFee` to size the rescue, as the keeper does ([L-keeper L318-333]) |
| 5 | The same with `dry: false` | The signed quote with a fresh deposit address that the vault will check |

Test it locally with `wasmtime run -S http` before OutLayer [S-WT L311].

**HTTPS:** TLS for outbound calls runs inside the CVM, with no proxy in between (§5, R4, resolved by OutLayer's answer [O-1]). Still open: whether a 1Click JWT is needed for these quotes is also open: today's keeper sends none ([L-intents]). If one is needed, it goes in an OutLayer secret (§3.7).

---

## 3. Proposed contract changes

### 3.1 Shape

```
anyone ── poke(user) + deposit ──► vault
                                    │ pre-checks (cheap, no money)
                                    │ records one pending poke for the user
                                    ▼
                    outlayer.testnet.request_execution(pinned WasmUrl, fixed limits,
                                    input = vault-built JSON, Json, payer = poker)
                                    │ yield … worker runs the program in TDX …
                                    │         (HL ×3, 1Click dry + signed)
                                    ▼ resume
                    vault.on_health_result(user, nonce, Result<Option<Answer>>)
                                    │ clears the pending poke first
                                    │ answer "rescue" → the v1 rescue checks, unchanged
                                    ▼
                    same storage_deposit → ft_transfer → on_rescue_transfer as v1
```

v2-beta is **a new vault build on a new account**, deployed keyless like `vault-v2.soham-lifeline.testnet` ([L-v2]). Its code hash will differ from `FUWd4f…`, and users move by `withdraw` and deposit. The v1 vaults are not changed.

### 3.2 New init arguments (fixed for life once the key is deleted)

| Argument | Testnet value | Why |
| --- | --- | --- |
| `tokens`, `quote_signer` | as v1 | Unchanged ([L-vault L170-192]) |
| `outlayer` | `outlayer.testnet` | The only account `request_execution` goes to |
| `program` | `{sha256, build_target: "wasm32-wasip2", urls: [up to 3 https mirrors]}` | The pin. A poker picks a mirror by index; all share one hash, so a dead host costs liveness, not safety |
| `limits` | `{max_instructions: 2e9, max_memory_mb: 128, max_execution_seconds: 30}` | Callers can't pick limits so tight that the run fails on purpose |
| `hl_api` | `"https://api.hyperliquid-testnet.xyz"` (mainnet: `"https://api.hyperliquid.xyz"`) | The Hyperliquid API the program reads, passed in every `input_data`, so a poker can never choose it. The program accepts only these two values (added in B0, 30 November 2026) |

### 3.3 `poke(user, mirror)`: payable, anyone

Pre-checks, all before any NEAR leaves the vault. Each refuses with a code, like v1:

1. The user has a policy, has opted in (§3.6) and isn't paused.
2. **No poke in flight** for this user. A pending poke older than 400 blocks counts as gone, the same staleness OutLayer uses [S-C L163-165].
3. **At least `POKE_MIN_INTERVAL` (30 s) since this user's last poke.**
4. The v1 cooldown since the last rescue has passed, at least 2 USDC is left under the 24 h cap, and the reserve holds at least 2 USDC. These are the same rules `rescue` applies, read early so nobody pays for a run that can't end in a rescue.
5. `attached ≥ POKE_MIN_DEPOSIT`. That is OutLayer's estimate for the fixed limits with `output_len` 2048 (0.0245 NEAR today [C-5]), plus the 0.00125 NEAR USDC storage the rescue pays for the deposit address ([L-vault L374-380]), plus the pending record's storage. It is fixed at init. If OutLayer raises its price, the request is refused at the door (`Err`), the vault refunds in full, and pokers attach more: the vault forwards everything above its own part.
6. `prepaid_gas ≥ 300 TGas`.

Then:

- Store `PendingPoke {caller, nonce, at_block, storage_held}`.
- Build `input_data` from chain state only:
  `{"v":1, "user", "hl_address", "hl_api": <init arg>, "trigger", "target", "max_amount": min(max_per_rescue, left_today, reserve), "min_amount": "2000000", "origin_asset": "nep141:<tokens[0]>", "destination_asset", "refund_to": user}`.
  The program prices 1Click's fee with a dry quote for **mainnet** USDC whatever `origin_asset` is, since 1Click has no testnet and doesn't list the testnet token (the fee is the same). In testnet mode that dry quote refunds `wrap.near`, because 1Click refuses refund accounts that don't exist on mainnet; a dry quote has no deposit address, so nothing can be paid through it. The quote the vault checks still names `origin_asset` and the user. Without a stand-in key (mainnet mode) the program answers `unknown` unless `hl_api` is mainnet's: a live 1Click quote pays Hyperliquid mainnet.
- Call `request_execution(WasmUrl(program.urls[mirror], sha256, target), limits, input_data, secrets_ref, "Json", payer = caller, null)`. It gets `attached − storage_held` and all unreserved gas, then `.then(on_health_result(user, nonce))` with **80 TGas** of static gas: the v1 rescue needs at least 60 TGas ([L-vault L40-45]).

### 3.4 Who pays, and refunds

| Money | Paid by | Comes back |
| --- | --- | --- |
| OutLayer compute (about 0.0015 NEAR per run, §1.5) | the poker, from the deposit | The unused part, straight from OutLayer to the poker (`payer_account_id`) [S-C L85] |
| Output storage held by OutLayer (0.02 NEAR) | the poker, held | Returned to the poker at settlement [S-C L112-118] |
| The whole deposit when OutLayer refuses at the door | — | NEAR returns it to the vault, and the callback forwards it to the poker [S-PX L412] |
| 0.00125 NEAR for the deposit address's USDC storage | the poker, held by the vault | Spent if a rescue is sent; otherwise refunded by the callback |
| Gas of the poke transaction | the poker | — |
| 1Click's flat fee, about 0.3153 USDC plus about 0.011% | the user's reserve, only when a rescue is sent | As in v1 (CLAUDE.md) |

**No bounty in v2-beta (Q3, decided 29 November 2026).** Anyone *can* poke, but nobody is paid to. In practice the user, Lifeline's own service and any third party who wants to will poke. Nothing is taken from the user's reserve to pay a poker.

### 3.5 `on_health_result(user, nonce, #[callback_result] result)`: `#[private]`

It must never panic before the pending poke is cleared and the poker's money is settled; a panic would strand both. So the v1 checks are moved into one function that **returns** the refusal instead of panicking (§4).

1. If the pending poke isn't `(user, nonce)`, log `poke_unknown` and return. This guards against replays after staleness.
2. Clear it.
3. `Err(_)`: forward the whole returned deposit plus `storage_held` to the caller and emit `poke_refused_by_outlayer`.
4. `Ok(None)`: refund `storage_held` and emit `poke_failed`. A failed or empty run is **unknown, never safe**, and so moves nothing.
5. `Ok(Some(answer))`:
   - `answer.user` must equal `user`, `answer.hl_address` the policy's, and `answer.observed_at_ms` must be within 60 s of the block time; otherwise emit `poke_answer_rejected`.
   - The vault **recomputes health itself** as `answer.account_value / answer.maintenance_margin`; it never trusts the answer's own `health` field. A `"rescue"` is refused (`poke_answer_rejected`, reason `NOT_BELOW_TRIGGER`) unless that recomputed health is below the policy's trigger. A maintenance margin of 0 or less, or a value that won't parse, is unknown, and unknown never rescues. This catches a program or answer whose decision contradicts its own numbers. It can't catch numbers that are themselves false (R1).
   - If `answer.decision` is `"none"` or `"unknown"`, emit `health_checked {user, health, observed_at, decision}` and refund `storage_held`.
   - If it is `"rescue"`, call `check_rescue(user, token, amount, deposit_address, recipient, quote_id, quote, signature, origin = Poke)`. **The v1 rules run unchanged**: on `Err(code)` emit `poke_rescue_refused {code}` and refund; on `Ok` run `send_rescue(...)`, the v1 state changes and promise chain. The `rescue` event gains `"via": "poke"` and `"caller"`.

The program's answer (stdout, JSON):

```json
{"v":1,"user":"…","hl_address":"0x…","observed_at_ms":0,
 "account_value":"…","maintenance_margin":"…","health":"1.41",
 "decision":"rescue"|"none"|"unknown","reason":"…",
 "rescue":{"token":"…","amount":"…","deposit_address":"…","recipient":"0x…",
           "quote_id":"<correlationId>","quote":"<signed text>","signature":"ed25519:…"}}
```

### 3.6 Opting in

A user's policy must allow pokes; nobody is moved to permissionless rescue silently.

**Decided (Q1, 29 November 2026; approved by Prashant on 1 December 2026):** a new policy field `allow_poke`, **optional, default `false`**. A `set_policy` call that leaves it out keeps today's behaviour, so existing callers and stored policies need no change. It touches `set_policy`'s input, the contract's `PolicyInput` and the `packages/shared` types, which CLAUDE.md says both teammates approve. Both have: `packages/shared` now has `Policy.allowPoke?: boolean`, `ALLOW_POKE_DEFAULT = false` and `allowsPoke(policy)`, kept out of `POLICY_DEFAULTS` so policies built from the defaults don't send the field to today's vaults. Step C7 is unblocked.

The rejected alternative was a sentinel, `keeper == <the vault's own account>` meaning "pokes only". It needs no schema change, but its meaning is hidden and the dashboard and verify page would have to explain it.

### 3.7 Testnet only: where the signed quote comes from

1Click has no testnet (CLAUDE.md), and the vault checks quotes against `quote_signer` with mainnet's Hyperliquid destination compiled in ([L-quote-rs]). **Decided (Q2, 29 November 2026): option (A).** Both options were:

- **(A) The team's stand-in key, held by OutLayer (chosen).** Today the testnet vault trusts the team key `ed25519:82Dd…ej8U`, and the keeper signs stand-in quotes with it ([L-stand-in]). In v2-beta the program signs the stand-in quote inside the enclave, with that key stored as an OutLayer secret that only this program may read:
  - its `accessor` is `{"WasmHash": {"hash": "<program sha256>"}}`, so only this exact build decrypts it [S-C L540-547], [D-SEC];
  - its condition is `{"Predecessor": {"condition": {"Whitelist": {"accounts": ["<v2-beta vault>"]}}}}`, so only a run that the vault itself requested gets it [S-C L677-704]. A direct `request_execution` with made-up input gets nothing.

  The honest note is the same as v1 testnet's: the quote is the team's, not 1Click's.
- **(B) Tidepool**, the community sandbox with 1Click's API on NEAR testnet ([L-tidepool]). It would need the destination asset and the 6→8-decimal ratio, compiled into today's vault, to become init arguments: Tidepool pays `nep141:hypercore.tp-omft.testnet` at 6 decimals. It also caps payouts at 5 USDC. That gives a real cross-chain delivery to Hyperliquid testnet, but adds a dependency on a third-party sandbox.

On mainnet no secret is needed: 1Click signs the quote itself, and the vault already checks that.

---

## 4. Identical to v1, and new

**Identical: the same code, moved, not changed.** These are the checks in `rescue` today ([L-vault L284-388]):

- `paused` refuses; the rescue pays in `tokens[0]` only.
- `recipient == policy.hl_address`.
- `0 < amount ≤ max_per_rescue`; the 24 h total ≤ `max_per_day`; the cooldown has passed; the reserve is enough.
- The deposit address was never paid before.
- The quote is at most 4096 bytes, `quote_id` is 1–128 characters, and the quote is signed by `quote_signer`.
- `quote::check`: the quote pays this deposit address, this amount, to `policy.hl_address`, refunds the user's own account, is at most 120 s old, and is for the Hyperliquid USDC destination. Its flat fee is at most 1 USDC, at least 99.7% is delivered after the fee, and there are no redirecting fields (CLAUDE.md, vault methods).
- State is written before the transfer: reserve debited, rescue recorded, deposit address marked used. Then USDC `storage_deposit`, `ft_transfer` and `on_rescue_transfer`, which refunds on failure.
- `set_policy` ranges, `pause`/`unpause`, `withdraw` at any time, deposits, every view, and the NEP-297 events.
- **The keeper path stays.** `rescue()` from the user's named keeper still works and panics with the same messages. A user can have a keeper, allow pokes, or both.

The proof of "unchanged" is that every existing vault unit and sandbox test passes without edits after the refactor (step C1, §6).

**New:**

| New | Why |
| --- | --- |
| `check_rescue(...) -> Result<Prepared, &'static str>` and `send_rescue(Prepared)` | The v1 body split in two so the callback can refuse without panicking; `rescue()` becomes `check_rescue(...).unwrap_or_else(panic)` + `send_rescue` |
| `poke`, `on_health_result`, `PendingPoke`, `last_poke_at` | §3.3–3.5 |
| Init: `outlayer`, `program`, `limits` | §3.2 |
| Policy opt-in (`allow_poke`) | §3.6, needs both teammates' approval |
| Events `poke`, `health_checked`, `poke_failed`, `poke_refused_by_outlayer`, `poke_answer_rejected`, `poke_rescue_refused`; `rescue` gains `via` and `caller` | So the dashboard, ledger and verify page can show every poke and its outcome |
| Views `get_pending_poke(user)`, `get_program()` | The verify page can show the pinned hash and URLs |
| The WASM program (`programs/health-check`, a new folder) | §2; reproducibly built |

---

## 5. Risks and unknowns

**R1. OutLayer's operator and contract still have full-access keys (high).** See §1.4 and [C-3]. Until they are deleted, OutLayer's key holder can resolve any request with any output, and can redeploy `outlayer.testnet`.

OutLayer's answer, 1 December 2026 [O-1]: "No date yet. The keys are a transition-period backup and aren't used: builds and upgrades go only through DAO votes. Any use would be a public transaction on chain." **R1 stays open.** It's an accountable trust point rather than a hidden one: any use of those keys is visible on chain. The verify page shows the keys live (step D2), so anyone can see whether they are still there and whether they have been used.

The bound on what that costs a user is the same as a compromised v1 keeper key. All a forged answer can do is fire rescues the v1 checks allow:
- the money goes only to the user's own Hyperliquid address;
- each rescue rides on a quote signed by `quote_signer`: 1Click on mainnet, the team's stand-in on testnet;
- within `max_per_rescue`, `max_per_day` and the cooldown.

The loss is 1Click's fee per rescue (about 0.32 USDC) plus margin moved from the reserve into the user's own account. **v2-beta improves liveness and who may act; it doesn't remove a trusted party.** The write-up should say "verified by a TEE, through OutLayer, whose operator keys are still a trust point", and the verify page should show those keys live, as it shows ours.

**R2. Governance can change what runs (medium).** OutLayer's contracts upgrade through the DAO, 72 h on mainnet; the testnet delay isn't stated [S-C L246-259]. The DAO also approves worker builds [S-RC L20-31]. The vault can't pin OutLayer's own code. If an upgrade changes `request_execution`'s interface, pokes stop working, but money stays safe: the program is pinned by hash, the rescue checks are ours, and the keeper path remains.

**R3. Liveness depends on OutLayer, FastFS and the mirrors (medium).** The operator can censor or stop [D-TV]. Every `WasmUrl` mirror must stay up [S-WK L98]. Mitigations: up to 3 mirrors, keeping the keeper path, and stale requests settle by themselves [S-C L161-184].

**R4. How outbound TLS leaves the enclave (resolved, 1 December 2026).** `wasi:http` passes an "egress audit" [S-WK L164-168]. [D-TV] mentions a "TLS-in-TEE" gateway for self-hosted nodes, but not for outbound calls. If TLS ended outside the CVM, a host could alter Hyperliquid's answer. OutLayer's answer [O-1]: "Inside the CVM. The worker opens the connection and runs TLS itself, with the certificate roots built into the attested worker image. No proxy or gateway sits in between, and the host sees only ciphertext." So a host can't alter Hyperliquid's or 1Click's answer without breaking TLS, and the certificate roots are covered by the worker's attested measurements. This rests on OutLayer's word and the attested image, like the rest of the worker.

**R5. A geofenced or blocked Hyperliquid (medium, unknown).** Worker operators exclude routes their node can't reach [S-WK L172-182]. If no worker can reach `api.hyperliquid.xyz`, pokes time out and the poker pays the base fee.

**R6. Reproducible `wasm32-wasip2` build (medium; shown on 30 November 2026).** OutLayer warns that the WASI toolchain is version-sensitive [S-WT L527-560], and that another toolchain gives other bytes [D-WASI]. We must show two clean builds give the same SHA-256 before the hash goes into an immutable vault. `programs/health-check/build-reproducible.sh` builds the committed source in `rust:1.100.0-slim-trixie`, pinned by digest, with `--locked` crates, remapped paths and a fresh container each time. Two clean builds gave the same 564,132 bytes, SHA-256 `c53420f90fa6ac055c8e5d360c9291d783812ab1b9c956fc4f7f4806e58759bc`, with no machine or container path in them. The hash changes whenever the program's source, lockfile or image changes, so the vault must pin the hash of the exact commit it is deployed with.

**R7. The docs disagree on refunds and limits (low).** Failed runs are "not refunded" [D-PR] versus charged-what-used [D-NI], [S-C L151-154]. The WASI page says 100 billion instructions and 60 s [D-WASI]; the chain says `[500000000000, 180, 300]` [C-4]. Design for the worse case and read live values.

**R8. Gas fit (low, must measure).** The poke transaction is limited to 300 TGas. It needs about 10 TGas for the poke, at least 100 for `request_execution` (200 recommended, 50 of it for OutLayer's settlement) [S-C L136-139], and 80 for our callback. The callback's rescue branch must fit in 80 TGas, measured in the sandbox.

**R9. Quote freshness across the yield (low).** The vault refuses quotes older than 120 s. The program's run plus the resume takes seconds, but a slow worker queue could push it over; the outcome is then a refused rescue and a refund, never a bad payment.

**R10. Griefing (low).** A griefer can keep a user's single poke slot busy, but only by paying for real runs that compute the same honest answer: a run with the vault's fixed program and limits gives the same decision whoever pays. Underpaying is refused at the door and refunded immediately. Pokes can't fire a rescue that the TEE program and v1 rules wouldn't.

**R11. Privacy (low).** `input_data` and the answer are public on chain and in OutLayer's events [S-C L818-835]. They contain nothing that isn't already public: the Hyperliquid address is in the policy.

**Decisions, 29 November 2026:**
- **Q1, opt-in: `allow_poke`, optional, default `false`: approved** by Prashant on 1 December 2026, since it touches `packages/shared` (§3.6). The shared type is in; step C7 is unblocked.
- **Q2, testnet quote source: option (A)**, the team's stand-in key held as an OutLayer secret that only this build can read, and only for runs the vault requests (§3.7).
- **Q3, bounty: none** (§3.4).
- **Q4, OutLayer: asked** about R1 (a date for deleting the full-access keys) and R4 (where outbound TLS ends). **Answered on 1 December 2026** by the OutLayer team [O-1]: R1 has no date and stays open as an accountable trust point, shown live on the verify page; R4 is resolved, since TLS runs inside the CVM.

---

## 6. Build plan in micro-steps

Each step is one file or one function, ends with a check that prints real output, and is committed when the check passes (CLAUDE.md, "How to work"). No mainnet. Nothing is deployed until step E.

**A. The program (`programs/health-check`, wasm32-wasip2)**

1. A1. Crate skeleton pinned to OutLayer's tested versions (`wasi-http-client = "0.2"`, `serde_json`) [S-WT L527-560]. It reads stdin JSON and prints `{"v":1,"decision":"unknown"}`. Check: `wasmtime run` echoes it.
2. A2. `health(clearinghouseState) -> Health | Unknown`, a pure function. It is a port of `parseClearinghouseState`, with **the same fixtures as `packages/hyperliquid`'s tests** so both give identical numbers. Check: `cargo test`.
3. A3. `size(health, policy, withdraw_fee) -> amount`, a pure function. It is a port of `sizeRescue` ([L-sizing]), held to its test table: `(needed + fee) × 1.01`, cut to the caps and the reserve, never under 2 USDC. Check: `cargo test`.
4. A4. Hyperliquid reads over `wasi:http` (requests 1–3, §2). Check: `wasmtime run -S http` against a real address prints its health, matching `pnpm --filter hyperliquid live <address>`.
5. A5. 1Click dry, then live quote (requests 4–5), refusing any quote whose recipient, refund account or asset differs. On testnet option (A), sign a stand-in quote instead, a port of `signTestnetQuote`; its test holds the hash equal to the TypeScript one. Check: `cargo test` and one live dry quote.
6. A6. Assemble the answer JSON, kept under 2048 bytes so the §1.5 deposit covers it. Check: run against three Hyperliquid accounts: healthy, under the trigger, isolated-only (which must give `unknown`).
7. A7. Reproducible build in a pinned Docker image. Check: two clean builds give the same SHA-256 (R6). Done 30 November 2026: `programs/health-check/build-reproducible.sh`, two builds, one hash.

**B. On OutLayer testnet, no vault yet** (testnet NEAR only)

0. B0. Two program fixes before any testnet run (done 30 November 2026): the fee's dry quote prices mainnet USDC, and the Hyperliquid API base comes from `input_data` (`hl_api`, §3.2 and §3.3). Check: `cargo test`, then live runs on a testnet-shaped input against Hyperliquid testnet and mainnet, and a reproducible rebuild.
1. B1. `outlayer upload` to `test.fastfs.io` [S-WT L1236-1241]; record the URL and SHA-256.
2. B2. Store the testnet stand-in key secret with the `WasmHash` accessor and `Predecessor` condition, if option (A) [S-C L535-582].
3. B3. One `request_execution` from a plain testnet account with a dry-only input. Check: `execution_completed`, the output and the charge [S-C L837-859].
4. B4. Fetch and verify that run's attestation with `outlayer-verify` [D-TV]. Check: it is proven, and `wasm_hash` equals ours.
5. B5. Timeouts: an unreachable host gives `Ok(None)` and the base fee. Check: the charge in `execution_completed`.
6. B6. Measure the real charge, gas and answer size over 10 runs. These set `POKE_MIN_DEPOSIT` and the callback gas.

**C. The vault (`contracts/vault`, a new version)**

1. C1. Refactor `rescue` into `check_rescue` and `send_rescue` with no behaviour change. Check: **all existing unit and sandbox tests pass unedited**.
2. C2. The new init arguments and `get_program`. Check: unit tests.
3. C3. `poke` pre-checks, each with a unit test for its refusal code.
4. C4. `on_health_result`, each branch with a unit test: `Err`, `None`, a wrong user, a stale `observed_at`, `none`, a refused rescue, a sent rescue. It **recomputes health** from the answer's `account_value / maintenance_margin` and refuses `"rescue"` unless that is below the policy trigger (§3.5). Unit tests: **a lying answer** (`decision: "rescue"` and `health: "1.1"`, but numbers that give health above the trigger) is refused with `NOT_BELOW_TRIGGER` and moves nothing. A maintenance margin of 0 and an unparsable number are refused as unknown. Health exactly at the trigger is refused, because the rule is strictly below.
5. C5. A mock OutLayer contract for the sandbox (the way `tests/mock-ft` stands in for USDC) that yields and resumes with a fixed answer. Check: a sandbox test from `poke` to the USDC at the deposit address, the deposits refunded, and the 80 TGas fit (R8).
6. C6. Sandbox: a forged answer that pays someone else, or a reused deposit address, is refused by the v1 rules.
7. C7. The opt-in field `allow_poke` (optional, default `false`) in the vault's `PolicyInput` and `set_policy`. The `packages/shared` side was approved and added on 1 December 2026 (Q1).

**D. TypeScript**

1. D1. `scripts/src/v2-beta.ts`: `check` and `poke` steps, on the same pattern as `v2-alpha.ts`, with tests.
2. D2. Verify page card: the pinned program hash, OutLayer's operator and contract keys (showing R1 live), and the latest poke with its attestation link.

**E. Keyless testnet deploy**

1. E1. Reproducible vault build; a new account; deploy and `new(...)` with the pinned program.
2. E2. Read back the code hash and `get_program`, then delete the vault's only key. Check: zero keys.
3. E3. A user with a reserve and `allow_poke`, and a Hyperliquid testnet position under the trigger (or a trigger set above its health, said plainly).
4. E4. One poke from an unrelated account. Check: the rescue event with `via: "poke"`, the attestation proven with `outlayer-verify`, and refunds to the poker.
5. E5. Write it up in `research/v2/`, with the caveats from §5.

---

## Sources

**OutLayer docs** (read 29 November 2026):
- [D-GS] Getting Started: https://app.outlayer.ai/docs/getting-started
- [D-NI] NEAR Integration: https://app.outlayer.ai/docs/near-integration
- [D-DG] Tutorial: First App (Dev Guide): https://app.outlayer.ai/docs/dev-guide
- [D-WASI] Building OutLayer App: https://app.outlayer.ai/docs/wasi
- [D-PR] Pricing & Limits: https://app.outlayer.ai/docs/pricing
- [D-SEC] Secrets: https://app.outlayer.ai/docs/secrets
- [D-TEE] TEE Attestation: https://app.outlayer.ai/docs/tee-attestation
- [D-TV] Trust & Verification: https://app.outlayer.ai/docs/trust-verification
- [D-NEAR] NEAR docs, OutLayer: https://docs.near.org/primitives/off-chain-compute/outlayer

**OutLayer source**, `fastnear/near-outlayer` at commit `44af6e94406a4fc976fd7daa4b543967e01f0d6f` (`B` = `https://github.com/fastnear/near-outlayer/blob/44af6e94406a4fc976fd7daa4b543967e01f0d6f`):
- [S-C] `B/contract/README.md`, the main contract's API, e.g. `B/contract/README.md#L40-L97`
- [S-PX] `B/wasi-examples/PROXY_CONTRACTS_TUTORIAL.md`, calling OutLayer from a contract
- [S-WT] `B/wasi-examples/WASI_TUTORIAL.md`, targets, HTTP, limits
- [S-WA] `B/WORKER_ATTESTATION.md`, worker keys, per-execution quotes, threat model
- [S-RC] `B/register-contract/README.md`, the register contract
- [S-WK] `B/worker/README.md`, network and WASM fetch
- [S-EX] `B/worker/src/executor/README.md`, sandbox
- `B/wasi-examples/WASM_ENV_VARS.md#L143`: `NEAR_PREDECESSOR_ID` is given to the program

**OutLayer's answers:**
- [O-1] The OutLayer team's written answers to our questions on R1 and R4, received 1 December 2026. Quoted in full in §5.

**Chain reads, 29 November 2026** (view calls only, no transactions):
- [C-1] `outlayer.testnet` `get_config` → `["owner.outlayer.testnet","worker.outlayer.testnet"]`; `is_paused` → `false`; `get_storage_version` → `"14"`; code hash `8ue47yKMjCL9gxi9Zcv1MRdBf18k9jyjrcCVGcweN265`
- [C-2] `outlayer.testnet` `get_governance` → `"dao.outlayer.testnet"`
- [C-3] Access keys. `outlayer.testnet`: 1 key, full access. `worker.outlayer.testnet`: 27 keys, 1 full access, the rest function-call keys to `outlayer.testnet` for `resolve_execution`, `submit_execution_output_and_resolve`, `resume_topup`, `resume_delete_payment_key`. `dao.outlayer.testnet`: 21 keys, 1 full access. The testnet full-access key on all three is `ed25519:4fs2U8sGGkPfLSSCBfVN7HfZCL9pMnKdbuMgeCeETXcE`. Mainnet: `outlayer.near` 1 key, full access; `worker.outlayer.near` 9 keys, 1 full access; both `ed25519:FsjyGtuP4d1LTFAzv1Gm5uBF8P29oZtSG6GAFJrndje7`
- [C-4] `outlayer.testnet` `get_pricing` → `["1000000000000000000000","100000000000000","100000000000000000","100000000000000000"]`; `get_max_limits` → `[500000000000,180,300]`
- [C-5] `outlayer.testnet` `estimate_execution_cost`. With `{max_instructions: 2e9, max_memory_mb: 128, max_execution_seconds: 30}`: no output → `4000200000000000000000`; `input_len` 512 and `output_len` 2048 → `24480200000000000000000`; `output_len` 4096 → `44960200000000000000000`. With 10e9 instructions and 60 s, no output → `7001000000000000000000`

**This repo:**
- [L-vault] [contracts/vault/src/lib.rs](../contracts/vault/src/lib.rs)
- [L-quote-rs] [contracts/vault/src/quote.rs](../contracts/vault/src/quote.rs)
- [L-quote] [contracts/vault/tests/fixtures/quote-real.json](../contracts/vault/tests/fixtures/quote-real.json), 1,235 bytes
- [L-health] [packages/hyperliquid/src/health.ts](../packages/hyperliquid/src/health.ts)
- [L-account] [packages/hyperliquid/src/account.ts](../packages/hyperliquid/src/account.ts)
- [L-keeper] [apps/keeper/src/keeper.ts](../apps/keeper/src/keeper.ts)
- [L-sizing] [apps/keeper/src/sizing.ts](../apps/keeper/src/sizing.ts)
- [L-stand-in] [apps/keeper/src/stand-in-quote.ts](../apps/keeper/src/stand-in-quote.ts)
- [L-intents] [packages/intents/src/oneclick.ts](../packages/intents/src/oneclick.ts)
- [L-tidepool] [research/tidepool/RESULTS.md](../research/tidepool/RESULTS.md)
- [L-v2] [research/v2/RESULTS.md](../research/v2/RESULTS.md)
