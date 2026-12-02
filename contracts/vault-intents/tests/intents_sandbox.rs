//! v3 on a local NEAR sandbox node, against the real intents verifier: the exact bytes mainnet
//! `intents.near` runs (v0.4.5), fetched by scripts/intents-wasm.mjs and passed in as
//! INTENTS_WASM (docs/v3-intents.md §5). Deposits both ways, withdrawals both ways, a rescue
//! paid inside the verifier, every v1 refusal again on this path, and a poke through the mock
//! OutLayer (../vault/tests/mock-outlayer). The verifier is MIT-licensed by NEAR Foundation;
//! its notice is in THIRD_PARTY_NOTICES at the repo root.

use ed25519_dalek::{Signer, SigningKey};
use near_sdk::bs58;
use near_workspaces::network::Sandbox;
use near_workspaces::result::ExecutionFinalResult;
use near_workspaces::types::{Gas, NearToken};
use near_workspaces::{Account, Contract, Worker};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::OnceCell;

const USDC_1: u128 = 1_000_000;
const NEAR_1: u128 = 1_000_000_000_000_000_000_000_000;
const HL: &str = "0xabcdef0123456789abcdef0123456789abcdef01";
const OTHER_HL: &str = "0x9999999999999999999999999999999999999999";
const PERPS_USDC: &str = "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054";
const SHA: &str = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b";
const POKE_DEPOSIT: NearToken = NearToken::from_millinear(50);
const FEE: u128 = 31_530_000;
const ONE: NearToken = NearToken::from_yoctonear(1);
const INTENTS_SHA256: &str = "a1afab98916d9f213746544dcf8e4e6bdb22c0be6bc5dfbd8ea8814c9922b547";

static VAULT_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static TOKEN_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static OUTLAYER_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static NEXT: AtomicU64 = AtomicU64::new(1);

async fn wasm(cell: &'static OnceCell<Vec<u8>>, path: &'static str) -> &'static [u8] {
    cell.get_or_init(|| async move { near_workspaces::compile_project(path).await.expect("builds") }).await
}

/// The real verifier's bytes, refused unless they are mainnet's.
fn intents_wasm() -> Vec<u8> {
    let path = std::env::var("INTENTS_WASM").expect("set INTENTS_WASM to the output of `node scripts/intents-wasm.mjs` (pnpm test does this)");
    let bytes = std::fs::read(&path).expect("INTENTS_WASM can be read");
    assert_eq!(format!("{:x}", Sha256::digest(&bytes)), INTENTS_SHA256, "INTENTS_WASM isn't mainnet intents.near's code");
    bytes
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn public_key(key: &SigningKey) -> String {
    format!("ed25519:{}", bs58::encode(key.verifying_key().to_bytes()).into_string())
}

fn sign_with(key: &SigningKey, payload: &str) -> String {
    let message = bs58::encode(Sha256::digest(payload.as_bytes())).into_string();
    format!("ed25519:{}", bs58::encode(key.sign(message.as_bytes()).to_bytes()).into_string())
}

fn sign(payload: &str) -> String {
    sign_with(&signer(), payload)
}

/// A fresh 64-hex implicit account, the shape of 1Click's INTENTS deposit addresses.
fn fresh_address() -> String {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", Sha256::digest(format!("intents-{n}-{nanos}")))
}

fn iso(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let rest = ms % 86_400_000;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z", rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60, rest % 1000)
}

/// Every failure's text in a transaction, to match a refusal code against.
fn failure_text(result: &ExecutionFinalResult) -> String {
    let mut text = format!("{:?}", result.clone().into_result().err());
    for outcome in result.receipt_failures() {
        text.push_str(&format!("{:?}", outcome));
    }
    text
}

struct Setup {
    worker: Worker<Sandbox>,
    intents: Contract,
    vault: Contract,
    usdc: Contract,
    wnear: Contract,
    outlayer: Contract,
    alice: Account,
    bob: Account,
    keeper: Account,
    poker: Account,
}

impl Setup {
    /// The real verifier; the v3 vault holding USDC and wNEAR in it; Alice with 100 USDC and
    /// 10 wNEAR in her intents account and a policy (keeper, pokes on, both assets).
    async fn new() -> anyhow::Result<Self> {
        let worker = near_workspaces::sandbox().await?;
        let usdc = worker.dev_deploy(wasm(&TOKEN_WASM, "../vault/tests/mock-ft").await).await?;
        usdc.call("new").transact().await?.into_result()?;
        let wnear = worker.dev_deploy(wasm(&TOKEN_WASM, "../vault/tests/mock-ft").await).await?;
        wnear.call("new").transact().await?.into_result()?;
        let outlayer = worker.dev_deploy(wasm(&OUTLAYER_WASM, "../vault/tests/mock-outlayer").await).await?;
        outlayer.call("new").transact().await?.into_result()?;

        let intents = worker.dev_deploy(&intents_wasm()).await?;
        intents
            .call("new")
            .args_json(json!({ "config": { "wnear_id": wnear.id(), "fees": { "fee": 0, "fee_collector": intents.id() }, "roles": {} } }))
            .gas(Gas::from_tgas(100))
            .transact()
            .await?
            .into_result()?;

        let vault = worker.dev_deploy(wasm(&VAULT_WASM, "./").await).await?;
        let setup = json!({
            "outlayer": outlayer.id(),
            "program": { "sha256": SHA, "build_target": "wasm32-wasip2", "urls": [format!("https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/{SHA}.wasm")] },
            "limits": { "max_instructions": 2_000_000_000u64, "max_memory_mb": 128, "max_execution_seconds": 30 },
            "hl_api": "https://api.hyperliquid-testnet.xyz",
            "secrets_ref": { "account_id": "lifeline-team.testnet", "profile": "stand-in" },
            "poke_min_deposit": POKE_DEPOSIT.as_yoctonear().to_string(),
        });
        let assets = [format!("nep141:{}", usdc.id()), format!("nep141:{}", wnear.id())];
        vault
            .call("new")
            .args_json(json!({ "intents": intents.id(), "assets": assets, "quote_signer": public_key(&signer()), "setup": setup }))
            .transact()
            .await?
            .into_result()?;

        let alice = worker.dev_create_account().await?;
        let bob = worker.dev_create_account().await?;
        let keeper = worker.dev_create_account().await?;
        let poker = worker.dev_create_account().await?;
        // The tokens register the verifier, the vault and the users.
        for token in [&usdc, &wnear] {
            for id in [intents.id(), vault.id(), bob.id()] {
                token.call("mint").args_json(json!({ "account_id": id, "amount": "0" })).transact().await?.into_result()?;
            }
        }
        usdc.call("mint").args_json(json!({ "account_id": alice.id(), "amount": (200 * USDC_1).to_string() })).transact().await?.into_result()?;
        wnear.call("mint").args_json(json!({ "account_id": alice.id(), "amount": (10 * NEAR_1).to_string() })).transact().await?.into_result()?;

        let s = Self { worker, intents, vault, usdc, wnear, outlayer, alice, bob, keeper, poker };
        // Into Alice's own intents account, as a wallet does.
        s.to_intents(&s.usdc, 100 * USDC_1).await?;
        s.to_intents(&s.wnear, 10 * NEAR_1).await?;
        s.set_policy(json!({})).await?;
        Ok(s)
    }

    fn usdc_asset(&self) -> String {
        format!("nep141:{}", self.usdc.id())
    }

    fn wnear_asset(&self) -> String {
        format!("nep141:{}", self.wnear.id())
    }

    async fn to_intents(&self, token: &Contract, amount: u128) -> anyhow::Result<()> {
        self.alice
            .call(token.id(), "ft_transfer_call")
            .args_json(json!({ "receiver_id": self.intents.id(), "amount": amount.to_string(), "msg": "" }))
            .deposit(ONE)
            .gas(Gas::from_tgas(100))
            .transact()
            .await?
            .into_result()?;
        Ok(())
    }

    /// Alice's policy with `changes` on top: 25 USD a rescue, 50 a day, 30 s cooldown.
    async fn set_policy(&self, changes: Value) -> anyhow::Result<()> {
        let mut policy = json!({
            "hl_address": HL, "keeper": self.keeper.id(), "warn": 1.8, "trigger": 1.5, "target": 2.0,
            "max_per_rescue": (25 * USDC_1).to_string(), "max_per_day": (50 * USDC_1).to_string(), "cooldown_sec": 30,
            "allow_poke": true, "rescue_assets": [self.usdc_asset(), self.wnear_asset()],
        });
        for (key, value) in changes.as_object().unwrap() {
            policy[key] = value.clone();
        }
        let registered = !self.vault.view("get_policy").args_json(json!({ "user": self.alice.id() })).await?.json::<Value>()?.is_null();
        let deposit = if registered { ONE } else { NearToken::from_millinear(50) };
        self.alice.call(self.vault.id(), "set_policy").args_json(json!({ "policy": policy })).deposit(deposit).transact().await?.into_result()?;
        Ok(())
    }

    /// Alice moves `amount` of `asset` from her intents account into the vault: `mt_transfer_call`.
    async fn deposit(&self, from: &Account, asset: &str, amount: u128) -> anyhow::Result<ExecutionFinalResult> {
        Ok(from
            .call(self.intents.id(), "mt_transfer_call")
            .args_json(json!({ "receiver_id": self.vault.id(), "token_id": asset, "amount": amount.to_string(), "msg": "" }))
            .deposit(ONE)
            .gas(Gas::from_tgas(150))
            .transact()
            .await?)
    }

    async fn mt_balance(&self, account: impl AsRef<str>, asset: &str) -> anyhow::Result<u128> {
        let balance: String = self.intents.view("mt_balance_of").args_json(json!({ "account_id": account.as_ref(), "token_id": asset })).await?.json()?;
        Ok(balance.parse()?)
    }

    async fn ft_balance(&self, token: &Contract, account: impl AsRef<str>) -> anyhow::Result<u128> {
        let balance: String = token.view("ft_balance_of").args_json(json!({ "account_id": account.as_ref() })).await?.json()?;
        Ok(balance.parse()?)
    }

    async fn reserve(&self, asset: &str) -> anyhow::Result<u128> {
        let reserve: Value = self.vault.view("get_reserve").args_json(json!({ "user": self.alice.id() })).await?.json()?;
        Ok(reserve[asset].as_str().unwrap_or("0").parse()?)
    }

    async fn total(&self, asset: &str) -> anyhow::Result<u128> {
        let totals: Value = self.vault.view("get_totals").await?.json()?;
        Ok(totals[asset].as_str().unwrap_or("0").parse()?)
    }

    async fn now_ms(&self) -> anyhow::Result<u64> {
        Ok(self.worker.view_block().await?.timestamp() / 1_000_000)
    }

    /// Fast-forwards until the block clock has moved `seconds`.
    async fn wait_secs(&self, seconds: u64) -> anyhow::Result<()> {
        let start = self.now_ms().await?;
        while self.now_ms().await? < start + seconds * 1000 {
            self.worker.fast_forward(50).await?;
        }
        Ok(())
    }

    /// What 1Click would sign for Alice: an INTENTS deposit of `amount` of `asset` delivering `out`.
    async fn quote(&self, asset: &str, amount: u128, out: u128, deposit: &str) -> anyhow::Result<Value> {
        let now = self.now_ms().await?;
        // What goes in, in dollars, as 1Click states it: the delivered amount plus the flat fee
        // and 1 bp, which is what an honest quote loses.
        let value = (out + FEE) * 10_001 / 10_000;
        Ok(json!({
            "amount": amount.to_string(), "amountIn": amount.to_string(), "amountOut": out.to_string(),
            "amountInUsd": format!("{}.{:06}000000", value / 100_000_000, value / 100 % 1_000_000),
            "minAmountOut": (out - out / 100).to_string(), "withdrawFee": FEE.to_string(), "depositAddress": deposit,
            "depositType": "INTENTS", "destinationAsset": PERPS_USDC, "dry": false,
            "originAsset": asset, "recipient": HL, "recipientType": "DESTINATION_CHAIN",
            "refundTo": self.alice.id(), "refundType": "INTENTS", "slippageTolerance": 100, "swapType": "EXACT_INPUT",
            "timestamp": iso(now - 2_000),
        }))
    }

    fn usdc_out(amount: u128) -> u128 {
        amount * 100 - FEE - amount / 100
    }

    /// The keeper's `rescue` with exactly this quote text and signature.
    async fn rescue_with(&self, asset: &str, amount: u128, deposit: &str, recipient: &str, quote: &str, signature: &str) -> anyhow::Result<ExecutionFinalResult> {
        Ok(self
            .keeper
            .call(self.vault.id(), "rescue")
            .args_json(json!({
                "user": self.alice.id(), "asset": asset, "amount": amount.to_string(), "deposit_address": deposit,
                "recipient": recipient, "quote_id": format!("q-{}", &deposit[..8]), "quote": quote, "signature": signature,
            }))
            .gas(Gas::from_tgas(100))
            .transact()
            .await?)
    }

    /// An honest USDC rescue of `amount` to a fresh deposit address.
    async fn rescue_usdc(&self, amount: u128) -> anyhow::Result<(ExecutionFinalResult, String)> {
        let deposit = fresh_address();
        let quote = self.quote(&self.usdc_asset(), amount, Self::usdc_out(amount), &deposit).await?.to_string();
        Ok((self.rescue_with(&self.usdc_asset(), amount, &deposit, HL, &quote, &sign(&quote)).await?, deposit))
    }
}

#[tokio::test]
async fn deposits_by_mt_transfer_call_and_from_a_plain_wallet_land_in_the_vaults_intents_balance() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    let result = s.deposit(&s.alice, &usdc, 30 * USDC_1).await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    assert_eq!(s.reserve(&usdc).await?, 30 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 30 * USDC_1);
    assert_eq!(s.mt_balance(s.alice.id(), &usdc).await?, 70 * USDC_1);

    // From a plain NEP-141 wallet: the vault forwards it into its intents balance.
    s.alice
        .call(s.usdc.id(), "ft_transfer_call")
        .args_json(json!({ "receiver_id": s.vault.id(), "amount": (20 * USDC_1).to_string(), "msg": "" }))
        .deposit(ONE)
        .gas(Gas::from_tgas(300))
        .transact()
        .await?
        .into_result()?;
    assert_eq!(s.reserve(&usdc).await?, 50 * USDC_1);
    assert_eq!(s.total(&usdc).await?, 50 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 50 * USDC_1);
    assert_eq!(s.ft_balance(&s.usdc, s.vault.id()).await?, 0, "nothing stays outside the verifier");
    assert_eq!(s.ft_balance(&s.usdc, s.alice.id()).await?, 80 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_deposit_from_someone_without_a_policy_or_of_an_unlisted_token_goes_back() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    // Bob has no policy: the verifier refunds his intents account.
    s.usdc.call("mint").args_json(json!({ "account_id": s.bob.id(), "amount": (5 * USDC_1).to_string() })).transact().await?.into_result()?;
    s.bob
        .call(s.usdc.id(), "ft_transfer_call")
        .args_json(json!({ "receiver_id": s.intents.id(), "amount": (5 * USDC_1).to_string(), "msg": "" }))
        .deposit(ONE)
        .gas(Gas::from_tgas(100))
        .transact()
        .await?
        .into_result()?;
    let result = s.deposit(&s.bob, &usdc, 5 * USDC_1).await?;
    assert!(result.is_success(), "the transfer itself succeeds and is refunded: {}", failure_text(&result));
    assert_eq!(s.mt_balance(s.bob.id(), &usdc).await?, 5 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 0);
    assert_eq!(s.total(&usdc).await?, 0);
    let bob: Value = s.vault.view("get_reserve").args_json(json!({ "user": s.bob.id() })).await?.json()?;
    assert_eq!(bob[&usdc], "0");

    // An unlisted token: a third mock deposited into Alice's intents account, sent to the vault.
    let other = s.worker.dev_deploy(wasm(&TOKEN_WASM, "../vault/tests/mock-ft").await).await?;
    other.call("new").transact().await?.into_result()?;
    other.call("mint").args_json(json!({ "account_id": s.intents.id(), "amount": "0" })).transact().await?.into_result()?;
    other.call("mint").args_json(json!({ "account_id": s.alice.id(), "amount": "1000" })).transact().await?.into_result()?;
    s.to_intents(&other, 1000).await?;
    let other_asset = format!("nep141:{}", other.id());
    let _ = s.deposit(&s.alice, &other_asset, 1000).await?;
    assert_eq!(s.mt_balance(s.alice.id(), &other_asset).await?, 1000);
    assert_eq!(s.mt_balance(s.vault.id(), &other_asset).await?, 0);
    Ok(())
}

#[tokio::test]
async fn withdrawals_go_back_to_the_users_intents_account_or_near_account() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    s.alice
        .call(s.vault.id(), "withdraw")
        .args_json(json!({ "asset": usdc, "amount": (10 * USDC_1).to_string() }))
        .deposit(ONE)
        .gas(Gas::from_tgas(100))
        .transact()
        .await?
        .into_result()?;
    assert_eq!(s.mt_balance(s.alice.id(), &usdc).await?, 80 * USDC_1);
    s.alice
        .call(s.vault.id(), "withdraw")
        .args_json(json!({ "asset": usdc, "amount": (5 * USDC_1).to_string(), "to_near": true }))
        .deposit(ONE)
        .gas(Gas::from_tgas(150))
        .transact()
        .await?
        .into_result()?;
    assert_eq!(s.ft_balance(&s.usdc, s.alice.id()).await?, 105 * USDC_1);
    assert_eq!(s.reserve(&usdc).await?, 15 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 15 * USDC_1);
    assert_eq!(s.total(&usdc).await?, 15 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_rescue_is_paid_inside_intents_to_the_deposit_address() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    let (result, deposit) = s.rescue_usdc(3 * USDC_1).await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    assert!(result.json::<bool>()?);
    assert_eq!(s.mt_balance(deposit.as_str(), &usdc).await?, 3 * USDC_1, "the deposit address holds it inside the verifier");
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 27 * USDC_1);
    assert_eq!(s.reserve(&usdc).await?, 27 * USDC_1);
    let rescues: Value = s.vault.view("get_rescues").args_json(json!({ "user": s.alice.id() })).await?.json()?;
    assert_eq!(rescues[0]["refunded"], false);
    assert_eq!(rescues[0]["deposit_address"], deposit);
    Ok(())
}

#[tokio::test]
async fn a_wnear_rescue_is_paid_inside_intents_and_counted_in_dollars() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let wnear = s.wnear_asset();
    s.deposit(&s.alice, &wnear, 10 * NEAR_1).await?.into_result()?;
    // 2 wNEAR at 3.10: 620000000 in 8 decimals, less the fee.
    let deposit = fresh_address();
    let quote = s.quote(&wnear, 2 * NEAR_1, 620_000_000 - FEE, &deposit).await?.to_string();
    let result = s.rescue_with(&wnear, 2 * NEAR_1, &deposit, HL, &quote, &sign(&quote)).await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    assert_eq!(s.mt_balance(deposit.as_str(), &wnear).await?, 2 * NEAR_1);
    let rescues: Value = s.vault.view("get_rescues").args_json(json!({ "user": s.alice.id() })).await?.json()?;
    // The signed dollar value sent, 6.200620 (an honest quote's out + fee + 1 bp), not the 6.20 delivered.
    assert_eq!(rescues[0]["usd_value"], "6200620");
    // 9 wNEAR at the same 3.10 is about 27.9 USD: over the 25 USD cap, whatever its count in wNEAR.
    let deposit = fresh_address();
    let quote = s.quote(&wnear, 9 * NEAR_1, 2_790_000_000 - FEE, &deposit).await?.to_string();
    let result = s.rescue_with(&wnear, 9 * NEAR_1, &deposit, HL, &quote, &sign(&quote)).await?;
    assert!(failure_text(&result).contains("OVER_PER_RESCUE"), "{}", failure_text(&result));
    assert_eq!(s.mt_balance(s.vault.id(), &wnear).await?, 8 * NEAR_1);
    Ok(())
}

#[tokio::test]
async fn every_v1_refusal_holds_on_the_intents_path_and_moves_nothing() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    let refused = |result: &ExecutionFinalResult, code: &str| {
        let text = failure_text(result);
        assert!(!result.is_success() && text.contains(code), "expected {code}: {text}");
    };

    // A recipient that isn't Alice's Hyperliquid address (the quote signed for it, too).
    let deposit = fresh_address();
    let mut q = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?;
    q["recipient"] = json!(OTHER_HL);
    let text = q.to_string();
    refused(&s.rescue_with(&usdc, 3 * USDC_1, &deposit, OTHER_HL, &text, &sign(&text)).await?, "RECIPIENT_MISMATCH");

    // Over the cap per rescue.
    refused(&s.rescue_usdc(26 * USDC_1).await?.0, "OVER_PER_RESCUE");

    // A rewritten quote: signed for one deposit address, then pointed at another.
    let deposit = fresh_address();
    let honest = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    let signature = sign(&honest);
    let theirs = fresh_address();
    let rewritten = honest.replace(&deposit, &theirs);
    refused(&s.rescue_with(&usdc, 3 * USDC_1, &theirs, HL, &rewritten, &signature).await?, "didn't sign this quote");

    // A disallowed origin asset: a quote for an asset the vault doesn't hold.
    let deposit = fresh_address();
    let evil = "nep141:evil.test.near";
    let text = s.quote(evil, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    refused(&s.rescue_with(evil, 3 * USDC_1, &deposit, HL, &text, &sign(&text)).await?, "UNKNOWN_ASSET");

    // An ORIGIN_CHAIN quote (v2-beta's shape) isn't an intents deposit.
    let deposit = fresh_address();
    let mut q = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?;
    q["depositType"] = json!("ORIGIN_CHAIN");
    let text = q.to_string();
    refused(&s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &sign(&text)).await?, "inside NEAR Intents");

    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 30 * USDC_1, "nothing has moved");
    assert_eq!(s.reserve(&usdc).await?, 30 * USDC_1);

    // A reused deposit address: one honest rescue, then the same quote again after the cooldown.
    let deposit = fresh_address();
    let text = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    let signature = sign(&text);
    assert!(s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &signature).await?.is_success());
    s.worker.fast_forward(40).await?;
    refused(&s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &signature).await?, "DEPOSIT_REUSED");

    // A replayed quote to a new address it doesn't name.
    let other = fresh_address();
    refused(&s.rescue_with(&usdc, 3 * USDC_1, &other, HL, &text, &signature).await?, "deposit address isn't the one");

    // An asset Alice's policy doesn't let a rescue spend.
    s.set_policy(json!({ "rescue_assets": [usdc] })).await?;
    let wnear = s.wnear_asset();
    s.deposit(&s.alice, &wnear, NEAR_1).await?.into_result()?;
    let deposit = fresh_address();
    let text = s.quote(&wnear, NEAR_1, 310_000_000 - FEE, &deposit).await?.to_string();
    refused(&s.rescue_with(&wnear, NEAR_1, &deposit, HL, &text, &sign(&text)).await?, "ASSET_NOT_ALLOWED");

    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 27 * USDC_1, "only the one honest rescue moved money");
    assert_eq!(s.mt_balance(s.vault.id(), &wnear).await?, NEAR_1);
    Ok(())
}

#[tokio::test]
async fn a_replayed_quote_goes_stale() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    let deposit = fresh_address();
    let text = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    // Until the block clock has moved past two minutes.
    let start = s.now_ms().await?;
    while s.now_ms().await? < start + 130_000 {
        s.worker.fast_forward(200).await?;
    }
    let result = s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &sign(&text)).await?;
    assert!(failure_text(&result).contains("more than 2 minutes old"), "{}", failure_text(&result));
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 30 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_transfer_the_verifier_refuses_is_credited_back() -> anyhow::Result<()> {
    // A quote whose deposit address is the vault itself: the verifier refuses a transfer to its sender.
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    let deposit = s.vault.id().to_string();
    let text = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    let result = s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &sign(&text)).await?;
    assert!(!result.json::<bool>()?, "the rescue resolves to false");
    assert_eq!(s.reserve(&usdc).await?, 30 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 30 * USDC_1);
    let rescues: Value = s.vault.view("get_rescues").args_json(json!({ "user": s.alice.id() })).await?.json()?;
    assert_eq!(rescues[0]["refunded"], true);
    Ok(())
}

#[tokio::test]
async fn a_poke_ends_in_a_rescue_paid_from_the_intents_balance() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    let now = s.now_ms().await?;
    let deposit = fresh_address();
    let quote = s.quote(&usdc, 25 * USDC_1, Setup::usdc_out(25 * USDC_1), &deposit).await?.to_string();
    // 100 / 80 is 1.25, under the 1.5 trigger; reaching 2.0 needs 60 USD, so 25 (the cap) is full size.
    let answer = json!({
        "v": 1, "user": s.alice.id(), "hl_address": HL, "observed_at_ms": now - 1_000,
        "account_value": "100", "maintenance_margin": "80", "health": "1.25", "decision": "rescue", "reason": "under the trigger on both reads",
        "rescue": { "token": s.usdc.id(), "amount": (25 * USDC_1).to_string(), "deposit_address": deposit, "recipient": HL,
            "quote_id": format!("stand-in-{}", &deposit[..16]), "quote": quote, "signature": sign(&quote) },
    });
    s.outlayer.call("set_answer").args_json(json!({ "answer": answer.to_string(), "refuse": false })).transact().await?.into_result()?;
    let vault_before = s.vault.as_account().view_account().await?.balance.as_yoctonear();
    let result = s
        .poker
        .call(s.vault.id(), "poke")
        .args_json(json!({ "user": s.alice.id() }))
        .deposit(POKE_DEPOSIT)
        .gas(Gas::from_tgas(300))
        .transact()
        .await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    let input: Value = serde_json::from_str(&s.outlayer.view("get_last_request").await?.json::<String>()?)?;
    let program_input: Value = serde_json::from_str(input["input_data"].as_str().unwrap())?;
    assert_eq!(program_input["deposit_type"], "INTENTS");
    assert_eq!(program_input["origin_asset"], usdc);
    let logs = result.logs().join("\n");
    assert!(logs.contains("\"via\":\"poke\""), "{logs}");
    assert_eq!(s.mt_balance(deposit.as_str(), &usdc).await?, 25 * USDC_1, "paid inside the verifier");
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 5 * USDC_1);
    // Of the poker's NEAR the vault keeps 0.002, for the rescue record and the paid deposit
    // address it stored (less the 1 yoctoNEAR mt_transfer takes); the mock OutLayer refunded the rest.
    let vault_after = s.vault.as_account().view_account().await?.balance.as_yoctonear();
    let kept = vault_after.saturating_sub(vault_before);
    assert!(kept.abs_diff(NearToken::from_millinear(2).as_yoctonear()) < NearToken::from_micronear(100).as_yoctonear(), "the vault kept {kept}");
    assert!(logs.contains(&format!("\"caller\":\"{}\"", s.poker.id())), "{logs}");
    Ok(())
}

#[tokio::test]
async fn the_rest_of_the_v1_refusals_and_the_totals_hold_against_the_real_verifier() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    let refused = |result: &ExecutionFinalResult, code: &str| {
        let text = failure_text(result);
        assert!(!result.is_success() && text.contains(code), "expected {code}: {text}");
    };
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;

    // Someone other than Alice's keeper.
    let deposit = fresh_address();
    let text = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    let result = s
        .poker
        .call(s.vault.id(), "rescue")
        .args_json(json!({ "user": s.alice.id(), "asset": usdc, "amount": (3 * USDC_1).to_string(), "deposit_address": deposit,
            "recipient": HL, "quote_id": "q-k", "quote": text, "signature": sign(&text) }))
        .gas(Gas::from_tgas(100))
        .transact()
        .await?;
    refused(&result, "NOT_KEEPER");
    // A user with no policy.
    let result = s
        .keeper
        .call(s.vault.id(), "rescue")
        .args_json(json!({ "user": s.bob.id(), "asset": usdc, "amount": (3 * USDC_1).to_string(), "deposit_address": deposit,
            "recipient": HL, "quote_id": "q-n", "quote": text, "signature": sign(&text) }))
        .gas(Gas::from_tgas(100))
        .transact()
        .await?;
    refused(&result, "NO_POLICY");
    // Paused, then unpaused.
    s.alice.call(s.vault.id(), "pause").transact().await?.into_result()?;
    refused(&s.rescue_usdc(3 * USDC_1).await?.0, "PAUSED");
    s.alice.call(s.vault.id(), "unpause").deposit(ONE).transact().await?.into_result()?;

    // One rescue, then the cooldown, the daily cap and the reserve, with the totals following.
    let (result, _) = s.rescue_usdc(20 * USDC_1).await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    assert_eq!(s.total(&usdc).await?, 10 * USDC_1);
    refused(&s.rescue_usdc(3 * USDC_1).await?.0, "COOLDOWN");
    s.wait_secs(35).await?;
    s.set_policy(json!({ "max_per_day": (22 * USDC_1).to_string(), "max_per_rescue": (20 * USDC_1).to_string() })).await?;
    refused(&s.rescue_usdc(3 * USDC_1).await?.0, "OVER_DAILY");
    s.set_policy(json!({})).await?;
    refused(&s.rescue_usdc(11 * USDC_1).await?.0, "INSUFFICIENT_RESERVE");
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 10 * USDC_1);
    assert_eq!(s.total(&usdc).await?, s.mt_balance(s.vault.id(), &usdc).await?);
    Ok(())
}

#[tokio::test]
async fn a_refunded_rescue_and_a_bounced_withdrawal_leave_the_totals_equal_to_the_balance() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let usdc = s.usdc_asset();
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    // A transfer the verifier refuses (to the vault itself) is credited back, totals included.
    let deposit = s.vault.id().to_string();
    let text = s.quote(&usdc, 3 * USDC_1, Setup::usdc_out(3 * USDC_1), &deposit).await?.to_string();
    assert!(!s.rescue_with(&usdc, 3 * USDC_1, &deposit, HL, &text, &sign(&text)).await?.json::<bool>()?);
    assert_eq!(s.total(&usdc).await?, 30 * USDC_1);

    // Carol isn't registered with the token: a withdrawal to her NEAR account bounces in the
    // verifier's ft_withdraw, which keeps the tokens, and the vault credits her back.
    let carol = s.worker.dev_create_account().await?;
    s.alice
        .call(s.usdc.id(), "ft_transfer_call")
        .args_json(json!({ "receiver_id": s.intents.id(), "amount": (4 * USDC_1).to_string(), "msg": carol.id() }))
        .deposit(ONE)
        .gas(Gas::from_tgas(100))
        .transact()
        .await?
        .into_result()?;
    let policy = json!({ "hl_address": HL, "keeper": s.keeper.id(), "warn": 1.8, "trigger": 1.5, "target": 2.0,
        "max_per_rescue": "25000000", "max_per_day": "50000000", "cooldown_sec": 30 });
    carol.call(s.vault.id(), "set_policy").args_json(json!({ "policy": policy })).deposit(NearToken::from_millinear(50)).transact().await?.into_result()?;
    s.deposit(&carol, &usdc, 4 * USDC_1).await?.into_result()?;
    let result = carol
        .call(s.vault.id(), "withdraw")
        .args_json(json!({ "asset": usdc, "amount": (4 * USDC_1).to_string(), "to_near": true }))
        .deposit(ONE)
        .gas(Gas::from_tgas(150))
        .transact()
        .await?;
    assert!(result.logs().join("\n").contains("withdraw_refunded"));
    assert_eq!(result.json::<String>()?, "0", "nothing arrived");
    let reserve: Value = s.vault.view("get_reserve").args_json(json!({ "user": carol.id() })).await?.json()?;
    assert_eq!(reserve[&usdc], "4000000");
    assert_eq!(s.ft_balance(&s.usdc, carol.id()).await?, 0);
    assert_eq!(s.total(&usdc).await?, 34 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 34 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_keeper_cant_skim_an_app_fee_from_wnear_on_the_real_verifier() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let wnear = s.wnear_asset();
    s.deposit(&s.alice, &wnear, 10 * NEAR_1).await?.into_result()?;
    // 8 wNEAR at 3.10 (24.80 USD) with 500 bps taken out of amountOut, the dollar value unchanged.
    let deposit = fresh_address();
    let mut q = s.quote(&wnear, 8 * NEAR_1, 2_480_000_000 - FEE, &deposit).await?;
    let skimmed: u128 = (2_480_000_000 - FEE) * 95 / 100;
    q["amountOut"] = json!(skimmed.to_string());
    q["minAmountOut"] = json!((skimmed - skimmed / 100).to_string());
    let text = q.to_string();
    let result = s.rescue_with(&wnear, 8 * NEAR_1, &deposit, HL, &text, &sign(&text)).await?;
    assert!(failure_text(&result).contains("too little for the dollar value sent"), "{}", failure_text(&result));
    assert_eq!(s.mt_balance(s.vault.id(), &wnear).await?, 10 * NEAR_1);
    Ok(())
}

#[tokio::test]
async fn a_wnear_poke_is_paid_inside_intents_and_the_vault_keeps_only_the_records_storage() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let wnear = s.wnear_asset();
    s.deposit(&s.alice, &wnear, 10 * NEAR_1).await?.into_result()?;
    s.set_policy(json!({ "rescue_assets": [wnear] })).await?;
    let now = s.now_ms().await?;
    let deposit = fresh_address();
    // 8 wNEAR at 3.10 is 24.80 USD of the 25 allowed: full size. The program's quote carries no amountInUsd.
    let mut q = s.quote(&wnear, 8 * NEAR_1, 2_480_000_000 - FEE, &deposit).await?;
    q.as_object_mut().unwrap().remove("amountInUsd");
    let quote = q.to_string();
    let answer = json!({
        "v": 1, "user": s.alice.id(), "hl_address": HL, "observed_at_ms": now - 1_000,
        "account_value": "100", "maintenance_margin": "80", "health": "1.25", "decision": "rescue", "reason": "under the trigger on both reads",
        "rescue": { "token": s.wnear.id(), "amount": (8 * NEAR_1).to_string(), "deposit_address": deposit, "recipient": HL,
            "quote_id": format!("stand-in-{}", &deposit[..16]), "quote": quote, "signature": sign(&quote) },
    });
    s.outlayer.call("set_answer").args_json(json!({ "answer": answer.to_string(), "refuse": false })).transact().await?.into_result()?;
    let vault_before = s.vault.as_account().view_account().await?.balance.as_yoctonear();
    let result = s.poker.call(s.vault.id(), "poke").args_json(json!({ "user": s.alice.id() })).deposit(POKE_DEPOSIT).gas(Gas::from_tgas(300)).transact().await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    let input: Value = serde_json::from_str(&s.outlayer.view("get_last_request").await?.json::<String>()?)?;
    let program_input: Value = serde_json::from_str(input["input_data"].as_str().unwrap())?;
    assert_eq!((program_input["origin_asset"].as_str(), program_input["max_usd"].as_str()), (Some(wnear.as_str()), Some("25000000")));
    assert_eq!(s.mt_balance(deposit.as_str(), &wnear).await?, 8 * NEAR_1);
    assert_eq!(s.total(&wnear).await?, 2 * NEAR_1);
    // The vault keeps 0.002 NEAR of the poke for the records it wrote.
    let kept = s.vault.as_account().view_account().await?.balance.as_yoctonear().saturating_sub(vault_before);
    assert!(kept.abs_diff(NearToken::from_millinear(2).as_yoctonear()) < NearToken::from_micronear(100).as_yoctonear(), "the vault kept {kept}");
    Ok(())
}

#[tokio::test]
async fn r_i7_wnear_dust_ahead_of_usdc_doesnt_stop_a_poke() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (usdc, wnear) = (s.usdc_asset(), s.wnear_asset());
    s.deposit(&s.alice, &usdc, 30 * USDC_1).await?.into_result()?;
    // 0.001 wNEAR, far under the smallest rescue, ordered ahead of USDC.
    s.deposit(&s.alice, &wnear, NEAR_1 / 1000).await?.into_result()?;
    s.set_policy(json!({ "rescue_assets": [wnear, usdc] })).await?;
    let now = s.now_ms().await?;
    let deposit = fresh_address();
    let quote = s.quote(&usdc, 25 * USDC_1, Setup::usdc_out(25 * USDC_1), &deposit).await?.to_string();
    // The program passed over the wNEAR dust and priced USDC, the next asset.
    let answer = json!({
        "v": 1, "user": s.alice.id(), "hl_address": HL, "observed_at_ms": now - 1_000,
        "account_value": "100", "maintenance_margin": "80", "health": "1.25", "decision": "rescue", "reason": "under the trigger on both reads",
        "skipped": [wnear],
        "rescue": { "token": s.usdc.id(), "amount": (25 * USDC_1).to_string(), "deposit_address": deposit, "recipient": HL,
            "quote_id": format!("stand-in-{}", &deposit[..16]), "quote": quote, "signature": sign(&quote) },
    });
    s.outlayer.call("set_answer").args_json(json!({ "answer": answer.to_string(), "refuse": false })).transact().await?.into_result()?;
    let result = s.poker.call(s.vault.id(), "poke").args_json(json!({ "user": s.alice.id() })).deposit(POKE_DEPOSIT).gas(Gas::from_tgas(300)).transact().await?;
    assert!(result.is_success(), "{}", failure_text(&result));
    let input: Value = serde_json::from_str(&s.outlayer.view("get_last_request").await?.json::<String>()?)?;
    let program_input: Value = serde_json::from_str(input["input_data"].as_str().unwrap())?;
    assert_eq!(program_input["origin_asset"], wnear);
    assert_eq!(program_input["max_amount"], (NEAR_1 / 1000).to_string());
    assert_eq!(program_input["fallbacks"], json!([{ "origin_asset": usdc, "max_amount": (25 * USDC_1).to_string(), "min_amount": "2000000" }]));
    let logs = result.logs().join("\n");
    assert!(logs.contains("\"via\":\"poke\""), "{logs}");
    assert_eq!(s.mt_balance(deposit.as_str(), &usdc).await?, 25 * USDC_1, "paid in USDC inside the verifier");
    assert_eq!(s.reserve(&wnear).await?, NEAR_1 / 1000, "the dust stays");
    assert_eq!(s.total(&usdc).await?, 5 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &usdc).await?, 5 * USDC_1);
    assert_eq!(s.mt_balance(s.vault.id(), &wnear).await?, NEAR_1 / 1000);
    Ok(())
}
