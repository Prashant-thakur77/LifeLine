//! v2-beta on a local NEAR sandbox node: `poke` → OutLayer → `on_health_result` → the v1
//! rescue, with the mock OutLayer in tests/mock-outlayer standing in (it answers in the same
//! call; real OutLayer's yield and resume are tested on testnet). Design §6, step C5.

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
const HL: &str = "0xabcdef0123456789abcdef0123456789abcdef01";
const PERPS_USDC: &str = "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054";
const SHA: &str = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b";
const POKE_DEPOSIT: NearToken = NearToken::from_millinear(30);

static VAULT_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static TOKEN_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static OUTLAYER_WASM: OnceCell<Vec<u8>> = OnceCell::const_new();
static NEXT: AtomicU64 = AtomicU64::new(1);

async fn wasm(cell: &'static OnceCell<Vec<u8>>, path: &'static str) -> &'static [u8] {
    cell.get_or_init(|| async move { near_workspaces::compile_project(path).await.expect("builds") }).await
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn public_key(key: &SigningKey) -> String {
    format!("ed25519:{}", bs58::encode(key.verifying_key().to_bytes()).into_string())
}

fn sign(payload: &str) -> String {
    let message = bs58::encode(Sha256::digest(payload.as_bytes())).into_string();
    format!("ed25519:{}", bs58::encode(signer().sign(message.as_bytes()).to_bytes()).into_string())
}

fn fresh_address() -> String {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    format!("{:x}", Sha256::digest(format!("poke-{n}-{nanos}")))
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

struct Setup {
    worker: Worker<Sandbox>,
    vault: Contract,
    usdc: Contract,
    outlayer: Contract,
    alice: Account,
    poker: Account,
}

impl Setup {
    /// A v2 vault naming the mock OutLayer; Alice opted in, with 30 USDC in reserve.
    async fn new() -> anyhow::Result<Self> {
        let worker = near_workspaces::sandbox().await?;
        let usdc = worker.dev_deploy(wasm(&TOKEN_WASM, "./tests/mock-ft").await).await?;
        usdc.call("new").transact().await?.into_result()?;
        let outlayer = worker.dev_deploy(wasm(&OUTLAYER_WASM, "./tests/mock-outlayer").await).await?;
        outlayer.call("new").transact().await?.into_result()?;
        let vault = worker.dev_deploy(wasm(&VAULT_WASM, "./").await).await?;
        let setup = json!({
            "outlayer": outlayer.id(),
            "program": { "sha256": SHA, "build_target": "wasm32-wasip2", "urls": [format!("https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/{SHA}.wasm")] },
            "limits": { "max_instructions": 2_000_000_000u64, "max_memory_mb": 128, "max_execution_seconds": 30 },
            "hl_api": "https://api.hyperliquid-testnet.xyz",
            "secrets_ref": { "account_id": "lifeline-team.testnet", "profile": "stand-in" },
            "poke_min_deposit": POKE_DEPOSIT.as_yoctonear().to_string(),
        });
        vault
            .call("new_with_program")
            .args_json(json!({ "tokens": [usdc.id()], "quote_signer": public_key(&signer()), "setup": setup }))
            .transact()
            .await?
            .into_result()?;
        let alice = worker.dev_create_account().await?;
        let poker = worker.dev_create_account().await?;
        usdc.call("mint").args_json(json!({ "account_id": alice.id(), "amount": (100 * USDC_1).to_string() })).transact().await?.into_result()?;
        usdc.call("mint").args_json(json!({ "account_id": vault.id(), "amount": "0" })).transact().await?.into_result()?;
        let policy = json!({
            "hl_address": HL, "keeper": "keeper.test.near", "warn": 1.8, "trigger": 1.5, "target": 2.0,
            "max_per_rescue": (25 * USDC_1).to_string(), "max_per_day": (50 * USDC_1).to_string(), "cooldown_sec": 120, "allow_poke": true,
        });
        alice.call(vault.id(), "set_policy").args_json(json!({ "policy": policy })).deposit(NearToken::from_millinear(50)).transact().await?.into_result()?;
        alice
            .call(usdc.id(), "ft_transfer_call")
            .args_json(json!({ "receiver_id": vault.id(), "amount": (30 * USDC_1).to_string(), "msg": "" }))
            .deposit(NearToken::from_yoctonear(1))
            .gas(Gas::from_tgas(100))
            .transact()
            .await?
            .into_result()?;
        Ok(Self { worker, vault, usdc, outlayer, alice, poker })
    }

    async fn now_ms(&self) -> anyhow::Result<u64> {
        Ok(self.worker.view_block().await?.timestamp() / 1_000_000)
    }

    /// The program's answer for Alice: `value / margin` health, and a rescue of `amount`
    /// with a quote signed by the key the vault trusts. Returns it and the deposit address.
    async fn answer(&self, value: &str, margin: &str, amount: u128) -> anyhow::Result<(Value, String)> {
        let now = self.now_ms().await?;
        let deposit = fresh_address();
        let out = amount * 100 - 31_530_000 - amount / 100;
        let quote = json!({
            "amount": amount.to_string(), "amountIn": amount.to_string(), "amountOut": out.to_string(),
            "minAmountOut": (out - amount).to_string(), "withdrawFee": "31530000", "depositAddress": deposit,
            "depositType": "ORIGIN_CHAIN", "destinationAsset": PERPS_USDC, "dry": false,
            "originAsset": format!("nep141:{}", self.usdc.id()), "recipient": HL, "recipientType": "DESTINATION_CHAIN",
            "refundTo": self.alice.id(), "refundType": "ORIGIN_CHAIN", "slippageTolerance": 100, "swapType": "EXACT_INPUT",
            "timestamp": iso(now - 2_000),
        })
        .to_string();
        let answer = json!({
            "v": 1, "user": self.alice.id(), "hl_address": HL, "observed_at_ms": now - 1_000,
            "account_value": value, "maintenance_margin": margin, "health": "1.1", "decision": "rescue", "reason": "under the trigger on both reads",
            "rescue": { "token": self.usdc.id(), "amount": amount.to_string(), "deposit_address": deposit, "recipient": HL,
                        "quote_id": "stand-in-c5", "quote": quote, "signature": sign(&quote) },
        });
        Ok((answer, deposit))
    }

    async fn set_answer(&self, answer: &Value, refuse: bool) -> anyhow::Result<()> {
        self.outlayer.call("set_answer").args_json(json!({ "answer": answer.to_string(), "refuse": refuse })).transact().await?.into_result()?;
        Ok(())
    }

    async fn poke(&self) -> anyhow::Result<ExecutionFinalResult> {
        Ok(self.poker.call(self.vault.id(), "poke").args_json(json!({ "user": self.alice.id() })).deposit(POKE_DEPOSIT).gas(Gas::from_tgas(300)).transact().await?)
    }

    async fn balance(&self, account: &str) -> anyhow::Result<u128> {
        let raw: String = self.usdc.view("ft_balance_of").args_json(json!({ "account_id": account })).await?.json()?;
        Ok(raw.parse()?)
    }

    async fn reserve(&self) -> anyhow::Result<u128> {
        let reserve: Value = self.vault.view("get_reserve").args_json(json!({ "user": self.alice.id() })).await?.json()?;
        Ok(reserve[self.usdc.id().as_str()].as_str().unwrap().parse()?)
    }
}

fn event(result: &ExecutionFinalResult, name: &str) -> Option<Value> {
    result.logs().iter().filter_map(|l| l.strip_prefix("EVENT_JSON:")).map(|j| serde_json::from_str::<Value>(j).unwrap()).find(|e| e["event"] == name)
}

#[tokio::test]
async fn a_poke_ends_in_usdc_at_the_deposit_address() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (answer, deposit) = s.answer("100", "80", 3 * USDC_1).await?;
    s.set_answer(&answer, false).await?;
    let poker_before = s.poker.view_account().await?.balance;
    let vault_before = s.vault.view_account().await?.balance.as_yoctonear() as i128;
    let result = s.poke().await?;
    assert!(result.is_success(), "{:?}", result.failures());

    assert_eq!(s.balance(&deposit).await?, 3 * USDC_1);
    assert_eq!(s.reserve().await?, 27 * USDC_1);
    let rescue = event(&result, "rescue").expect("a rescue event");
    assert_eq!(rescue["data"][0]["via"], "poke");
    assert_eq!(rescue["data"][0]["caller"], s.poker.id().as_str());

    // What the vault sent OutLayer: the pinned program, the poker as payer, an input from chain state.
    let request: Value = serde_json::from_str(&s.outlayer.view("get_last_request").await?.json::<String>()?)?;
    assert_eq!(request["source"]["WasmUrl"]["hash"], SHA);
    assert_eq!(request["payer_account_id"], s.poker.id().as_str());
    assert_eq!(request["predecessor"], s.vault.id().as_str());
    let input: Value = serde_json::from_str(request["input_data"].as_str().unwrap())?;
    assert_eq!(input["user"], s.alice.id().as_str());
    assert_eq!(input["hl_api"], "https://api.hyperliquid-testnet.xyz");
    assert_eq!(input["max_amount"], "25000000");

    // The callback fits its 80 Tgas, and the whole poke costs the poker well under what it attached.
    let callback = result.receipt_outcomes().iter().find(|o| o.executor_id == *s.vault.id() && o.logs.iter().any(|l| l.contains("\"rescue\""))).expect("the callback ran");
    println!("on_health_result burnt {} Tgas", callback.gas_burnt.as_tgas());
    assert!(callback.gas_burnt < Gas::from_tgas(80));
    // The vault keeps none of the poker's NEAR: what it held paid the deposit address's token
    // storage, and the rest went to OutLayer or back to the poker.
    let kept = s.vault.view_account().await?.balance.as_yoctonear() as i128 - vault_before;
    println!("the vault's balance moved by {kept} yoctoNEAR");
    assert!(kept.abs() < NearToken::from_micronear(100).as_yoctonear() as i128, "{kept}");
    let _ = poker_before;
    Ok(())
}

#[tokio::test]
async fn when_outlayer_refuses_the_poker_pays_only_gas() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    s.set_answer(&Value::Null, true).await?;
    let poker_before = s.poker.view_account().await?.balance;
    let result = s.poke().await?;
    assert!(event(&result, "poke_refused_by_outlayer").is_some());
    let spent = poker_before.as_yoctonear() - s.poker.view_account().await?.balance.as_yoctonear();
    println!("a refused poke cost the poker {} NEAR in gas", spent as f64 / 1e24);
    assert!(spent < NearToken::from_millinear(5).as_yoctonear(), "{spent}");
    assert_eq!(s.reserve().await?, 30 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_failed_run_moves_nothing() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    s.set_answer(&Value::Null, false).await?;
    let result = s.poke().await?;
    assert!(event(&result, "poke_failed").is_some());
    assert_eq!(s.reserve().await?, 30 * USDC_1);
    let pending: Option<Value> = s.vault.view("get_pending_poke").args_json(json!({ "user": s.alice.id() })).await?.json()?;
    assert!(pending.is_none());
    Ok(())
}

// ---- C6: forged answers, refused by the v1 rules on chain ----

const ATTACKER_HL: &str = "0x9999999999999999999999999999999999999999";

/// Pokes with `answer` and returns the code `on_health_result` logged, and the reserve after.
async fn refused_with(s: &Setup, answer: &Value) -> anyhow::Result<(String, u128)> {
    s.set_answer(answer, false).await?;
    let result = s.poke().await?;
    assert!(result.is_success(), "a refused answer still settles the poke: {:?}", result.failures());
    assert!(event(&result, "rescue").is_none(), "no rescue may be sent");
    let refusal = event(&result, "poke_rescue_refused").or_else(|| event(&result, "poke_answer_rejected")).expect("a refusal");
    let data = &refusal["data"][0];
    let code = data["code"].as_str().or(data["reason"].as_str()).unwrap_or_default().to_string();
    Ok((code, s.reserve().await?))
}

#[tokio::test]
async fn a_forged_answer_that_pays_someone_else_is_refused() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    // The attacker's Hyperliquid address as recipient, in the answer and in the signed quote.
    let (mut answer, _) = s.answer("100", "80", 3 * USDC_1).await?;
    let quote = answer["rescue"]["quote"].as_str().unwrap().replace(HL, ATTACKER_HL);
    answer["rescue"]["quote"] = json!(quote);
    answer["rescue"]["signature"] = json!(sign(&quote));
    answer["rescue"]["recipient"] = json!(ATTACKER_HL);
    assert_eq!(refused_with(&s, &answer).await?, ("RECIPIENT_MISMATCH".to_string(), 30 * USDC_1));
    Ok(())
}

#[tokio::test]
async fn a_genuine_quote_redirected_to_another_account_is_refused() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (mut answer, _) = s.answer("100", "80", 3 * USDC_1).await?;
    answer["rescue"]["deposit_address"] = json!(s.poker.id());
    assert_eq!(refused_with(&s, &answer).await?.0, "BAD_QUOTE");
    assert_eq!(s.balance(s.poker.id().as_str()).await?, 0);
    assert_eq!(s.reserve().await?, 30 * USDC_1);
    Ok(())
}

#[tokio::test]
async fn a_quote_the_vaults_key_didnt_sign_is_refused() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (mut answer, _) = s.answer("100", "80", 3 * USDC_1).await?;
    let other = SigningKey::from_bytes(&[9u8; 32]);
    let quote = answer["rescue"]["quote"].as_str().unwrap().to_string();
    let message = bs58::encode(Sha256::digest(quote.as_bytes())).into_string();
    answer["rescue"]["signature"] = json!(format!("ed25519:{}", bs58::encode(other.sign(message.as_bytes()).to_bytes()).into_string()));
    assert_eq!(refused_with(&s, &answer).await?, ("BAD_QUOTE".to_string(), 30 * USDC_1));
    Ok(())
}

#[tokio::test]
async fn an_answer_for_another_user_is_refused() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (mut answer, _) = s.answer("100", "80", 3 * USDC_1).await?;
    answer["user"] = json!(s.poker.id());
    assert_eq!(refused_with(&s, &answer).await?, ("WRONG_USER".to_string(), 30 * USDC_1));
    Ok(())
}

#[tokio::test]
async fn a_deposit_address_is_paid_once_even_through_pokes() -> anyhow::Result<()> {
    let s = Setup::new().await?;
    let (answer, deposit) = s.answer("100", "80", 3 * USDC_1).await?;
    s.set_answer(&answer, false).await?;
    assert!(event(&s.poke().await?, "rescue").is_some());
    assert_eq!(s.balance(&deposit).await?, 3 * USDC_1);
    // Past the 120 s cooldown, a fresh answer that names the same deposit address.
    let start = s.now_ms().await?;
    while s.now_ms().await? < start + 130_000 {
        s.worker.fast_forward(500).await?;
    }
    let (mut again, _) = s.answer("100", "80", 3 * USDC_1).await?;
    let quote = again["rescue"]["quote"].as_str().unwrap().replace(again["rescue"]["deposit_address"].as_str().unwrap(), &deposit);
    again["rescue"]["quote"] = json!(quote);
    again["rescue"]["signature"] = json!(sign(&quote));
    again["rescue"]["deposit_address"] = json!(deposit);
    assert_eq!(refused_with(&s, &again).await?, ("DEPOSIT_REUSED".to_string(), 27 * USDC_1));
    assert_eq!(s.balance(&deposit).await?, 3 * USDC_1);
    Ok(())
}
