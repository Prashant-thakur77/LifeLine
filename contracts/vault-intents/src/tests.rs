//! Unit tests: every rule, on a mocked chain. tests/sandbox.rs runs them against the real
//! intents.near contract.

use super::*;
use ed25519_dalek::{Signer, SigningKey};
use near_sdk::test_utils::{get_logs, VMContextBuilder};
use near_sdk::{testing_env, PromiseResult, RuntimeFeesConfig};
use std::panic::{catch_unwind, AssertUnwindSafe};

const VAULT: &str = "vault.lifeline.near";
const INTENTS: &str = "intents.near";
const USDC: &str = "nep141:usdc.near";
const WNEAR: &str = "nep141:wrap.near";
const KEEPER: &str = "keeper.lifeline.near";
const ALICE: &str = "alice.near";
const BOB: &str = "bob.near";
const POKER: &str = "poker.near";
const HL: &str = "0xAbCdEf0123456789abcdef0123456789ABCDEF01";
const OTHER_HL: &str = "0x9999999999999999999999999999999999999999";
const USDC_1: u128 = 1_000_000;
const NEAR_1: u128 = 1_000_000_000_000_000_000_000_000;
const MINUTE_NS: u64 = 60 * SEC_NS;
const START: u64 = 1_794_000_000 * SEC_NS;
const ZERO: NearToken = NearToken::from_yoctonear(0);
const ONE: NearToken = NearToken::from_yoctonear(1);
/// 1Click's flat fee for delivering to Hyperliquid, 8 decimals: 0.3153 USDC.
const FEE: u128 = 31_530_000;
const POKE_DEPOSIT: NearToken = NearToken::from_millinear(50);

fn acc(id: &str) -> AccountId {
    id.parse().unwrap()
}

fn test_signer() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn test_signer_key() -> String {
    format!("ed25519:{}", near_sdk::bs58::encode(test_signer().verifying_key().to_bytes()).into_string())
}

fn sign_with(key: &SigningKey, payload: &str) -> String {
    let signature = key.sign(quote::signed_message(payload).as_bytes());
    format!("ed25519:{}", near_sdk::bs58::encode(signature.to_bytes()).into_string())
}

fn sign(payload: &str) -> String {
    sign_with(&test_signer(), payload)
}

/// A fresh implicit account per quote, as 1Click hands out for INTENTS deposits.
fn deposit_for(quote_id: &str) -> String {
    env::sha256_array(quote_id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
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

/// The 8-decimal value of what goes in: USDC at 1:1; wNEAR at 3.10 USD.
fn value_for(asset: &str, amount: u128) -> u128 {
    if asset == USDC { amount * 100 } else { amount * 310 / (NEAR_1 / 1_000_000) }
}

/// The 8-decimal amount 1Click would deliver: the value less the fee and 1 bp.
fn out_for(asset: &str, amount: u128) -> u128 {
    let value = value_for(asset, amount);
    value.saturating_sub(FEE).saturating_sub(value / 10_000)
}

/// `amountInUsd` as 1Click writes it, from an 8-decimal value.
fn usd_text(value_8dp: u128) -> String {
    format!("{}.{:06}000000", value_8dp / 100_000_000, value_8dp / 100 % 1_000_000)
}

/// What 1Click would sign for Alice's rescue in NEAR Intents, quoted 5 s before `now`.
fn quote_json(now: u64, asset: &str, amount: u128, recipient: &str, deposit: &str) -> Value {
    let out = out_for(asset, amount);
    json!({
        "amount": amount.to_string(),
        "amountIn": amount.to_string(),
        "amountOut": out.to_string(),
        "amountInUsd": usd_text(value_for(asset, amount)),
        "withdrawFee": FEE.to_string(),
        "deadline": iso(now / 1_000_000 + 300_000),
        "depositAddress": deposit,
        "depositType": "INTENTS",
        "destinationAsset": quote::HYPERLIQUID_USDC,
        "dry": false,
        "minAmountOut": (out - out / 100).to_string(),
        "originAsset": asset,
        "recipient": recipient,
        "recipientType": "DESTINATION_CHAIN",
        "refundTo": ALICE,
        "refundType": "INTENTS",
        "slippageTolerance": 100,
        "swapType": "EXACT_INPUT",
        "timestamp": iso(now / 1_000_000 - 5_000),
    })
}

fn context(who: &str, deposit: NearToken, now: u64) -> VMContextBuilder {
    let mut builder = VMContextBuilder::new();
    builder
        .current_account_id(acc(VAULT))
        .predecessor_account_id(acc(who))
        .signer_account_id(acc(who))
        .attached_deposit(deposit)
        .account_balance(NearToken::from_near(10))
        .block_timestamp(now)
        .prepaid_gas(Gas::from_tgas(100));
    builder
}

fn fresh_chain() {
    testing_env!(context(VAULT, ZERO, START).build());
    near_sdk::mock::with_mocked_blockchain(|chain| drop(chain.take_storage()));
}

fn as_(who: &str, deposit: NearToken, now: u64) {
    testing_env!(context(who, deposit, now).build());
}

fn as_gas(who: &str, deposit: NearToken, now: u64, tgas: u64) {
    testing_env!(context(who, deposit, now).prepaid_gas(Gas::from_tgas(tgas)).build());
}

/// Runs a callback as the vault itself, with the awaited promise's result.
fn callback(result: PromiseResult, now: u64) {
    testing_env!(context(VAULT, ZERO, now).build(), near_sdk::test_vm_config(), RuntimeFeesConfig::test(), Default::default(), vec![result]);
}

fn ok_json(value: Value) -> PromiseResult {
    PromiseResult::Successful(value.to_string().into_bytes())
}

fn policy() -> PolicyInput {
    PolicyInput {
        hl_address: HL.into(),
        keeper: acc(KEEPER),
        warn: 1.8,
        trigger: 1.5,
        target: 2.0,
        max_per_rescue: U128(25 * USDC_1),
        max_per_day: U128(50 * USDC_1),
        cooldown_sec: 120,
        allow_poke: None,
        rescue_assets: Some(vec![USDC.into(), WNEAR.into()]),
    }
}

fn testnet_setup() -> program::PokeSetup {
    let sha256 = "ab".repeat(32);
    program::PokeSetup {
        outlayer: acc("outlayer.testnet"),
        program: program::Program { urls: vec![format!("https://test.fastfs.io/x/outlayer.testnet/{sha256}.wasm")], sha256, build_target: program::BUILD_TARGET.into() },
        limits: program::Limits { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
        hl_api: program::HL_API_TESTNET.into(),
        secrets_ref: Some(program::SecretsRef { account_id: acc("lifeline-team.testnet"), profile: "stand-in".into() }),
        poke_min_deposit: U128(POKE_DEPOSIT.as_yoctonear()),
    }
}

fn new_vault() -> Vault {
    fresh_chain();
    Vault::new(acc(INTENTS), vec![USDC.into(), WNEAR.into()], test_signer_key(), Some(testnet_setup()))
}

/// Step F's mainnet init arguments, the same file scripts/src/step-f.ts sends (its test checks
/// that), are accepted by `new` as they are, and read back unchanged.
#[test]
fn step_f_mainnet_init_args_are_accepted() {
    fresh_chain();
    let args: Value = near_sdk::serde_json::from_str(include_str!("../../../scripts/step-f/init-args.json")).unwrap();
    let assets: Vec<String> = near_sdk::serde_json::from_value(args["assets"].clone()).unwrap();
    let setup: program::PokeSetup = near_sdk::serde_json::from_value(args["setup"].clone()).unwrap();
    let vault = Vault::new(acc(args["intents"].as_str().unwrap()), assets.clone(), args["quote_signer"].as_str().unwrap().into(), Some(setup));
    let config = near_sdk::serde_json::to_value(vault.get_config()).unwrap();
    assert_eq!(config["intents"], "intents.near");
    assert_eq!(config["usd_asset"], "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1");
    assert_eq!(config["assets"], near_sdk::serde_json::json!(assets));
    assert_eq!(config["quote_signer"], "ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc");
    assert_eq!(near_sdk::serde_json::to_value(vault.get_program()).unwrap(), args["setup"]);
}

/// Deposits through the verifier, as `mt_transfer_call` delivers them.
fn mt_deposit(vault: &mut Vault, from: &str, asset: &str, amount: u128) -> Vec<U128> {
    as_(INTENTS, ZERO, START);
    match vault.mt_on_transfer(acc(from), vec![acc(from)], vec![asset.into()], vec![U128(amount)], String::new()) {
        PromiseOrValue::Value(unused) => unused,
        PromiseOrValue::Promise(_) => panic!("mt_on_transfer returned a promise"),
    }
}

/// Alice registered under `policy`, with `usdc` USDC and `wnear` wNEAR in her reserve.
fn vault_with_policy(usdc: u128, wnear: u128, policy: PolicyInput) -> Vault {
    let mut vault = new_vault();
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy);
    if usdc > 0 {
        mt_deposit(&mut vault, ALICE, USDC, usdc);
    }
    if wnear > 0 {
        mt_deposit(&mut vault, ALICE, WNEAR, wnear);
    }
    vault
}

fn vault_with(usdc: u128, wnear: u128) -> Vault {
    vault_with_policy(usdc, wnear, policy())
}

fn reserve(vault: &Vault, asset: &str) -> u128 {
    vault.get_reserve(acc(ALICE))[asset].0
}

fn total(vault: &Vault, asset: &str) -> u128 {
    vault.get_totals()[asset].0
}

/// A keeper rescue with an honest quote for exactly these arguments.
fn rescue_as(vault: &mut Vault, caller: &str, now: u64, asset: &str, amount: u128, recipient: &str, quote_id: &str) {
    as_(caller, ZERO, now);
    let deposit = deposit_for(quote_id);
    let payload = quote_json(now, asset, amount, recipient, &deposit).to_string();
    let signature = sign(&payload);
    let _ = vault.rescue(acc(ALICE), asset.into(), U128(amount), acc(&deposit), recipient.into(), quote_id.into(), payload, signature);
}

fn rescue(vault: &mut Vault, now: u64, asset: &str, amount: u128, quote_id: &str) {
    rescue_as(vault, KEEPER, now, asset, amount, HL, quote_id);
}

/// A rescue of `amount` of `asset` with whatever quote and signature the caller brings.
fn rescue_quoted(vault: &mut Vault, now: u64, asset: &str, amount: u128, deposit: &str, payload: &str, signature: &str) {
    as_(KEEPER, ZERO, now);
    let _ = vault.rescue(acc(ALICE), asset.into(), U128(amount), acc(deposit), HL.into(), "corr-q".into(), payload.into(), signature.into());
}

/// The refusal code of `work` (the text before the first colon), or None if it didn't panic.
/// `env::panic_str` arrives wrapped under the mocked chain; `require!` doesn't.
fn refusal(work: impl FnOnce()) -> Option<String> {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(work));
    std::panic::set_hook(previous);
    result.err().map(|payload| {
        let message = payload.downcast_ref::<String>().cloned().or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
        message.split("panic_msg: \"").nth(1).unwrap_or(&message).trim_end_matches("\" })").to_string()
    })
}

fn code(r: Option<String>) -> String {
    r.unwrap_or_default().split(':').next().unwrap_or_default().to_string()
}

fn events() -> Vec<Value> {
    get_logs().iter().filter_map(|line| line.strip_prefix("EVENT_JSON:")).map(|json| near_sdk::serde_json::from_str(json).unwrap()).collect()
}

fn event(name: &str) -> Value {
    events().into_iter().find(|e| e["event"] == name).unwrap_or_else(|| panic!("no {name} event"))["data"][0].clone()
}

// ---- Set-up ----

#[test]
fn set_up_names_the_verifier_and_the_assets() {
    let vault = new_vault();
    let config = vault.get_config();
    assert_eq!(config.intents, acc(INTENTS));
    assert_eq!(config.assets, vec![USDC.to_string(), WNEAR.to_string()]);
    assert_eq!(config.usd_asset, USDC);
    assert_eq!(config.deposit_type, "INTENTS");
    assert_eq!(config.quote_signer, test_signer_key());
    assert!(vault.get_program().is_some());
}

#[test]
fn set_up_refuses_a_bad_asset_list() {
    for assets in [vec![], vec!["usdc.near".to_string()], vec![USDC.into(), USDC.into()], vec!["nep141:".into()], (0..9).map(|i| format!("nep141:t{i}.near")).collect()] {
        fresh_chain();
        let why = refusal(|| drop(Vault::new(acc(INTENTS), assets.clone(), test_signer_key(), None)));
        assert_eq!(code(why), "BAD_ASSETS", "{assets:?}");
    }
    fresh_chain();
    assert!(refusal(|| drop(Vault::new(acc(INTENTS), vec![USDC.into()], "not a key".into(), None))).is_some());
}

#[test]
fn a_vault_set_up_without_a_program_cant_be_poked() {
    fresh_chain();
    let mut vault = Vault::new(acc(INTENTS), vec![USDC.into()], test_signer_key(), None);
    assert!(vault.get_program().is_none());
    as_gas(POKER, POKE_DEPOSIT, START, 300);
    assert_eq!(code(refusal(|| drop(vault.poke(acc(ALICE), None)))), "NOT_POKEABLE");
}

// ---- Policy ----

#[test]
fn rescue_assets_default_to_the_usd_asset_and_must_be_the_vaults() {
    let mut vault = new_vault();
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(PolicyInput { rescue_assets: None, ..policy() });
    assert_eq!(vault.get_policy(acc(ALICE)).unwrap().rescue_assets, vec![USDC.to_string()]);
    for bad in [vec!["nep141:evil.near".to_string()], vec![USDC.into(), USDC.into()], vec![]] {
        as_(ALICE, ONE, START);
        assert!(refusal(|| vault.set_policy(PolicyInput { rescue_assets: Some(bad.clone()), ..policy() })).is_some(), "{bad:?}");
    }
    as_(ALICE, ONE, START);
    vault.set_policy(PolicyInput { rescue_assets: Some(vec![WNEAR.into(), USDC.into()]), ..policy() });
    assert_eq!(vault.get_policy(acc(ALICE)).unwrap().rescue_assets, vec![WNEAR.to_string(), USDC.to_string()]);
}

#[test]
fn a_policy_change_needs_a_full_access_key_and_pokes_are_off_unless_asked() {
    let mut vault = new_vault();
    as_(ALICE, NearToken::from_millinear(10), START);
    assert!(refusal(|| vault.set_policy(policy())).is_some());
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy());
    assert!(!vault.get_policy(acc(ALICE)).unwrap().allow_poke);
    as_(ALICE, ZERO, START);
    assert!(refusal(|| vault.set_policy(policy())).is_some());
    as_(ALICE, ONE, START);
    vault.set_policy(PolicyInput { allow_poke: Some(true), hl_address: OTHER_HL.into(), ..policy() });
    let view = vault.get_policy(acc(ALICE)).unwrap();
    assert!(view.allow_poke);
    assert_eq!(view.hl_address, OTHER_HL.to_ascii_lowercase());
}

// ---- Deposits ----

#[test]
fn mt_on_transfer_credits_listed_assets_and_hands_back_the_rest() {
    let mut vault = vault_with(0, 0);
    as_(INTENTS, ZERO, START);
    let unused = match vault.mt_on_transfer(
        acc(ALICE),
        vec![acc(ALICE), acc(ALICE), acc(ALICE)],
        vec![USDC.into(), "nep141:evil.near".into(), WNEAR.into()],
        vec![U128(10 * USDC_1), U128(5), U128(0)],
        String::new(),
    ) {
        PromiseOrValue::Value(v) => v,
        PromiseOrValue::Promise(_) => unreachable!(),
    };
    assert_eq!(unused, vec![U128(0), U128(5), U128(0)]);
    assert_eq!(reserve(&vault, USDC), 10 * USDC_1);
    assert_eq!(total(&vault, USDC), 10 * USDC_1);
    let deposit = event("deposit");
    assert_eq!((deposit["asset"].as_str(), deposit["via"].as_str()), (Some(USDC), Some("intents")));
}

#[test]
fn mt_on_transfer_hands_back_everything_from_someone_without_a_policy() {
    let mut vault = vault_with(0, 0);
    assert_eq!(mt_deposit(&mut vault, BOB, USDC, 7 * USDC_1), vec![U128(7 * USDC_1)]);
    assert_eq!(total(&vault, USDC), 0);
}

#[test]
fn only_the_verifier_can_call_mt_on_transfer() {
    let mut vault = vault_with(0, 0);
    as_("fake-intents.near", ZERO, START);
    let why = refusal(|| drop(vault.mt_on_transfer(acc(ALICE), vec![acc(ALICE)], vec![USDC.into()], vec![U128(1_000 * USDC_1)], String::new())));
    assert_eq!(code(why), "NOT_INTENTS");
    assert_eq!(reserve(&vault, USDC), 0);
}

#[test]
fn a_wallet_deposit_is_forwarded_into_intents_and_only_what_landed_is_credited() {
    let mut vault = vault_with(0, 0);
    as_("usdc.near", ZERO, START);
    assert!(matches!(vault.ft_on_transfer(acc(ALICE), U128(10 * USDC_1), String::new()), PromiseOrValue::Promise(_)));
    assert_eq!(reserve(&vault, USDC), 0, "nothing is credited before the verifier accepts it");
    callback(ok_json(json!("10000000")), START);
    assert_eq!(vault.on_forwarded(acc(ALICE), USDC.into(), U128(10 * USDC_1)), U128(0));
    assert_eq!(reserve(&vault, USDC), 10 * USDC_1);
    assert_eq!(event("deposit")["via"], "nep141");
    callback(ok_json(json!("4000000")), START);
    assert_eq!(vault.on_forwarded(acc(ALICE), USDC.into(), U128(10 * USDC_1)), U128(6 * USDC_1));
    callback(PromiseResult::Failed, START);
    assert_eq!(vault.on_forwarded(acc(ALICE), USDC.into(), U128(10 * USDC_1)), U128(10 * USDC_1));
    assert_eq!(reserve(&vault, USDC), 14 * USDC_1);
    assert_eq!(total(&vault, USDC), 14 * USDC_1);
}

#[test]
fn a_wallet_deposit_of_an_unlisted_token_or_without_a_policy_is_refused() {
    let mut vault = vault_with(0, 0);
    as_("evil.near", ZERO, START);
    assert_eq!(code(refusal(|| drop(vault.ft_on_transfer(acc(ALICE), U128(1), String::new())))), "UNKNOWN_ASSET");
    as_("usdc.near", ZERO, START);
    assert_eq!(code(refusal(|| drop(vault.ft_on_transfer(acc(BOB), U128(1), String::new())))), "NO_POLICY");
}

// ---- Withdrawals ----

#[test]
fn a_withdrawal_inside_intents_is_debited_and_credited_back_if_it_fails() {
    let mut vault = vault_with(10 * USDC_1, 0);
    as_(ALICE, ONE, START);
    let _ = vault.withdraw(USDC.into(), U128(4 * USDC_1), None);
    assert_eq!(reserve(&vault, USDC), 6 * USDC_1);
    assert_eq!(event("withdraw")["to"], "intents");
    callback(PromiseResult::Successful(vec![]), START);
    assert_eq!(vault.on_withdraw(acc(ALICE), USDC.into(), U128(4 * USDC_1), false), U128(4 * USDC_1));
    assert_eq!(reserve(&vault, USDC), 6 * USDC_1);
    as_(ALICE, ONE, START);
    let _ = vault.withdraw(USDC.into(), U128(4 * USDC_1), None);
    callback(PromiseResult::Failed, START);
    assert_eq!(vault.on_withdraw(acc(ALICE), USDC.into(), U128(4 * USDC_1), false), U128(0));
    assert_eq!(reserve(&vault, USDC), 6 * USDC_1);
    assert_eq!(total(&vault, USDC), 6 * USDC_1);
}

#[test]
fn a_withdrawal_to_near_credits_back_what_ft_withdraw_didnt_send() {
    let mut vault = vault_with(10 * USDC_1, 0);
    as_gas(ALICE, ONE, START, 100);
    let _ = vault.withdraw(USDC.into(), U128(10 * USDC_1), Some(true));
    assert_eq!(event("withdraw")["to"], "near");
    callback(ok_json(json!("4000000")), START);
    assert_eq!(vault.on_withdraw(acc(ALICE), USDC.into(), U128(10 * USDC_1), true), U128(4 * USDC_1));
    assert_eq!(reserve(&vault, USDC), 6 * USDC_1);
    assert_eq!(event("withdraw_refunded")["amount"], "6000000");
    // An answer it can't read counts as delivered: nothing is credited twice.
    as_gas(ALICE, ONE, START, 100);
    let _ = vault.withdraw(USDC.into(), U128(6 * USDC_1), Some(true));
    callback(PromiseResult::Successful(b"garbage".to_vec()), START);
    assert_eq!(vault.on_withdraw(acc(ALICE), USDC.into(), U128(6 * USDC_1), true), U128(6 * USDC_1));
    assert_eq!(reserve(&vault, USDC), 0);
}

#[test]
fn a_withdrawal_needs_one_yocto_enough_gas_and_enough_reserve() {
    let mut vault = vault_with(10 * USDC_1, 0);
    as_(ALICE, ZERO, START);
    assert!(refusal(|| drop(vault.withdraw(USDC.into(), U128(1), None))).is_some());
    as_gas(ALICE, ONE, START, 60);
    assert!(refusal(|| drop(vault.withdraw(USDC.into(), U128(1), Some(true)))).is_some());
    as_(ALICE, ONE, START);
    assert_eq!(code(refusal(|| drop(vault.withdraw(USDC.into(), U128(11 * USDC_1), None)))), "INSUFFICIENT_RESERVE");
    as_(BOB, ONE, START);
    assert_eq!(code(refusal(|| drop(vault.withdraw(USDC.into(), U128(1), None)))), "INSUFFICIENT_RESERVE");
    assert_eq!(reserve(&vault, USDC), 10 * USDC_1);
}

// ---- Rescues by the keeper ----

#[test]
fn a_usdc_rescue_is_paid_inside_intents_recorded_and_logged() {
    let mut vault = vault_with(10 * USDC_1, 0);
    let now = START + MINUTE_NS;
    rescue(&mut vault, now, USDC, 3 * USDC_1, "q-usdc");
    assert_eq!(reserve(&vault, USDC), 7 * USDC_1);
    assert_eq!(total(&vault, USDC), 7 * USDC_1);
    let logged = event("rescue");
    assert_eq!(logged["asset"], USDC);
    assert_eq!(logged["amount"], "3000000");
    assert_eq!(logged["usd_value"], "3000000");
    assert_eq!(logged["deposit_address"], deposit_for("q-usdc"));
    assert_eq!(logged["recipient"], HL.to_ascii_lowercase());
    assert!(logged["quote_hash"].as_str().is_some_and(|h| !h.is_empty()));
    assert!(logged.get("via").is_none());
    let record = &vault.get_rescues(acc(ALICE), None, None)[0];
    assert_eq!((record.asset.as_str(), record.usd_value.0, record.refunded), (USDC, 3 * USDC_1, false));
}

#[test]
fn a_wnear_rescue_counts_at_one_clicks_signed_price() {
    let mut vault = vault_with(0, 10 * NEAR_1);
    let now = START + MINUTE_NS;
    rescue(&mut vault, now, WNEAR, 2 * NEAR_1, "q-wnear");
    assert_eq!(reserve(&vault, WNEAR), 8 * NEAR_1);
    let logged = event("rescue");
    // The signed dollar value sent (6.20), which is more than what's delivered plus the flat fee (6.19938).
    assert!((out_for(WNEAR, 2 * NEAR_1) + FEE) / 100 < 6_200_000);
    assert_eq!(logged["usd_value"], "6200000");
    // 25 USD per rescue: 9 wNEAR (about 27.9 USD) is over it, though the amount in wNEAR units is not comparable.
    let why = refusal(|| rescue(&mut vault, now + 10 * MINUTE_NS, WNEAR, 9 * NEAR_1, "q-wnear-big"));
    assert_eq!(code(why), "OVER_PER_RESCUE");
}

#[test]
fn the_daily_cap_adds_up_every_asset_in_dollars() {
    let mut vault = vault_with(50 * USDC_1, 20 * NEAR_1);
    let mut now = START + MINUTE_NS;
    rescue(&mut vault, now, USDC, 25 * USDC_1, "d-1");
    now += 3 * MINUTE_NS;
    rescue(&mut vault, now, WNEAR, 6 * NEAR_1, "d-2"); // about 18.6 USD: 43.6 of 50
    now += 3 * MINUTE_NS;
    assert_eq!(code(refusal(|| rescue(&mut vault, now, USDC, 7 * USDC_1, "d-3"))), "OVER_DAILY");
    rescue(&mut vault, now, USDC, 6 * USDC_1, "d-4");
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 3);
}

#[test]
fn every_v1_refusal_holds_on_the_intents_path() {
    let now = START + MINUTE_NS;
    let fresh = || vault_with(10 * USDC_1, 10 * NEAR_1);

    // A recipient that isn't the user's Hyperliquid address.
    let mut vault = fresh();
    assert_eq!(code(refusal(|| rescue_as(&mut vault, KEEPER, now, USDC, 3 * USDC_1, OTHER_HL, "r-1"))), "RECIPIENT_MISMATCH");
    // Over the cap per rescue.
    let mut vault = vault_with_policy(30 * USDC_1, 0, PolicyInput { max_per_rescue: U128(5 * USDC_1), max_per_day: U128(10 * USDC_1), ..policy() });
    assert_eq!(code(refusal(|| rescue(&mut vault, now, USDC, 6 * USDC_1, "r-2"))), "OVER_PER_RESCUE");
    // Someone other than the user's keeper.
    let mut vault = fresh();
    assert_eq!(code(refusal(|| rescue_as(&mut vault, "attacker.near", now, USDC, 3 * USDC_1, HL, "r-3"))), "NOT_KEEPER");
    // A reused deposit address: the same honest quote twice.
    let mut vault = fresh();
    let deposit = deposit_for("r-4");
    let payload = quote_json(now, USDC, 3 * USDC_1, HL, &deposit).to_string();
    let signature = sign(&payload);
    rescue_quoted(&mut vault, now, USDC, 3 * USDC_1, &deposit, &payload, &signature);
    let later = now + 3 * MINUTE_NS;
    assert_eq!(code(refusal(|| rescue_quoted(&mut vault, later, USDC, 3 * USDC_1, &deposit, &payload, &signature))), "DEPOSIT_REUSED");
    // A replayed quote on a fresh vault, after it went stale.
    let mut vault = fresh();
    let why = refusal(|| rescue_quoted(&mut vault, later, USDC, 3 * USDC_1, &deposit, &payload, &signature)).unwrap();
    assert!(why.starts_with("BAD_QUOTE") && why.contains("more than 2 minutes old"), "{why}");
    // A rewritten quote: the signed text with the recipient changed.
    let mut vault = fresh();
    let rewritten = payload.replace(&HL.to_string(), OTHER_HL);
    assert_eq!(refusal(|| rescue_quoted(&mut vault, now, USDC, 3 * USDC_1, &deposit, &rewritten, &signature)).unwrap(), "BAD_QUOTE: 1Click didn't sign this quote");
    // A quote signed by another key.
    let other = SigningKey::from_bytes(&[9u8; 32]);
    assert_eq!(refusal(|| rescue_quoted(&mut vault, now, USDC, 3 * USDC_1, &deposit, &payload, &sign_with(&other, &payload))).unwrap(), "BAD_QUOTE: 1Click didn't sign this quote");
    // An asset the vault doesn't hold, and one the user didn't allow.
    let mut vault = fresh();
    assert_eq!(code(refusal(|| rescue(&mut vault, now, "nep141:evil.near", 3 * USDC_1, "r-5"))), "UNKNOWN_ASSET");
    let mut vault = vault_with_policy(10 * USDC_1, 10 * NEAR_1, PolicyInput { rescue_assets: Some(vec![USDC.into()]), ..policy() });
    assert_eq!(code(refusal(|| rescue(&mut vault, now, WNEAR, NEAR_1, "r-6"))), "ASSET_NOT_ALLOWED");
    // Paused, then a cooldown, then more than the reserve.
    let mut vault = fresh();
    as_(ALICE, ZERO, now);
    vault.pause();
    assert_eq!(code(refusal(|| rescue(&mut vault, now, USDC, 3 * USDC_1, "r-7"))), "PAUSED");
    let mut vault = fresh();
    rescue(&mut vault, now, USDC, 3 * USDC_1, "r-8");
    assert_eq!(code(refusal(|| rescue(&mut vault, now + SEC_NS, USDC, 3 * USDC_1, "r-9"))), "COOLDOWN");
    assert_eq!(code(refusal(|| rescue(&mut vault, now + 3 * MINUTE_NS, USDC, 8 * USDC_1, "r-10"))), "INSUFFICIENT_RESERVE");
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 1);
    assert_eq!(reserve(&vault, USDC), 7 * USDC_1);
}

#[test]
fn the_quote_must_be_an_intents_deposit_for_this_asset_refunding_the_user_in_intents() {
    let now = START + MINUTE_NS;
    let deposit = deposit_for("shape");
    let cases: [(&str, Value, &str); 9] = [
        ("depositType", json!("ORIGIN_CHAIN"), "inside NEAR Intents"),
        ("refundType", json!("ORIGIN_CHAIN"), "own intents account"),
        ("refundTo", json!("attacker.near"), "wouldn't refund this user"),
        ("originAsset", json!(WNEAR), "doesn't take this asset"),
        ("depositAddress", json!(deposit_for("elsewhere")), "deposit address"),
        ("dry", json!(true), "dry run"),
        ("slippageTolerance", json!(500), "slippage is over 1%"),
        ("withdrawFee", json!("150000000"), "over 1 USDC"),
        ("customRecipientMsg", json!("x"), "redirect"),
    ];
    for (field, value, why) in cases {
        let mut vault = vault_with(10 * USDC_1, 0);
        let mut q = quote_json(now, USDC, 3 * USDC_1, HL, &deposit);
        q[field] = value;
        let payload = q.to_string();
        let message = refusal(|| rescue_quoted(&mut vault, now, USDC, 3 * USDC_1, &deposit, &payload, &sign(&payload))).unwrap_or_default();
        assert!(message.starts_with("BAD_QUOTE") && message.contains(why), "{field}: {message}");
        assert_eq!(reserve(&vault, USDC), 10 * USDC_1);
    }
}

#[test]
fn a_usdc_quote_that_delivers_too_little_is_refused_but_another_assets_price_is_one_clicks() {
    let now = START + MINUTE_NS;
    let deposit = deposit_for("price");
    let mut vault = vault_with(10 * USDC_1, 10 * NEAR_1);
    let mut q = quote_json(now, USDC, 3 * USDC_1, HL, &deposit);
    q["amountOut"] = json!("200000000");
    q["minAmountOut"] = json!("198000000");
    let payload = q.to_string();
    let message = refusal(|| rescue_quoted(&mut vault, now, USDC, 3 * USDC_1, &deposit, &payload, &sign(&payload))).unwrap();
    assert!(message.contains("delivers too little"), "{message}");
    // wNEAR at whatever price 1Click signs passes, as long as what it delivers matches the dollar
    // value it states; the dollar caps still bound it.
    let mut q = quote_json(now, WNEAR, NEAR_1, HL, &deposit);
    q["amountOut"] = json!("200000000");
    q["minAmountOut"] = json!("198000000");
    q["amountInUsd"] = json!(usd_text(200_000_000 + FEE));
    let payload = q.to_string();
    rescue_quoted(&mut vault, now, WNEAR, NEAR_1, &deposit, &payload, &sign(&payload));
    assert_eq!(event("rescue")["usd_value"], ((200_000_000 + FEE) / 100).to_string());
    // A wNEAR quote whose fee eats more than a fifth is refused.
    let mut q = quote_json(now + 3 * MINUTE_NS, WNEAR, NEAR_1 / 10, HL, &deposit_for("tiny"));
    q["amountOut"] = json!("10000000");
    q["minAmountOut"] = json!("9900000");
    q["amountInUsd"] = json!(usd_text(10_000_000 + FEE));
    let payload = q.to_string();
    let message = refusal(|| rescue_quoted(&mut vault, now + 3 * MINUTE_NS, WNEAR, NEAR_1 / 10, &deposit_for("tiny"), &payload, &sign(&payload))).unwrap();
    assert!(message.contains("more than a fifth"), "{message}");
}

#[test]
fn a_failed_transfer_inside_intents_is_credited_back_and_frees_the_caps() {
    let mut vault = vault_with_policy(10 * USDC_1, 0, PolicyInput { max_per_day: U128(25 * USDC_1), ..policy() });
    let now = START + MINUTE_NS;
    rescue(&mut vault, now, USDC, 3 * USDC_1, "f-1");
    callback(PromiseResult::Failed, now);
    assert!(!vault.on_rescue_transfer(acc(ALICE), 0));
    assert_eq!(reserve(&vault, USDC), 10 * USDC_1);
    assert_eq!(total(&vault, USDC), 10 * USDC_1);
    assert!(vault.get_rescues(acc(ALICE), None, None)[0].refunded);
    assert_eq!(event("rescue_refunded")["asset"], USDC);
    // Refunded rescues count for neither the cooldown nor the daily cap.
    rescue(&mut vault, now + SEC_NS, USDC, 3 * USDC_1, "f-2");
    callback(PromiseResult::Successful(vec![]), now);
    assert!(vault.on_rescue_transfer(acc(ALICE), 1));
    assert_eq!(reserve(&vault, USDC), 7 * USDC_1);
}

// ---- Pokes ----

fn as_poker(now: u64, block: u64) {
    testing_env!(context(POKER, POKE_DEPOSIT, now).prepaid_gas(Gas::from_tgas(300)).block_height(block).build());
}

fn pokeable(usdc: u128, wnear: u128, order: Vec<&str>) -> Vault {
    vault_with_policy(usdc, wnear, PolicyInput { allow_poke: Some(true), rescue_assets: Some(order.into_iter().map(String::from).collect()), ..policy() })
}

/// The program's answer for a rescue of `amount` of `asset`, reading `value` over `margin`.
fn answer(now: u64, asset: &str, value: &str, margin: &str, amount: u128, quote_id: &str) -> Value {
    let deposit = deposit_for(quote_id);
    let quote = quote_json(now, asset, amount, &HL.to_ascii_lowercase(), &deposit).to_string();
    let signature = sign(&quote);
    json!({
        "v": 1, "user": ALICE, "hl_address": HL.to_ascii_lowercase(), "observed_at_ms": now / 1_000_000 - 5_000,
        "account_value": value, "maintenance_margin": margin, "health": "1.1", "decision": "rescue", "reason": "under the trigger on both reads",
        "rescue": { "token": asset.strip_prefix("nep141:").unwrap(), "amount": amount.to_string(), "deposit_address": deposit,
            "recipient": HL.to_ascii_lowercase(), "quote_id": quote_id, "quote": quote, "signature": signature },
    })
}

/// Pokes Alice, then settles the poke with `answer`.
fn poke_and_settle(vault: &mut Vault, now: u64, answer: &Value) -> PromiseOrValue<bool> {
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    let nonce: u64 = vault.get_pending_poke(acc(ALICE)).unwrap()["nonce"].as_str().unwrap().parse().unwrap();
    callback(ok_json(answer.clone()), now);
    vault.on_health_result(acc(ALICE), nonce)
}

fn last_event() -> (String, Value) {
    let e = events().last().unwrap().clone();
    (e["event"].as_str().unwrap().to_string(), e["data"][0].clone())
}

#[test]
fn a_poke_spends_the_first_asset_in_the_users_order_that_has_a_reserve() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(10 * USDC_1, 5 * NEAR_1, vec![USDC, WNEAR]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    let poke = event("poke");
    assert_eq!((poke["asset"].as_str(), poke["max_amount"].as_str()), (Some(USDC), Some("10000000")));
    assert!(poke["max_usd"].is_null());

    // USDC under the smallest rescue: wNEAR is next, its whole reserve, with the caps in dollars.
    let mut vault = pokeable(USDC_1, 5 * NEAR_1, vec![USDC, WNEAR]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    let poke = event("poke");
    assert_eq!(poke["asset"], WNEAR);
    assert_eq!(poke["max_amount"], (5 * NEAR_1).to_string());
    assert_eq!(poke["max_usd"], (25 * USDC_1).to_string());
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["asset"], WNEAR);

    let mut vault = pokeable(USDC_1, 0, vec![USDC, WNEAR]);
    as_poker(now, 100);
    assert_eq!(code(refusal(|| drop(vault.poke(acc(ALICE), None)))), "INSUFFICIENT_RESERVE");
    let mut vault = vault_with(10 * USDC_1, 0);
    as_poker(now, 100);
    assert_eq!(code(refusal(|| drop(vault.poke(acc(ALICE), None)))), "NOT_OPTED_IN");
}

#[test]
fn the_programs_input_names_the_asset_and_an_intents_deposit() {
    let user = acc(ALICE);
    let input = |assets: &[poke::PokeAsset]| -> Value {
        near_sdk::serde_json::from_str(&poke::program_input(&poke::ProgramInput { user: &user, hl_address: "0xab", hl_api: program::HL_API_TESTNET, trigger: 1.5, target: 2.0, assets })).unwrap()
    };
    let usdc = poke::PokeAsset { asset: USDC.into(), max_amount: 3 * USDC_1, max_usd: None };
    let wnear = poke::PokeAsset { asset: WNEAR.into(), max_amount: 5 * NEAR_1, max_usd: Some(25 * USDC_1) };
    let usd = input(std::slice::from_ref(&usdc));
    assert_eq!(usd["deposit_type"], "INTENTS");
    assert_eq!(usd["origin_asset"], USDC);
    assert_eq!(usd["min_amount"], "2000000");
    assert!(usd.get("max_usd").is_none());
    assert!(usd.get("fallbacks").is_none(), "one asset: the input is as before");
    // Byte for byte I4's input, field order included.
    let text = poke::program_input(&poke::ProgramInput { user: &user, hl_address: "0xab", hl_api: program::HL_API_TESTNET, trigger: 1.5, target: 2.0, assets: std::slice::from_ref(&wnear) });
    assert_eq!(
        text,
        format!(r#"{{"v":1,"user":"{ALICE}","hl_address":"0xab","hl_api":"{}","trigger":"1.5","target":"2","max_amount":"{}","min_amount":"1","origin_asset":"{WNEAR}","destination_asset":"{}","refund_to":"{ALICE}","deposit_type":"INTENTS","max_usd":"25000000","min_usd":"2000000"}}"#, program::HL_API_TESTNET, 5 * NEAR_1, quote::HYPERLIQUID_USDC)
    );
    let other = input(std::slice::from_ref(&wnear));
    assert_eq!((other["max_usd"].as_str(), other["min_usd"].as_str(), other["min_amount"].as_str()), (Some("25000000"), Some("2000000"), Some("1")));
    assert_eq!(other["refund_to"], ALICE);
    assert!(other.get("fallbacks").is_none());

    // R-I7: further assets go in `fallbacks`, in order, each with its own limits.
    let both = input(&[wnear, usdc]);
    assert_eq!(both["origin_asset"], WNEAR);
    assert_eq!(both["max_amount"], (5 * NEAR_1).to_string());
    assert_eq!(both["fallbacks"], json!([{ "origin_asset": USDC, "max_amount": "3000000", "min_amount": "2000000" }]));
}

#[test]
fn r_i7_a_poke_offers_every_asset_up_to_the_usd_one() {
    let now = START + MINUTE_NS;
    // 0.001 wNEAR of dust ahead of USDC: both are offered, wNEAR first.
    let mut vault = pokeable(10 * USDC_1, NEAR_1 / 1000, vec![WNEAR, USDC]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    let poke = event("poke");
    assert_eq!(poke["asset"], WNEAR);
    assert_eq!(poke["max_amount"], (NEAR_1 / 1000).to_string());
    assert_eq!(poke["fallbacks"], json!([USDC]));
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["assets"], json!([WNEAR, USDC]));
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["asset"], WNEAR);

    // USDC first: it can't be dust, so nothing after it is offered.
    let mut vault = pokeable(10 * USDC_1, 5 * NEAR_1, vec![USDC, WNEAR]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    assert!(event("poke").get("fallbacks").is_none());
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["assets"], json!([USDC]));

    // USDC under the smallest rescue isn't offered; wNEAR alone is.
    let mut vault = pokeable(USDC_1, NEAR_1 / 1000, vec![WNEAR, USDC]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    assert!(event("poke").get("fallbacks").is_none());
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["assets"], json!([WNEAR]));
}

#[test]
fn r_i7_an_answer_that_passed_over_wnear_dust_rescues_in_usdc() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(30 * USDC_1, NEAR_1 / 1000, vec![WNEAR, USDC]);
    let mut skipped = answer(now, USDC, "100", "80", 25 * USDC_1, "p-dust");
    skipped["skipped"] = json!([WNEAR]);
    let outcome = poke_and_settle(&mut vault, now, &skipped);
    assert!(matches!(outcome, PromiseOrValue::Promise(_)), "{:?}", last_event());
    let rescue = event("rescue");
    assert_eq!((rescue["via"].as_str(), rescue["asset"].as_str()), (Some("poke"), Some(USDC)));
    assert_eq!(reserve(&vault, USDC), 5 * USDC_1);
    assert_eq!(reserve(&vault, WNEAR), NEAR_1 / 1000, "the dust stays");

    // The same answer when the vault only offered wNEAR (USDC under the smallest rescue): refused.
    let mut vault = pokeable(USDC_1 * 3 / 2, NEAR_1 / 1000, vec![WNEAR, USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "100", "80", USDC_1 * 3 / 2, "p-dust2"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["reason"], "WRONG_ASSET");
}

#[test]
fn a_poke_rescue_is_paid_inside_intents_and_returns_the_pokers_held_part() {
    let now = START + MINUTE_NS;
    // Under the trigger (100 / 80 = 1.25) and needing 60 USD to reach 2.0: capped at 25, so full size.
    let mut vault = pokeable(30 * USDC_1, 0, vec![USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "100", "80", 25 * USDC_1, "p-ok"));
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
    let rescue = event("rescue");
    assert_eq!((rescue["via"].as_str(), rescue["caller"].as_str(), rescue["asset"].as_str()), (Some("poke"), Some(POKER), Some(USDC)));
    assert_eq!(reserve(&vault, USDC), 5 * USDC_1);
    assert!(vault.get_pending_poke(acc(ALICE)).is_none());
}

#[test]
fn a_poke_rescue_that_wouldnt_reach_the_target_when_more_was_allowed_is_undersized() {
    let now = START + MINUTE_NS;
    // Needs 60 USD; 25 was allowed and 30 held, but the answer asks for 3.
    let mut vault = pokeable(30 * USDC_1, 0, vec![USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "100", "80", 3 * USDC_1, "p-small"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    let (name, data) = last_event();
    assert_eq!((name.as_str(), data["code"].as_str()), ("poke_rescue_refused", Some("UNDERSIZED")));
    assert_eq!(data["needed"], "60000000");
    assert_eq!(reserve(&vault, USDC), 30 * USDC_1);
    // 7 / 4.8 is 1.458, needing 2.6 USD to reach 2.0: a 3 USDC rescue delivers at least 2.6576.
    let mut vault = pokeable(30 * USDC_1, 0, vec![USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "7", "4.8", 3 * USDC_1, "p-enough"));
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
    drop(outcome);
    // Spending the whole reserve of that asset is as large as it can be.
    let mut vault = pokeable(4 * USDC_1, 0, vec![USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "100", "80", 4 * USDC_1, "p-all"));
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
}

#[test]
fn a_poke_answer_spending_another_asset_than_asked_is_refused() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(30 * USDC_1, 10 * NEAR_1, vec![USDC, WNEAR]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, WNEAR, "100", "80", 2 * NEAR_1, "p-wrong"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["reason"], "WRONG_ASSET");
    assert_eq!(reserve(&vault, WNEAR), 10 * NEAR_1);
}

#[test]
fn a_wnear_poke_rescue_counts_dollars_and_must_cover_the_target() {
    let now = START + MINUTE_NS;
    // Needs 60 USD, 25 allowed: 9 wNEAR is about 27.9 USD, over the cap; 8 is about 24.8, full size.
    let mut vault = pokeable(0, 10 * NEAR_1, vec![WNEAR]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, WNEAR, "100", "80", 9 * NEAR_1, "w-big"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["code"], "OVER_PER_RESCUE");
    let mut vault = pokeable(0, 10 * NEAR_1, vec![WNEAR]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, WNEAR, "100", "80", 8 * NEAR_1, "w-ok"));
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
    assert_eq!(event("rescue")["asset"], WNEAR);
    assert_eq!(reserve(&vault, WNEAR), 2 * NEAR_1);
    let mut vault = pokeable(0, 10 * NEAR_1, vec![WNEAR]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, WNEAR, "100", "80", NEAR_1, "w-small"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["code"], "UNDERSIZED");
}

#[test]
fn switching_pokes_off_while_one_is_in_flight_stops_its_rescue() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(30 * USDC_1, 0, vec![USDC]);
    as_poker(now, 100);
    let _ = vault.poke(acc(ALICE), None);
    as_(ALICE, ONE, now);
    vault.set_policy(PolicyInput { allow_poke: Some(false), rescue_assets: Some(vec![USDC.into()]), ..policy() });
    callback(ok_json(answer(now, USDC, "100", "80", 25 * USDC_1, "p-off")), now);
    assert!(matches!(vault.on_health_result(acc(ALICE), 0), PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["code"], "NOT_OPTED_IN");
    assert_eq!(reserve(&vault, USDC), 30 * USDC_1);
}

#[test]
fn a_lying_answer_above_the_trigger_moves_nothing() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(30 * USDC_1, 0, vec![USDC]);
    let outcome = poke_and_settle(&mut vault, now, &answer(now, USDC, "200", "100", 25 * USDC_1, "p-lie"));
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    assert_eq!(last_event().1["reason"], "NOT_BELOW_TRIGGER");
    assert_eq!(reserve(&vault, USDC), 30 * USDC_1);
}

#[test]
fn needed_rounds_up_and_is_zero_at_the_target() {
    let reading = |value: f64, margin: f64| poke::Reading { decision: "rescue".into(), observed_at_ms: 0, health: Some(value / margin), account_value: Some(value), maintenance_margin: Some(margin) };
    assert_eq!(reading(100.0, 80.0).needed_usd(2.0), 60_000_000);
    assert_eq!(reading(200.0, 80.0).needed_usd(2.0), 0);
    assert_eq!(reading(100.0, 50.0000001).needed_usd(2.0), 1);
    let unknown = poke::Reading { decision: "rescue".into(), observed_at_ms: 0, health: None, account_value: None, maintenance_margin: None };
    assert_eq!(unknown.needed_usd(2.0), u128::MAX);
}

// ---- Review fixes, 2 December 2026 ----

#[test]
fn a_keeper_cant_skim_an_app_fee_from_another_asset() {
    // 8 wNEAR at 3.10 is 24.80 USD; an app fee of 500 bps lowers amountOut but not amountInUsd.
    let now = START + MINUTE_NS;
    let deposit = deposit_for("skim");
    let mut vault = vault_with(0, 10 * NEAR_1);
    let mut q = quote_json(now, WNEAR, 8 * NEAR_1, HL, &deposit);
    let out = out_for(WNEAR, 8 * NEAR_1) * 95 / 100;
    q["amountOut"] = json!(out.to_string());
    q["minAmountOut"] = json!((out - out / 100).to_string());
    let payload = q.to_string();
    let message = refusal(|| rescue_quoted(&mut vault, now, WNEAR, 8 * NEAR_1, &deposit, &payload, &sign(&payload))).unwrap();
    assert!(message.contains("too little for the dollar value sent"), "{message}");
    // Without its dollar value the keeper's quote can't be checked, so it is refused.
    let mut q = quote_json(now, WNEAR, 2 * NEAR_1, HL, &deposit);
    q.as_object_mut().unwrap().remove("amountInUsd");
    let payload = q.to_string();
    let message = refusal(|| rescue_quoted(&mut vault, now, WNEAR, 2 * NEAR_1, &deposit, &payload, &sign(&payload))).unwrap();
    assert!(message.contains("doesn't state the dollar value"), "{message}");
    assert_eq!(reserve(&vault, WNEAR), 10 * NEAR_1);
}

#[test]
fn the_caps_count_the_signed_dollar_value_when_it_is_more() {
    let quoted = quote::Quoted { amount_out: 2_000_000_000, min_amount_out: 1_980_000_000, withdraw_fee: FEE, in_usd: Some(25_000_000) };
    assert_eq!(quoted.value_in_usd(), 25_000_000);
    let quoted = quote::Quoted { in_usd: None, ..quoted };
    assert_eq!(quoted.value_in_usd(), (2_000_000_000 + FEE) / 100);
    assert_eq!(quote::usd_units("6.260000000000"), Some(6_260_000));
    assert_eq!(quote::usd_units("24"), Some(24_000_000));
    for bad in ["", ".5", "1e3", "-1", "1.2.3", "abc"] {
        assert_eq!(quote::usd_units(bad), None, "{bad}");
    }
}

#[test]
fn a_pokes_quote_needs_no_dollar_value_and_the_vault_keeps_the_records_storage() {
    // The pinned program adds no app fee, so its stand-in quote may omit amountInUsd.
    let now = START + MINUTE_NS;
    let mut vault = pokeable(0, 10 * NEAR_1, vec![WNEAR]);
    let mut a = answer(now, WNEAR, "100", "80", 8 * NEAR_1, "w-nousd");
    let mut q: Value = near_sdk::serde_json::from_str(a["rescue"]["quote"].as_str().unwrap()).unwrap();
    q.as_object_mut().unwrap().remove("amountInUsd");
    let quote = q.to_string();
    a["rescue"]["signature"] = json!(sign(&quote));
    a["rescue"]["quote"] = json!(quote);
    let outcome = poke_and_settle(&mut vault, now, &a);
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
    drop(outcome);
    assert_eq!(reserve(&vault, WNEAR), 2 * NEAR_1);
    assert_eq!(poke::POKE_HELD.as_yoctonear() - poke::RESCUE_STORAGE.as_yoctonear(), NearToken::from_millinear(1).as_yoctonear());
}
