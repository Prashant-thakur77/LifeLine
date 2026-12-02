# v2-beta: a stranger's poke, a rescue from a keyless vault (testnet)

On 2 December 2026 the v2-beta vault [`lifeline-v2beta.testnet`](https://testnet.nearblocks.io/address/lifeline-v2beta.testnet) was deployed, set up with a test user, rehearsed once with its key still on, and then locked: its only key was deleted. Then an account with no role in the vault poked it. OutLayer ran the pinned health-check program in an Intel TDX enclave, the program read the user's Hyperliquid testnet health below the trigger and asked for a rescue, and the vault checked that answer and every v1 rule itself before it paid 3 test USDC to the quote's deposit address.

Everything here is NEAR testnet, with test USDC. Mainnet, `vault.lifeline-hq.near` and `keeper.lifeline-hq.near` weren't touched. The design is [docs/v2-design.md](../../docs/v2-design.md); the steps are E1 to E5 of its §6.

## Said plainly

- **The trigger was set above the account's health on purpose.** The user's policy names a public Hyperliquid testnet trader's address, `0xb3fc8b3db5adf8ee65188cef7d67595366cd2654`, not ours. Its cross health read 1.88 to 1.91 that morning across 14 cross positions, and the policy's trigger is 2.5, the highest the vault allows. So the rescue shows the machinery working end to end; it doesn't show an account being saved.
- **Nothing reached Hyperliquid.** 1Click has no testnet. The quote was signed by the team's testnet stand-in for 1Click (B2: an OutLayer secret only this program build can read, only for runs this vault requests), and the test USDC went to a NEAR testnet deposit address that nobody watches.
- **"Anyone can start a rescue; a pinned program in a TEE via OutLayer decides; OutLayer's operator keys are still a trust point."** See the caveats below.

## What's on chain

| | Read back on 2 December 2026 |
| --- | --- |
| Vault | [`lifeline-v2beta.testnet`](https://testnet.nearblocks.io/address/lifeline-v2beta.testnet), a top-level account made for v2-beta |
| Code hash | `7qWz9VGfT9NSgZPD5MT66phUTJog4u8d1V3TWoNCP3aE`: `cargo near build reproducible-wasm` of commit [`468a6b6`](https://github.com/Prashant-thakur77/LifeLine/tree/468a6b6dc4239cb25a5f282ef7cdaa90b40dfe38) (C1 to C7 merged), 315,118 bytes. The commit is in the wasm's NEP-330 metadata |
| Program it pins (`get_program`) | SHA-256 `4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b`, `wasm32-wasip2`, from [FastFS](https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b.wasm); OutLayer `outlayer.testnet`; Hyperliquid testnet API; secrets `lifeline-team.testnet` / `stand-in`; at least 0.03 NEAR per poke |
| Vault's keys | **none**: `view_access_key_list` returns `[]`. Its only key, `ed25519:3K5uvZfyXTsCbb42s2VFQ5Xv5RB6ja32zQzeKhtrbsZb`, was deleted after the rehearsal |
| User | `alice.lifeline-team.testnet`: warn 3.0, trigger 2.5, target 3.0, at most 3 test USDC per rescue and 10 a day, 30 s cooldown, `allow_poke: true`. The keeper it names, `keeper.lifeline-team.testnet`, holds only a key for `rescue` on the v1 testnet vault, so on this vault only a poke can start a rescue |
| After E4 | `get_rescue_count` = **2** (the rehearsal and E4), reserve 4 of the 10 test USDC |

## Every transaction, 2 December 2026 (UTC)

All are final, and none has a failed receipt (checked on testnet's archival node).

| Time | Step | Signed by | Transaction | Result |
| --- | --- | --- | --- | --- |
| 06:07:28 | Create `lifeline-v2beta.testnet` through the testnet faucet, one full-access key | `testnet` | [Ch1JUp8j…](https://testnet.nearblocks.io/txns/Ch1JUp8jniLyHoVoGQbwsutqvsiBtZRhCT72mRqPNqLJ) | 10 test NEAR |
| 06:23:09 | E1: deploy the wasm and call `new_with_program` (`pnpm v2-beta init-args`) | the vault (its own key) | [8T7HP9vy…](https://testnet.nearblocks.io/txns/8T7HP9vywrBbVYpfYYqYtEKycPrVoSqttcosdCzmRWZc) | code hash `7qWz9VGf…P3aE`, 25.0 Tgas |
| 07:44:07 | E3: register the vault with test USDC, mint 10 to the user (`pnpm v2-beta fund`) | alice | [mTocLHME…](https://testnet.nearblocks.io/txns/mTocLHMEjw2wQaSS3ft6fE2XAkpsGA4LZXeManZMPUn) | ok |
| 07:44:11 | E3: `set_policy` with `allow_poke: true` (`pnpm v2-beta policy`) | alice | [B2rGW5KW…](https://testnet.nearblocks.io/txns/B2rGW5KWNPHjrT53xmKeAqDAEWo1m8b58nMNW9fmsv8m) | `policy_set` |
| 07:44:16 | E3: deposit 10 test USDC (`pnpm v2-beta deposit`) | alice | [yyhTEdU5…](https://testnet.nearblocks.io/txns/yyhTEdU5VjXgm1Yn6bXTkP8Lxvd73DjxES5W6jnLyxh) | `deposit`, 10000000 |
| 07:44:34 | **Rehearsal**: one poke while the vault still had its key | `lifeline-runner.testnet` | [8pXp6HiR…](https://testnet.nearblocks.io/txns/8pXp6HiR6vcXT7Td3qLNWCXRvAFQJsLdsvFx5GCzpUhA) | `rescue`, `via: "poke"`, 3 test USDC; OutLayer request 153416 |
| 07:47:01 | E2: delete the vault's only key | the vault (that key) | [AeUWiZ3q…](https://testnet.nearblocks.io/txns/AeUWiZ3qSds2M9uF2ph8mJYJ3BntLfiPiK6cnMBtLyqX) | **no keys left** |
| 07:47:19 | Create a second poker through the faucet | `testnet` | [D9KkC1BF…](https://testnet.nearblocks.io/txns/D9KkC1BFWh6ffLVuSbmVehvtN9pEYzeCqUWdBYauagPa) | `lifeline-e4-poker.testnet` |
| 07:47:28 | **E4: the official poke**, on the keyless vault | `lifeline-e4-poker.testnet` | [F4UdQ8mo…](https://testnet.nearblocks.io/txns/F4UdQ8mov38HrtMKj4ovRYD4arShhHSAkJPMw7Fx4uuk) | `rescue`, `via: "poke"`, 3 test USDC; OutLayer request 153421 |

Before E2, `pnpm v2-beta check` read back the code hash `7qWz9VGf…P3aE`, `get_program` exactly as pinned, and one key. After it, the key list is `[]`.

## E4, step by step

One transaction, 70 s from send to final ([F4UdQ8mo…](https://testnet.nearblocks.io/txns/F4UdQ8mov38HrtMKj4ovRYD4arShhHSAkJPMw7Fx4uuk)):

1. `lifeline-e4-poker.testnet`, made minutes before and with no role in the vault, called `poke({"user": "alice.lifeline-team.testnet"})` with 0.03 NEAR and 300 Tgas. The vault's pre-checks passed, it logged `poke` (nonce 1, `max_amount` 3000000) and asked `outlayer.testnet` to run the pinned program, built from chain state only:

   ```json
   {"v":1,"user":"alice.lifeline-team.testnet","hl_address":"0xb3fc8b3db5adf8ee65188cef7d67595366cd2654","hl_api":"https://api.hyperliquid-testnet.xyz","trigger":"2.5","target":"3","max_amount":"3000000","min_amount":"2000000","origin_asset":"nep141:usdc.lifeline-team.testnet","destination_asset":"1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054","refund_to":"alice.lifeline-team.testnet"}
   ```

2. OutLayer ran it: 7,553,145 instructions, 2,141 ms, a 1,341-byte answer, charged 0.0012141 NEAR. The program read the account twice and answered `rescue`: account value 647.96022, maintenance margin 345.188341, health 1.877120815039347, "under the trigger on both reads", with a 3 test USDC quote to deposit address `96fffb5124abf078401327361a0ac15776eb7f11f6d90b963abcd0e9fd0aae9b`, signed by the stand-in key.
3. The vault's callback took the answer apart itself: right user and address, Hyperliquid's reading time within 60 s of the block, health recomputed from the two numbers (647.96022 / 345.188341 < 2.5), then every v1 rescue rule through `check_rescue`, including the quote's signature against its own `quote_signer`. It paid the deposit address's USDC storage, sent 3 test USDC, and logged `rescue` with `"via":"poke","caller":"lifeline-e4-poker.testnet"`. The transaction's final value is `true`.

The vault's three receipts burnt 3.23, 5.04 and 1.49 Tgas; the whole transaction 23.8 Tgas.

**What the poker paid.** It attached 0.03 NEAR and got 0.0275359 back: 0.0265359 from OutLayer (the unused deposit) and 0.001 from the vault (the held part, less the deposit address's 0.00125 NEAR USDC storage). So the poke cost it 0.0024641 NEAR plus gas: OutLayer's 0.0012141 charge and the storage. The rehearsal cost `lifeline-runner.testnet` 0.0025487 NEAR the same way (OutLayer charged 0.0012987; 7,558,851 instructions, 2,987 ms). Nothing came out of the user's reserve but the rescues.

**USDC at the deposit address.** `ft_balance_of` on `usdc.lifeline-team.testnet` reads 3000000 for both deposit addresses (the rehearsal's `12c3bcc2…b080`, and E4's `96fffb51…ae9b`).

## The TEE run, proven

`outlayer-verify` (built from `out-layer/outlayer-verify` at `90c27d9`) checked E4's run:

```
outlayer-verify tx F4UdQ8mov38HrtMKj4ovRYD4arShhHSAkJPMw7Fx4uuk --network testnet --api https://testnet-api.outlayer.ai

  [ PASS ] Authenticity  is this a genuine Intel TDX quote?
  [ PASS ] Identity      is this code approved on chain?
  [ PASS ] Binding       does the quote cover this execution?
  [ PASS ] Input         do the request bytes match what was attested?
  [ PASS ] Output        do the response bytes match what was attested?
  PROVEN  every check passed: this input produced this output, inside genuine
          Intel TDX hardware, running code approved on chain.

  execution     task 423685 (execute) on testnet, 2026-12-02T07:48:29Z
  wasm sha256   4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b
  commitment    276641c0f653cfe25fb818311233f083a7eeaa0622ac7ac89fe39e065e666153
  enclave       RTMR3 c49fbb67…93a13d6, listed as approved by worker.outlayer.testnet
  collateral    Intel TCB UpToDate
  input→output  cdc7ae4b…2f60 → 32f12ee4…64fc
```

The evidence is in [e4-attestation-bundle.json](e4-attestation-bundle.json): `outlayer-verify bundle research/v2/e4-attestation-bundle.json --offline` gives `PROVEN` with no network. The verify page's card "A stranger's poke, a rescue from a keyless vault" reads the vault's keys and code hash, the transaction, OutLayer's completion event naming the pinned program, the vault's `rescue` event and the deposit address's balance, live from an archival node.

## Caveats (design §5)

- **R1, OutLayer's keys (open).** `outlayer.testnet` and `worker.outlayer.testnet` still have full-access keys. OutLayer's key holder could resolve a request with any output. The verify page shows those keys live. What a false answer could do is bounded by the vault's own rules: a rescue only to the user's own Hyperliquid address, on a quote signed by `quote_signer`, within the per-rescue and daily caps and the cooldown. v2-beta changes who may start a rescue; it doesn't remove a trusted party.
- **R2, governance.** OutLayer's contracts upgrade through its DAO, which also approves worker builds. The vault can't pin OutLayer's code. An interface change would stop pokes, not move money wrongly.
- **R3, liveness.** Pokes depend on OutLayer, FastFS (the one mirror) and Hyperliquid's API being up.
- **R5, a blocked Hyperliquid.** If no worker can reach the API, a poke answers `unknown` or fails, and the poker pays only what OutLayer charged.
- **R9, quote freshness.** The vault takes quotes up to 120 s old. E4's quote was checked within seconds of being signed (OutLayer completed the run at 07:48:32 UTC, and the reading it rests on is from 07:48:30); a slow worker queue would end in a refused rescue and a refund, never a bad payment.
- **R10, griefing.** Anyone can keep a user's one poke slot busy, but only by paying for real runs of the same program, which give the same answer whoever pays.
- **R11, privacy.** The input and answer are public on chain and in OutLayer's events. They hold nothing that isn't already public.
- **Testnet stand-ins.** The quote key is the team's, not 1Click's, and the USDC is a test token. On mainnet the vault would hold 1Click's key and real USDC, and the program would ask 1Click for a real live quote; that path ran in mainnet mode in B3 to B6 (no rescue), and the money path itself ran on mainnet on 14 November (research/mainnet/RESULTS.md).

## Check it yourself

```sh
pnpm v2-beta check                                         # code hash, get_program, keys (0), policy, reserve
outlayer-verify bundle research/v2/e4-attestation-bundle.json --offline
outlayer-verify tx F4UdQ8mov38HrtMKj4ovRYD4arShhHSAkJPMw7Fx4uuk --network testnet --api https://testnet-api.outlayer.ai
cd contracts/vault && git checkout 468a6b6 && cargo near build reproducible-wasm   # gives code hash 7qWz9VGf…P3aE
```

Or open https://lifeline.prashantthakur.dev/verify.
