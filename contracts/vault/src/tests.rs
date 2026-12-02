//! Unit tests: every rule, on a mocked chain. tests/sandbox.rs runs the real transfers.

use super::*;
use ed25519_dalek::{Signer, SigningKey};
use near_sdk::test_utils::{get_logs, VMContextBuilder};
use near_sdk::{testing_env, PromiseResult, RuntimeFeesConfig};
use std::panic::{catch_unwind, AssertUnwindSafe};

const VAULT: &str = "vault.lifeline.near";
const USDC: &str = "usdc.near";
const WNEAR: &str = "wrap.near";
const KEEPER: &str = "keeper.lifeline.near";
const ALICE: &str = "alice.near";
const ATTACKER: &str = "attacker.near";
const HL: &str = "0xAbCdEf0123456789abcdef0123456789ABCDEF01";
const OTHER_HL: &str = "0x9999999999999999999999999999999999999999";
/// An account the attacker controls, to send a rescue's money to.
const ATTACKER_DEPOSIT: &str = "ef0eeb5ba22b7da3ad34b9cf99c637dd4d81758b1d1e529125ab4f7240a16fbb";
/// 1Click's quote-signing key, from its SDK. Only the real-quote tests use it.
const ONE_CLICK_KEY: &str = "ed25519:reYaWhvwu8Jzo3WUM3zhn6VrhuMEF4eADL17qtRVifc";
const MAINNET_USDC: &str = "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
const USDC_1: u128 = 1_000_000;
const MINUTE_NS: u64 = 60 * SEC_NS;
const START: u64 = 1_794_000_000 * SEC_NS;
const ZERO: NearToken = NearToken::from_yoctonear(0);

fn acc(id: &str) -> AccountId {
    id.parse().unwrap()
}

/// Signs test quotes; the vault in these tests trusts it as it trusts 1Click on mainnet.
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

/// A fresh implicit account per quote, as 1Click hands out.
fn deposit_for(quote_id: &str) -> String {
    env::sha256_array(quote_id.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// ms since the epoch as "2026-11-08T13:13:49.310Z".
fn iso(ms: u64) -> String {
    let days = (ms / 86_400_000) as i64;
    let rest = ms % 86_400_000;
    // Howard Hinnant's civil_from_days
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    )
}

/// 1Click's flat fee for delivering to Hyperliquid, in 8-decimal units: 0.3153 USDC.
const WITHDRAW_FEE: u128 = 31_530_000;

/// What 1Click would sign for Alice's rescue, priced as 1Click prices it: the input in
/// 8 decimals, less the flat fee and a 1 bp fee, with a 1% slippage floor. Quoted 5 s before `now`.
fn quote_json(now: u64, token: &str, amount: u128, recipient: &str, deposit: &str) -> Value {
    let value = amount * 100;
    let amount_out = value.saturating_sub(WITHDRAW_FEE).saturating_sub(value / 10_000);
    json!({
        "amount": amount.to_string(),
        "amountIn": amount.to_string(),
        "amountOut": amount_out.to_string(),
        "withdrawFee": WITHDRAW_FEE.to_string(),
        "deadline": iso(now / 1_000_000 + 300_000),
        "depositAddress": deposit,
        "depositType": "ORIGIN_CHAIN",
        "destinationAsset": quote::HYPERLIQUID_USDC,
        "dry": false,
        "minAmountOut": amount_out.saturating_sub(amount).to_string(),
        "originAsset": format!("nep141:{token}"),
        "recipient": recipient,
        "recipientType": "DESTINATION_CHAIN",
        "refundTo": ALICE,
        "refundType": "ORIGIN_CHAIN",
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

/// The mocked chain keeps its storage between testing_env! calls; this starts it empty.
fn fresh_chain() {
    testing_env!(context(VAULT, ZERO, START).build());
    near_sdk::mock::with_mocked_blockchain(|chain| drop(chain.take_storage()));
}

fn as_(who: &str, deposit: NearToken, now: u64) {
    testing_env!(context(who, deposit, now).build());
}

/// Runs a callback as the vault itself, with the transfer's result.
fn callback(result: PromiseResult, now: u64) {
    testing_env!(
        context(VAULT, ZERO, now).build(),
        near_sdk::test_vm_config(),
        RuntimeFeesConfig::test(),
        Default::default(),
        vec![result],
    );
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
    }
}

/// A vault with Alice registered under the default policy and `reserve` USDC deposited.
fn vault_with(reserve: u128) -> Vault {
    fresh_chain();
    let mut vault = Vault::new(vec![acc(USDC), acc(WNEAR)], test_signer_key());
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy());
    if reserve > 0 {
        as_(USDC, ZERO, START);
        let _ = vault.ft_on_transfer(acc(ALICE), U128(reserve), String::new());
    }
    vault
}

fn rescue(vault: &mut Vault, now: u64, amount: u128, quote_id: &str) {
    rescue_with(vault, KEEPER, now, USDC, amount, HL, quote_id);
}

/// A rescue with an honest quote for exactly these arguments.
fn rescue_with(vault: &mut Vault, caller: &str, now: u64, token: &str, amount: u128, recipient: &str, quote_id: &str) {
    as_(caller, ZERO, now);
    let deposit = deposit_for(quote_id);
    let payload = quote_json(now, token, amount, recipient, &deposit).to_string();
    let signature = sign(&payload);
    let _ = vault.rescue(acc(ALICE), acc(token), U128(amount), acc(&deposit), recipient.into(), quote_id.into(), payload, signature);
}

/// A 3 USDC rescue to `deposit`, with whatever quote and signature the caller brings.
fn rescue_quoted(vault: &mut Vault, now: u64, deposit: &str, payload: &str, signature: &str) {
    as_(KEEPER, ZERO, now);
    let _ = vault.rescue(
        acc(ALICE),
        acc(USDC),
        U128(3 * USDC_1),
        acc(deposit),
        HL.into(),
        "corr-q".into(),
        payload.into(),
        signature.into(),
    );
}

/// The panic message of `work`, or None if it didn't panic.
fn refusal(work: impl FnOnce()) -> Option<String> {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let result = catch_unwind(AssertUnwindSafe(work));
    std::panic::set_hook(previous);
    result.err().map(|payload| {
        payload
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    })
}

fn reserve(vault: &Vault) -> u128 {
    vault.get_reserve(acc(ALICE))[&acc(USDC)].0
}

fn events() -> Vec<Value> {
    get_logs()
        .iter()
        .filter_map(|line| line.strip_prefix("EVENT_JSON:"))
        .map(|json| near_sdk::serde_json::from_str(json).unwrap())
        .collect()
}

// Setup and policy

#[test]
fn lists_each_token_once() {
    as_(VAULT, ZERO, START);
    let vault = Vault::new(vec![acc(USDC), acc(WNEAR), acc(USDC)], test_signer_key());
    assert_eq!(vault.get_tokens(), vec![acc(USDC), acc(WNEAR)]);
}

#[test]
#[should_panic(expected = "attach 0.05 NEAR the first time")]
fn first_policy_needs_the_registration_deposit() {
    as_(VAULT, ZERO, START);
    let mut vault = Vault::new(vec![acc(USDC)], test_signer_key());
    as_(ALICE, NearToken::from_millinear(49), START);
    vault.set_policy(policy());
}

#[test]
#[should_panic(expected = "attach 1 yoctoNEAR: only a full-access key may change a policy")]
fn changing_a_policy_needs_a_full_access_key() {
    let mut vault = vault_with(0);
    as_(ALICE, ZERO, START);
    vault.set_policy(PolicyInput { hl_address: OTHER_HL.into(), ..policy() });
}

#[test]
fn stores_the_address_in_lower_case_and_keeps_the_pause() {
    let mut vault = vault_with(0);
    as_(ALICE, ZERO, START);
    vault.pause();
    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.set_policy(PolicyInput { trigger: 1.4, ..policy() });
    let saved = vault.get_policy(acc(ALICE)).unwrap();
    assert_eq!(saved.hl_address, HL.to_ascii_lowercase());
    assert_eq!(saved.trigger, 1.4);
    assert!(saved.paused, "setting a policy must not unpause");
    assert_eq!(saved.keeper, acc(KEEPER));
    assert_eq!(saved.max_per_rescue, U128(25 * USDC_1));
}

#[test]
fn refuses_every_policy_out_of_range() {
    let bad: Vec<(&str, PolicyInput)> = vec![
        ("hl_address", PolicyInput { hl_address: "0x1234".into(), ..policy() }),
        ("hl_address", PolicyInput { hl_address: format!("1x{}", &HL[2..]), ..policy() }),
        ("hl_address", PolicyInput { hl_address: format!("0x{}g", &HL[2..41]), ..policy() }),
        ("warn", PolicyInput { warn: 1.29, ..policy() }),
        ("warn", PolicyInput { warn: 3.01, ..policy() }),
        ("warn", PolicyInput { warn: f64::NAN, ..policy() }),
        ("trigger must be from", PolicyInput { trigger: 1.19, ..policy() }),
        ("trigger must be from", PolicyInput { warn: 3.0, trigger: 2.51, ..policy() }),
        ("trigger must be below warn", PolicyInput { warn: 1.5, trigger: 1.5, ..policy() }),
        ("target", PolicyInput { target: 1.5, ..policy() }),
        ("target", PolicyInput { target: 4.01, ..policy() }),
        ("target", PolicyInput { target: f64::INFINITY, ..policy() }),
        ("max_per_rescue", PolicyInput { max_per_rescue: U128(0), ..policy() }),
        ("max_per_day", PolicyInput { max_per_day: U128(24 * USDC_1), ..policy() }),
        ("cooldown_sec", PolicyInput { cooldown_sec: 29, ..policy() }),
        ("cooldown_sec", PolicyInput { cooldown_sec: 3_601, ..policy() }),
    ];
    for (field, input) in bad {
        fresh_chain();
        let mut vault = Vault::new(vec![acc(USDC)], test_signer_key());
        as_(ALICE, REGISTRATION_DEPOSIT, START);
        let message = refusal(|| vault.set_policy(input.clone())).unwrap_or_else(|| panic!("accepted {input:?}"));
        assert!(message.contains(field), "{input:?} was refused with {message:?}, expected {field}");
    }
}

#[test]
fn accepts_the_edges_of_every_range() {
    let edges = [
        PolicyInput { warn: 3.0, trigger: 2.5, target: 4.0, cooldown_sec: 3_600, ..policy() },
        PolicyInput { warn: 1.3, trigger: 1.2, target: 1.21, cooldown_sec: 30, ..policy() },
        PolicyInput { max_per_day: U128(25 * USDC_1), ..policy() },
    ];
    for input in edges {
        fresh_chain();
        let mut vault = Vault::new(vec![acc(USDC)], test_signer_key());
        as_(ALICE, REGISTRATION_DEPOSIT, START);
        vault.set_policy(input.clone());
        assert_eq!(vault.get_policy(acc(ALICE)).unwrap().warn, input.warn);
    }
}

#[test]
fn lists_users_once_each_in_sign_up_order() {
    let mut vault = vault_with(0);
    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.set_policy(policy());
    as_("bob.near", REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy());
    assert_eq!(vault.get_users(None, None), vec![acc(ALICE), acc("bob.near")]);
    assert_eq!(vault.get_users(Some(1), Some(5)), vec![acc("bob.near")]);
    assert_eq!(vault.get_users(Some(5), None), Vec::<AccountId>::new());
}

#[test]
fn logs_policy_set() {
    as_(VAULT, ZERO, START);
    let mut vault = Vault::new(vec![acc(USDC)], test_signer_key());
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy());
    let event = &events()[0];
    assert_eq!(event["standard"], "lifeline");
    assert_eq!(event["version"], "1.0.0");
    assert_eq!(event["event"], "policy_set");
    assert_eq!(event["data"][0]["user"], ALICE);
    assert_eq!(event["data"][0]["hl_address"], HL.to_ascii_lowercase());
    assert_eq!(event["data"][0]["keeper"], KEEPER);
}

// Deposits

#[test]
fn credits_a_deposit_and_logs_it() {
    let mut vault = vault_with(10 * USDC_1);
    as_(USDC, ZERO, START);
    let unused = vault.ft_on_transfer(acc(ALICE), U128(5 * USDC_1), String::new());
    assert!(matches!(unused, PromiseOrValue::Value(U128(0))));
    assert_eq!(reserve(&vault), 15 * USDC_1);
    let event = &events()[0];
    assert_eq!(event["event"], "deposit");
    assert_eq!(event["data"][0], json!({ "user": ALICE, "token": USDC, "amount": "5000000" }));
}

#[test]
#[should_panic(expected = "UNKNOWN_TOKEN")]
fn refuses_a_token_not_on_the_list() {
    let mut vault = vault_with(0);
    as_("fake-usdc.near", ZERO, START);
    let _ = vault.ft_on_transfer(acc(ALICE), U128(USDC_1), String::new());
}

#[test]
#[should_panic(expected = "NO_POLICY: set a policy before depositing")]
fn refuses_a_deposit_from_someone_without_a_policy() {
    let mut vault = vault_with(0);
    as_(USDC, ZERO, START);
    let _ = vault.ft_on_transfer(acc("bob.near"), U128(USDC_1), String::new());
}

// Rescue

#[test]
fn rescue_takes_the_reserve_and_records_it() {
    let mut vault = vault_with(30 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    assert_eq!(reserve(&vault), 27 * USDC_1);
    let rescues = vault.get_rescues(acc(ALICE), None, None);
    assert_eq!(
        rescues,
        vec![RescueView {
            token: acc(USDC),
            amount: U128(3 * USDC_1),
            at: U64(START),
            quote_id: "corr-1".into(),
            deposit_address: acc(&deposit_for("corr-1")),
            recipient: HL.to_ascii_lowercase(),
            refunded: false,
        }]
    );
}

#[test]
fn rescue_logs_every_field_an_auditor_needs() {
    let mut vault = vault_with(30 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    let event = &events()[0];
    assert_eq!(event["event"], "rescue");
    assert_eq!(
        event["data"][0],
        json!({
            "user": ALICE,
            "token": USDC,
            "amount": "3000000",
            "recipient": HL.to_ascii_lowercase(),
            "quote_id": "corr-1",
            "deposit_address": deposit_for("corr-1"),
            "quote_hash": quote::signed_message(&quote_json(START, USDC, 3 * USDC_1, HL, &deposit_for("corr-1")).to_string()),
        })
    );
}

#[test]
fn only_the_users_own_keeper_can_rescue() {
    for caller in [ATTACKER, ALICE, VAULT] {
        let mut vault = vault_with(30 * USDC_1);
        let message = refusal(|| rescue_with(&mut vault, caller, START, USDC, 3 * USDC_1, HL, "corr-1")).unwrap();
        assert!(message.contains("NOT_KEEPER"), "{caller}: {message}");
        assert_eq!(reserve(&vault), 30 * USDC_1);
    }
}

#[test]
#[should_panic(expected = "RECIPIENT_MISMATCH")]
fn refuses_a_recipient_that_isnt_the_users_address() {
    let mut vault = vault_with(30 * USDC_1);
    rescue_with(&mut vault, KEEPER, START, USDC, 3 * USDC_1, OTHER_HL, "corr-1");
}

#[test]
fn compares_the_recipient_in_lower_case() {
    let mut vault = vault_with(30 * USDC_1);
    rescue_with(&mut vault, KEEPER, START, USDC, 3 * USDC_1, &HL.to_ascii_uppercase().replace("0X", "0x"), "corr-1");
    assert_eq!(reserve(&vault), 27 * USDC_1);
}

#[test]
#[should_panic(expected = "OVER_PER_RESCUE")]
fn refuses_more_than_the_per_rescue_cap() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 25 * USDC_1 + 1, "corr-1");
}

#[test]
fn refuses_more_than_the_daily_cap() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 25 * USDC_1, "corr-1");
    rescue(&mut vault, START + 3 * MINUTE_NS, 25 * USDC_1, "corr-2");
    let message = refusal(|| rescue(&mut vault, START + 6 * MINUTE_NS, 2 * USDC_1, "corr-3")).unwrap();
    assert!(message.contains("OVER_DAILY"), "{message}");
    assert_eq!(reserve(&vault), 50 * USDC_1);
}

#[test]
fn the_daily_window_rolls_over() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 25 * USDC_1, "corr-1");
    rescue(&mut vault, START + 3 * MINUTE_NS, 25 * USDC_1, "corr-2");
    // 24 h after the first, only the second still counts.
    let message = refusal(|| rescue(&mut vault, START + DAY_NS - 1, 25 * USDC_1, "corr-3")).unwrap();
    assert!(message.contains("OVER_DAILY"), "{message}");
    rescue(&mut vault, START + DAY_NS, 25 * USDC_1, "corr-3");
    assert_eq!(reserve(&vault), 25 * USDC_1);
}

#[test]
fn enforces_the_cooldown() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    let message = refusal(|| rescue(&mut vault, START + 120 * SEC_NS - 1, 3 * USDC_1, "corr-2")).unwrap();
    assert!(message.contains("COOLDOWN"), "{message}");
    rescue(&mut vault, START + 120 * SEC_NS, 3 * USDC_1, "corr-2");
    assert_eq!(reserve(&vault), 94 * USDC_1);
}

#[test]
fn a_paused_user_cant_be_rescued_until_they_unpause() {
    let mut vault = vault_with(30 * USDC_1);
    as_(ALICE, ZERO, START);
    vault.pause();
    let message = refusal(|| rescue(&mut vault, START, 3 * USDC_1, "corr-1")).unwrap();
    assert!(message.contains("PAUSED"), "{message}");

    as_(ALICE, ZERO, START);
    let message = refusal(|| vault.unpause()).unwrap();
    assert!(message.contains("yocto"), "unpausing must need a full-access key: {message}");

    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.unpause();
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    assert_eq!(reserve(&vault), 27 * USDC_1);
}

#[test]
fn logs_pause_and_unpause() {
    let mut vault = vault_with(0);
    as_(ALICE, ZERO, START);
    vault.pause();
    assert_eq!(events()[0]["data"][0], json!({ "user": ALICE, "paused": true }));
    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.unpause();
    assert_eq!(events()[0]["data"][0], json!({ "user": ALICE, "paused": false }));
}

#[test]
#[should_panic(expected = "INSUFFICIENT_RESERVE")]
fn refuses_more_than_the_reserve_holds() {
    let mut vault = vault_with(2 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
}

#[test]
#[should_panic(expected = "UNKNOWN_TOKEN")]
fn refuses_to_rescue_with_a_token_not_on_the_list() {
    let mut vault = vault_with(30 * USDC_1);
    rescue_with(&mut vault, KEEPER, START, "fake-usdc.near", 3 * USDC_1, HL, "corr-1");
}

#[test]
fn refuses_a_reused_deposit_address_or_a_missing_quote_id() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    // The same quote again: same deposit address, so paying it twice is refused.
    let message = refusal(|| rescue(&mut vault, START + DAY_NS, 3 * USDC_1, "corr-1")).unwrap();
    assert!(message.contains("DEPOSIT_REUSED"), "{message}");
    let message = refusal(|| rescue(&mut vault, START + DAY_NS, 3 * USDC_1, "")).unwrap();
    assert!(message.contains("BAD_QUOTE_ID"), "{message}");
    let message = refusal(|| rescue(&mut vault, START + DAY_NS, 3 * USDC_1, &"x".repeat(129))).unwrap();
    assert!(message.contains("BAD_QUOTE_ID"), "{message}");
}

#[test]
#[should_panic(expected = "NO_POLICY")]
fn refuses_a_user_with_no_policy() {
    let mut vault = vault_with(0);
    as_(KEEPER, ZERO, START);
    let _ = vault.rescue(acc("bob.near"), acc(USDC), U128(USDC_1), acc(&deposit_for("corr-1")), HL.into(), "corr-1".into(), "{}".into(), "x".into());
}

#[test]
#[should_panic(expected = "attach at least 60 Tgas")]
fn refuses_too_little_gas_to_refund_a_failed_transfer() {
    let mut vault = vault_with(30 * USDC_1);
    let mut low = context(KEEPER, ZERO, START);
    low.prepaid_gas(Gas::from_tgas(59));
    testing_env!(low.build());
    let _ = vault.rescue(acc(ALICE), acc(USDC), U128(USDC_1), acc(&deposit_for("corr-1")), HL.into(), "corr-1".into(), "{}".into(), "x".into());
}

// The transfer's outcome

#[test]
fn a_transfer_that_lands_keeps_the_rescue() {
    let mut vault = vault_with(30 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    callback(PromiseResult::Successful(vec![]), START);
    assert!(vault.on_rescue_transfer(acc(ALICE), 0));
    assert_eq!(reserve(&vault), 27 * USDC_1);
    assert!(!vault.get_rescues(acc(ALICE), None, None)[0].refunded);
}

#[test]
fn a_failed_transfer_is_refunded_and_frees_the_limits() {
    let mut vault = vault_with(100 * USDC_1);
    rescue(&mut vault, START, 25 * USDC_1, "corr-1");
    callback(PromiseResult::Failed, START);
    assert!(!vault.on_rescue_transfer(acc(ALICE), 0));
    assert_eq!(reserve(&vault), 100 * USDC_1);
    assert!(vault.get_rescues(acc(ALICE), None, None)[0].refunded);
    assert_eq!(
        events()[0]["data"][0],
        json!({ "user": ALICE, "token": USDC, "amount": "25000000", "quote_id": "corr-1" })
    );
    assert_eq!(events()[0]["event"], "rescue_refunded");

    // No money moved, so neither the cooldown nor the daily cap holds the next one back.
    rescue(&mut vault, START + SEC_NS, 25 * USDC_1, "corr-2");
    rescue(&mut vault, START + 3 * MINUTE_NS, 25 * USDC_1, "corr-3");
    assert_eq!(reserve(&vault), 50 * USDC_1);
}

#[test]
#[should_panic(expected = "already refunded")]
fn a_rescue_can_only_be_refunded_once() {
    let mut vault = vault_with(30 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    callback(PromiseResult::Failed, START);
    vault.on_rescue_transfer(acc(ALICE), 0);
    callback(PromiseResult::Failed, START);
    vault.on_rescue_transfer(acc(ALICE), 0);
}

// Withdraw

#[test]
fn withdraw_takes_from_the_reserve_and_a_failed_transfer_puts_it_back() {
    let mut vault = vault_with(30 * USDC_1);
    as_(ALICE, NearToken::from_yoctonear(1), START);
    let _ = vault.withdraw(acc(USDC), U128(10 * USDC_1));
    assert_eq!(reserve(&vault), 20 * USDC_1);
    assert_eq!(events()[0]["data"][0], json!({ "user": ALICE, "token": USDC, "amount": "10000000" }));

    callback(PromiseResult::Failed, START);
    assert!(!vault.on_withdraw_transfer(acc(ALICE), acc(USDC), U128(10 * USDC_1)));
    assert_eq!(reserve(&vault), 30 * USDC_1);
    assert_eq!(events()[0]["event"], "withdraw_refunded");

    callback(PromiseResult::Successful(vec![]), START);
    assert!(vault.on_withdraw_transfer(acc(ALICE), acc(USDC), U128(10 * USDC_1)));
    assert_eq!(reserve(&vault), 30 * USDC_1);
}

#[test]
#[should_panic(expected = "Requires attached deposit of exactly 1 yoctoNEAR")]
fn withdraw_needs_a_full_access_key() {
    let mut vault = vault_with(30 * USDC_1);
    as_(ALICE, ZERO, START);
    let _ = vault.withdraw(acc(USDC), U128(USDC_1));
}

#[test]
#[should_panic(expected = "INSUFFICIENT_RESERVE")]
fn withdraw_cant_take_more_than_the_reserve() {
    let mut vault = vault_with(30 * USDC_1);
    as_(ALICE, NearToken::from_yoctonear(1), START);
    let _ = vault.withdraw(acc(USDC), U128(30 * USDC_1 + 1));
}

#[test]
fn a_user_can_only_withdraw_their_own_reserve() {
    let mut vault = vault_with(30 * USDC_1);
    as_(ATTACKER, NearToken::from_yoctonear(1), START);
    let message = refusal(|| {
        let _ = vault.withdraw(acc(USDC), U128(USDC_1));
    })
    .unwrap();
    assert!(message.contains("INSUFFICIENT_RESERVE"), "{message}");
    assert_eq!(reserve(&vault), 30 * USDC_1);
}

// Views

#[test]
fn reports_every_listed_token_in_the_reserve() {
    let vault = vault_with(30 * USDC_1);
    let reserve = vault.get_reserve(acc(ALICE));
    assert_eq!(reserve.len(), 2);
    assert_eq!(reserve[&acc(USDC)], U128(30 * USDC_1));
    assert_eq!(reserve[&acc(WNEAR)], U128(0));
    assert_eq!(vault.get_reserve(acc("nobody.near"))[&acc(USDC)], U128(0));
}

#[test]
fn pages_through_rescues_oldest_first() {
    let mut vault = vault_with(100 * USDC_1);
    for i in 0..3u64 {
        rescue(&mut vault, START + i * 3 * MINUTE_NS, 2 * USDC_1, &format!("corr-{i}"));
    }
    let ids = |from, limit| -> Vec<String> {
        vault.get_rescues(acc(ALICE), from, limit).into_iter().map(|r| r.quote_id).collect()
    };
    assert_eq!(ids(None, None), ["corr-0", "corr-1", "corr-2"]);
    assert_eq!(ids(Some(1), Some(1)), ["corr-1"]);
    assert_eq!(ids(Some(3), None), Vec::<String>::new());
    assert_eq!(ids(None, Some(500)).len(), 3);
    assert!(vault.get_rescues(acc("nobody.near"), None, None).is_empty());
}

// The quote, checked on chain

/// The real non-dry quote 1Click signed on 2026-11-06, and the text it signed.
fn real_quote() -> (String, String, Value) {
    let fixture: Value = near_sdk::serde_json::from_str(include_str!("../tests/fixtures/quote-real.json")).unwrap();
    let payload = fixture["payload"].as_str().unwrap().to_string();
    let signature = fixture["signature"].as_str().unwrap().to_string();
    let fields: Value = near_sdk::serde_json::from_str(&payload).unwrap();
    (payload, signature, fields)
}

/// A mainnet-shaped vault trusting 1Click's real key, with the quote's refund account
/// (wrap.near) as the user and the quote's recipient as their Hyperliquid address.
fn real_quote_vault(fields: &Value) -> (Vault, u64) {
    fresh_chain();
    let mut vault = Vault::new(vec![acc(MAINNET_USDC)], ONE_CLICK_KEY.into());
    let user = fields["refundTo"].as_str().unwrap();
    as_(user, REGISTRATION_DEPOSIT, START);
    vault.set_policy(PolicyInput { hl_address: fields["recipient"].as_str().unwrap().into(), ..policy() });
    as_(MAINNET_USDC, ZERO, START);
    let _ = vault.ft_on_transfer(acc(user), U128(20 * USDC_1), String::new());
    let quoted_ms = quote::iso_to_ms(fields["timestamp"].as_str().unwrap()).unwrap();
    (vault, (quoted_ms + 5_000) * 1_000_000)
}

fn real_rescue(vault: &mut Vault, fields: &Value, now: u64, deposit: &str, payload: &str, signature: &str) {
    as_(KEEPER, ZERO, now);
    let _ = vault.rescue(
        acc(fields["refundTo"].as_str().unwrap()),
        acc(MAINNET_USDC),
        U128(5 * USDC_1),
        acc(deposit),
        fields["recipient"].as_str().unwrap().into(),
        "real".into(),
        payload.into(),
        signature.into(),
    );
}

#[test]
fn accepts_a_real_quote_signed_by_1click() {
    let (payload, signature, fields) = real_quote();
    let (mut vault, now) = real_quote_vault(&fields);
    real_rescue(&mut vault, &fields, now, fields["depositAddress"].as_str().unwrap(), &payload, &signature);
    let user = acc(fields["refundTo"].as_str().unwrap());
    assert_eq!(vault.get_reserve(user.clone())[&acc(MAINNET_USDC)], U128(15 * USDC_1));
    assert_eq!(vault.get_rescues(user, None, None)[0].deposit_address.as_str(), fields["depositAddress"].as_str().unwrap());
}

#[test]
fn a_hacked_keeper_cant_send_a_real_quote_to_its_own_address() {
    // The review's attack: the right recipient string, a genuine quote, and the attacker's address.
    let (payload, signature, fields) = real_quote();
    let (mut vault, now) = real_quote_vault(&fields);
    let message = refusal(|| real_rescue(&mut vault, &fields, now, ATTACKER_DEPOSIT, &payload, &signature)).unwrap();
    assert!(message.contains("BAD_QUOTE") && message.contains("deposit address"), "{message}");
}

#[test]
fn refuses_a_real_quote_edited_after_1click_signed_it() {
    let (payload, signature, fields) = real_quote();
    let (mut vault, now) = real_quote_vault(&fields);
    let edited = payload.replace(fields["depositAddress"].as_str().unwrap(), ATTACKER_DEPOSIT);
    let message = refusal(|| real_rescue(&mut vault, &fields, now, ATTACKER_DEPOSIT, &edited, &signature)).unwrap();
    assert!(message.contains("1Click didn't sign this quote"), "{message}");
}

#[test]
fn refuses_a_real_quote_more_than_two_minutes_old() {
    let (payload, signature, fields) = real_quote();
    let (mut vault, now) = real_quote_vault(&fields);
    let late = now + 120 * SEC_NS;
    let message = refusal(|| real_rescue(&mut vault, &fields, late, fields["depositAddress"].as_str().unwrap(), &payload, &signature)).unwrap();
    assert!(message.contains("more than 2 minutes old"), "{message}");
}

#[test]
fn refuses_a_quote_signed_by_anyone_but_the_quote_signer() {
    let mut vault = vault_with(30 * USDC_1);
    let deposit = deposit_for("forged");
    let payload = quote_json(START, USDC, 3 * USDC_1, HL, &deposit).to_string();
    let forged = sign_with(&SigningKey::from_bytes(&[9u8; 32]), &payload);
    for signature in [forged.as_str(), "", "ed25519:notbase58!", "ed25519:3"] {
        let message = refusal(|| rescue_quoted(&mut vault, START, &deposit, &payload, signature)).unwrap();
        assert!(message.contains("1Click didn't sign this quote"), "{signature}: {message}");
    }
    assert_eq!(reserve(&vault), 30 * USDC_1);
}

#[test]
fn refuses_a_quote_that_doesnt_fit_the_rescue() {
    let deposit = deposit_for("q");
    let cases: Vec<(&str, Box<dyn Fn(&mut Value)>)> = vec![
        ("dry run", Box::new(|q| q["dry"] = json!(true))),
        ("dry run", Box::new(|q| drop(q.as_object_mut().unwrap().remove("dry")))),
        ("destination chain", Box::new(|q| q["recipientType"] = json!("INTENTS"))),
        ("destination chain", Box::new(|q| q["swapType"] = json!("EXACT_OUTPUT"))),
        ("doesn't take this token", Box::new(|q| q["originAsset"] = json!("nep141:wrap.near"))),
        ("perps USDC", Box::new(|q| q["destinationAsset"] = json!("1cs_v1:hypercore:erc20:0x1"))),
        ("amount", Box::new(|q| q["amountIn"] = json!("2999999"))),
        ("amount", Box::new(|q| q["amount"] = json!("3000001"))),
        ("refund", Box::new(|q| q["refundTo"] = json!(ATTACKER))),
        ("someone other", Box::new(|q| q["recipient"] = json!(OTHER_HL))),
        ("deposit address", Box::new(|q| q["depositAddress"] = json!(ATTACKER_DEPOSIT))),
        ("slippage", Box::new(|q| q["slippageTolerance"] = json!(101))),
        ("slippage", Box::new(|q| drop(q.as_object_mut().unwrap().remove("slippageTolerance")))),
        ("time can't be read", Box::new(|q| q["timestamp"] = json!("yesterday"))),
        ("future", Box::new(|q| q["timestamp"] = json!(iso(START / 1_000_000 + 31_000)))),
        // An app fee isn't in the signed text, but it lowers amountOut, which is.
        ("delivers too little", Box::new(|q| q["amountOut"] = json!("255000000"))),
        ("slippage floor", Box::new(|q| q["minAmountOut"] = json!("200000000"))),
        ("flat fee", Box::new(|q| {
            q["withdrawFee"] = json!("100000001");
            q["amountOut"] = json!("199969999");
        })),
        ("amounts can't be read", Box::new(|q| q["amountOut"] = json!("lots"))),
        ("amounts can't be read", Box::new(|q| drop(q.as_object_mut().unwrap().remove("withdrawFee")))),
        ("refunds", Box::new(|q| q["refundType"] = json!("INTENTS"))),
        ("redirect", Box::new(|q| q["virtualChainRecipient"] = json!(ATTACKER))),
        ("redirect", Box::new(|q| q["virtualChainRefundRecipient"] = json!(ATTACKER))),
        ("redirect", Box::new(|q| q["customRecipientMsg"] = json!("send to attacker"))),
        ("redirect", Box::new(|q| q["depositMemo"] = json!("123"))),
    ];
    for (reason, change) in cases {
        let mut vault = vault_with(30 * USDC_1);
        let mut quote = quote_json(START, USDC, 3 * USDC_1, HL, &deposit);
        change(&mut quote);
        let payload = quote.to_string();
        let message = refusal(|| rescue_quoted(&mut vault, START, &deposit, &payload, &sign(&payload))).unwrap();
        assert!(message.contains("BAD_QUOTE") && message.contains(reason), "expected {reason}: {message}");
        assert_eq!(reserve(&vault), 30 * USDC_1);
    }
}

#[test]
fn refuses_a_rescue_so_small_the_flat_fee_eats_a_fifth_of_it() {
    let mut vault = vault_with(30 * USDC_1);
    let message = refusal(|| rescue(&mut vault, START, 1_500_000, "small")).unwrap();
    assert!(message.contains("BAD_QUOTE") && message.contains("a fifth"), "{message}");
    rescue(&mut vault, START, 2 * USDC_1, "big-enough");
    assert_eq!(reserve(&vault), 28 * USDC_1);
}

#[test]
fn logs_the_hash_of_the_signed_quote_so_auditors_can_match_it() {
    let mut vault = vault_with(30 * USDC_1);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    let deposit = deposit_for("corr-1");
    let payload = quote_json(START, USDC, 3 * USDC_1, HL, &deposit).to_string();
    assert_eq!(events()[0]["data"][0]["quote_hash"], quote::signed_message(&payload));
}

#[test]
fn refuses_a_quote_that_isnt_json() {
    let mut vault = vault_with(30 * USDC_1);
    let deposit = deposit_for("q");
    let message = refusal(|| rescue_quoted(&mut vault, START, &deposit, "not json", &sign("not json"))).unwrap();
    assert!(message.contains("isn't JSON"), "{message}");
}

#[test]
fn accepts_a_quote_a_little_ahead_of_block_time() {
    let mut vault = vault_with(30 * USDC_1);
    let deposit = deposit_for("q");
    let mut quote = quote_json(START, USDC, 3 * USDC_1, HL, &deposit);
    quote["timestamp"] = json!(iso(START / 1_000_000 + 29_000));
    let payload = quote.to_string();
    rescue_quoted(&mut vault, START, &deposit, &payload, &sign(&payload));
    assert_eq!(reserve(&vault), 27 * USDC_1);
}

#[test]
fn rescues_pay_in_the_first_token_only_so_the_caps_mean_one_thing() {
    let mut vault = vault_with(30 * USDC_1);
    as_(WNEAR, ZERO, START);
    let _ = vault.ft_on_transfer(acc(ALICE), U128(10u128.pow(24)), String::new());
    let message = refusal(|| rescue_with(&mut vault, KEEPER, START, WNEAR, 1, HL, "w")).unwrap();
    assert!(message.contains("UNKNOWN_TOKEN"), "{message}");
    assert_eq!(vault.get_reserve(acc(ALICE))[&acc(WNEAR)], U128(10u128.pow(24)));
}

#[test]
fn allows_at_most_200_rescues_in_24_hours() {
    fresh_chain();
    let mut vault = Vault::new(vec![acc(USDC)], test_signer_key());
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(PolicyInput { max_per_rescue: U128(2 * USDC_1), max_per_day: U128(1_000 * USDC_1), cooldown_sec: 30, ..policy() });
    as_(USDC, ZERO, START);
    let _ = vault.ft_on_transfer(acc(ALICE), U128(1_000 * USDC_1), String::new());
    for i in 0..MAX_WINDOW_SCAN as u64 {
        rescue(&mut vault, START + i * 30 * SEC_NS, 2 * USDC_1, &format!("n{i}"));
    }
    assert_eq!(vault.get_rescue_count(acc(ALICE)), MAX_WINDOW_SCAN);
    let next = START + u64::from(MAX_WINDOW_SCAN) * 30 * SEC_NS;
    let message = refusal(|| rescue(&mut vault, next, 2 * USDC_1, "one-too-many")).unwrap();
    assert!(message.contains("too many rescues"), "{message}");
}

#[test]
fn shows_its_configuration_and_rescue_count() {
    let mut vault = vault_with(30 * USDC_1);
    assert_eq!(
        vault.get_config(),
        Config {
            tokens: vec![acc(USDC), acc(WNEAR)],
            rescue_token: acc(USDC),
            quote_signer: test_signer_key(),
            destination_asset: quote::HYPERLIQUID_USDC.into(),
            max_quote_age_sec: 120,
        }
    );
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 0);
    rescue(&mut vault, START, 3 * USDC_1, "corr-1");
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 1);
    assert_eq!(vault.get_rescue_count(acc("nobody.near")), 0);
}

#[test]
#[should_panic(expected = "quote_signer must be an ed25519 public key")]
fn refuses_a_signer_that_isnt_a_key() {
    fresh_chain();
    let _ = Vault::new(vec![acc(USDC)], "ed25519:short".into());
}

#[test]
fn reads_1click_timestamps() {
    assert_eq!(quote::iso_to_ms("1970-01-01T00:00:00.000Z"), Some(0));
    assert_eq!(quote::iso_to_ms("2026-11-06T08:14:28.581Z"), Some(1_793_952_868_581));
    assert_eq!(quote::iso_to_ms("2026-11-06T08:14:28Z"), Some(1_793_952_868_000));
    assert_eq!(quote::iso_to_ms("2026-11-06T08:14:28.5Z"), Some(1_793_952_868_500));
    assert_eq!(quote::iso_to_ms("2024-02-29T12:00:00.000Z"), Some(1_709_208_000_000));
    for bad in ["2026-11-06 08:14:28Z", "2026-13-06T08:14:28Z", "2026-11-06T08:14:28.581", "2026-11-06T08:14:28.Z", "soon"] {
        assert_eq!(quote::iso_to_ms(bad), None, "{bad}");
    }
    assert_eq!(iso(1_793_952_868_581), "2026-11-06T08:14:28.581Z");
}

// ---- check_rescue on its own (C1): it judges, changes nothing and never panics ----

fn request(now: u64, amount: u128, recipient: &str, quote_id: &str) -> RescueRequest {
    let deposit = deposit_for(quote_id);
    let quote = quote_json(now, USDC, amount, recipient, &deposit).to_string();
    let signature = sign(&quote);
    RescueRequest {
        user: acc(ALICE),
        token: acc(USDC),
        amount: U128(amount),
        deposit_address: acc(&deposit),
        recipient: recipient.into(),
        quote_id: quote_id.into(),
        quote,
        signature,
    }
}

#[test]
fn check_rescue_approves_without_changing_anything() {
    let vault = vault_with(10 * USDC_1);
    as_(KEEPER, ZERO, START + MINUTE_NS);
    let approved = vault.check_rescue(&request(START + MINUTE_NS, 3 * USDC_1, HL, "c1-ok"), Some(&acc(KEEPER)));
    assert!(approved.is_ok());
    assert_eq!(reserve(&vault), 10 * USDC_1);
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 0);
}

#[test]
fn check_rescue_returns_the_refusal_rescue_would_panic_with() {
    let vault = vault_with(10 * USDC_1);
    as_(KEEPER, ZERO, START + MINUTE_NS);
    let now = START + MINUTE_NS;
    let refused = |r: RescueRequest, caller: Option<&str>| vault.check_rescue(&r, caller.map(acc).as_ref()).err();
    assert_eq!(refused(request(now, 3 * USDC_1, OTHER_HL, "c1-a"), Some(KEEPER)).as_deref(), Some("RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address"));
    assert_eq!(refused(request(now, 26 * USDC_1, HL, "c1-b"), Some(KEEPER)).as_deref(), Some("OVER_PER_RESCUE: over this user's limit per rescue"));
    assert_eq!(refused(request(now, 3 * USDC_1, HL, "c1-c"), Some(ATTACKER)).as_deref(), Some("NOT_KEEPER: only the keeper this user chose can rescue"));
    assert_eq!(refused(request(now, 11 * USDC_1, HL, "c1-d"), Some(KEEPER)).as_deref(), Some("INSUFFICIENT_RESERVE: the reserve holds less than that"));
    let mut forged = request(now, 3 * USDC_1, HL, "c1-e");
    forged.signature = sign("something else");
    assert_eq!(refused(forged, Some(KEEPER)).as_deref(), Some("BAD_QUOTE: 1Click didn't sign this quote"));
    assert_eq!(reserve(&vault), 10 * USDC_1);
}

#[test]
fn check_rescue_without_a_caller_judges_everything_but_the_keeper() {
    let vault = vault_with(10 * USDC_1);
    as_(ATTACKER, ZERO, START + MINUTE_NS);
    let now = START + MINUTE_NS;
    assert!(vault.check_rescue(&request(now, 3 * USDC_1, HL, "c1-f"), None).is_ok());
    assert_eq!(
        vault.check_rescue(&request(now, 3 * USDC_1, OTHER_HL, "c1-g"), None).err().as_deref(),
        Some("RECIPIENT_MISMATCH: the recipient isn't this user's Hyperliquid address")
    );
}

// ---- C2: the v2-beta init arguments ----

fn poke_setup() -> program::PokeSetup {
    let sha256 = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b".to_string();
    program::PokeSetup {
        outlayer: acc("outlayer.testnet"),
        program: program::Program {
            urls: vec![format!("https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/{sha256}.wasm")],
            sha256,
            build_target: program::BUILD_TARGET.into(),
        },
        limits: program::Limits { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
        hl_api: program::HL_API_TESTNET.into(),
        secrets_ref: Some(program::SecretsRef { account_id: acc("lifeline-team.testnet"), profile: "stand-in".into() }),
        poke_min_deposit: U128(30_000_000_000_000_000_000_000),
    }
}

#[test]
fn a_v2_vault_keeps_its_program_and_still_works_as_v1() {
    fresh_chain();
    let mut vault = Vault::new_with_program(vec![acc(USDC)], test_signer_key(), poke_setup());
    assert_eq!(vault.get_program(), Some(poke_setup()));
    assert_eq!(vault.get_config().tokens, vec![acc(USDC)]);
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(policy());
    as_(USDC, ZERO, START);
    let _ = vault.ft_on_transfer(acc(ALICE), U128(10 * USDC_1), String::new());
    rescue(&mut vault, START + MINUTE_NS, 3 * USDC_1, "v2-r1");
    assert_eq!(reserve(&vault), 7 * USDC_1);
}

#[test]
fn a_v1_vault_has_no_program() {
    assert_eq!(vault_with(0).get_program(), None);
}

#[test]
fn a_bad_setup_is_refused_at_init() {
    fresh_chain();
    let bad = program::PokeSetup { hl_api: "https://attacker.example".into(), ..poke_setup() };
    let why = refusal(|| drop(Vault::new_with_program(vec![acc(USDC)], test_signer_key(), bad)));
    let why = why.unwrap_or_default();
    assert!(why.contains("BAD_SETUP: hl_api must be"), "{why}");
}

// ---- C7: allow_poke, optional and off unless asked for ----

#[test]
fn allow_poke_is_off_unless_the_policy_asks_for_it() {
    let mut vault = vault_with(0);
    assert!(!vault.get_policy(acc(ALICE)).unwrap().allow_poke);
    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.set_policy(PolicyInput { allow_poke: Some(true), ..policy() });
    assert!(vault.get_policy(acc(ALICE)).unwrap().allow_poke);
    // A policy that leaves it out turns it off again: what the user signs is the whole policy.
    as_(ALICE, NearToken::from_yoctonear(1), START);
    vault.set_policy(policy());
    assert!(!vault.get_policy(acc(ALICE)).unwrap().allow_poke);
}

#[test]
fn allow_poke_is_per_user_and_parses_from_json() {
    let mut vault = vault_with(0);
    as_(ATTACKER, REGISTRATION_DEPOSIT, START);
    let from_json: PolicyInput = near_sdk::serde_json::from_value(json!({
        "hl_address": OTHER_HL, "keeper": KEEPER, "warn": 1.8, "trigger": 1.5, "target": 2.0,
        "max_per_rescue": "25000000", "max_per_day": "50000000", "cooldown_sec": 120, "allow_poke": true
    }))
    .unwrap();
    vault.set_policy(from_json);
    assert!(vault.get_policy(acc(ATTACKER)).unwrap().allow_poke);
    assert!(!vault.get_policy(acc(ALICE)).unwrap().allow_poke);
    let without: PolicyInput = near_sdk::serde_json::from_value(json!({
        "hl_address": HL, "keeper": KEEPER, "warn": 1.8, "trigger": 1.5, "target": 2.0,
        "max_per_rescue": "25000000", "max_per_day": "50000000", "cooldown_sec": 120
    }))
    .unwrap();
    assert_eq!(without.allow_poke, None);
}

// ---- C3: poke's pre-checks, the program's input and OutLayer's arguments ----

const POKER: &str = "poker.near";
const POKE_DEPOSIT: NearToken = NearToken::from_millinear(30);

fn testnet_setup() -> program::PokeSetup {
    let sha256 = "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b".to_string();
    program::PokeSetup {
        outlayer: acc("outlayer.testnet"),
        program: program::Program {
            urls: vec![format!("https://test.fastfs.io/lifeline-team.testnet/outlayer.testnet/{sha256}.wasm")],
            sha256,
            build_target: program::BUILD_TARGET.into(),
        },
        limits: program::Limits { max_instructions: 2_000_000_000, max_memory_mb: 128, max_execution_seconds: 30 },
        hl_api: program::HL_API_TESTNET.into(),
        secrets_ref: Some(program::SecretsRef { account_id: acc("lifeline-team.testnet"), profile: "stand-in".into() }),
        poke_min_deposit: U128(POKE_DEPOSIT.as_yoctonear()),
    }
}

/// A v2 vault, Alice opted in with `reserve` USDC, ready to be poked.
fn pokeable(reserve: u128, allow: bool) -> Vault {
    fresh_chain();
    let mut vault = Vault::new_with_program(vec![acc(USDC)], test_signer_key(), testnet_setup());
    as_(ALICE, REGISTRATION_DEPOSIT, START);
    vault.set_policy(PolicyInput { allow_poke: Some(allow), ..policy() });
    if reserve > 0 {
        as_(USDC, ZERO, START);
        let _ = vault.ft_on_transfer(acc(ALICE), U128(reserve), String::new());
    }
    vault
}

fn as_poker(deposit: NearToken, now: u64, gas: u64, block: u64) {
    testing_env!(context(POKER, deposit, now).prepaid_gas(Gas::from_tgas(gas)).block_height(block).build());
}

fn poke_refusal(vault: &mut Vault, deposit: NearToken, now: u64, gas: u64, block: u64, mirror: Option<u8>) -> Option<String> {
    as_poker(deposit, now, gas, block);
    refusal(|| drop(vault.poke(acc(ALICE), mirror)))
}

#[test]
fn a_poke_that_passes_is_recorded_and_logged() {
    let mut vault = pokeable(10 * USDC_1, true);
    assert_eq!(poke_refusal(&mut vault, POKE_DEPOSIT, START + MINUTE_NS, 300, 100, None), None);
    let pending = vault.get_pending_poke(acc(ALICE)).unwrap();
    assert_eq!(pending["caller"], POKER);
    assert_eq!(pending["nonce"], "0");
    let poke = events().into_iter().find(|e| e["event"] == "poke").unwrap();
    assert_eq!(poke["data"][0]["max_amount"], "10000000");
}

#[test]
fn every_poke_refusal_has_its_code() {
    let now = START + MINUTE_NS;
    // Under the mocked chain `env::panic_str` arrives wrapped as `…panic_msg: "CODE: …"`.
    let code = |r: Option<String>| {
        let message = r.unwrap_or_default();
        let message = message.split("panic_msg: \"").nth(1).unwrap_or(&message).to_string();
        message.split(':').next().unwrap_or_default().to_string()
    };

    // A v1 vault can't be poked at all.
    let mut v1 = vault_with(10 * USDC_1);
    assert_eq!(code(poke_refusal(&mut v1, POKE_DEPOSIT, now, 300, 100, None)), "NOT_POKEABLE");

    let mut vault = pokeable(10 * USDC_1, true);
    assert_eq!(code(poke_refusal(&mut vault, POKE_DEPOSIT, now, 300, 100, Some(1))), "BAD_MIRROR");
    assert_eq!(code(poke_refusal(&mut vault, NearToken::from_millinear(29), now, 300, 100, None)), "DEPOSIT_TOO_SMALL");
    assert_eq!(code(poke_refusal(&mut vault, POKE_DEPOSIT, now, 299, 100, None)), "NOT_ENOUGH_GAS");

    as_poker(POKE_DEPOSIT, now, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    assert_eq!(code(poke_refusal(&mut vault, POKE_DEPOSIT, now + 40 * SEC_NS, 300, 300, None)), "POKE_IN_FLIGHT");
    // 400 blocks later the pending poke counts as gone; within 30 s of the last one it's still too soon.
    let mut quick = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, now, 300, 100);
    let _ = quick.poke(acc(ALICE), None);
    assert_eq!(code(poke_refusal(&mut quick, POKE_DEPOSIT, now + 10 * SEC_NS, 300, 600, None)), "POKE_TOO_SOON");
    assert_eq!(poke_refusal(&mut quick, POKE_DEPOSIT, now + 31 * SEC_NS, 300, 600, None), None);

    let mut off = pokeable(10 * USDC_1, false);
    assert_eq!(code(poke_refusal(&mut off, POKE_DEPOSIT, now, 300, 100, None)), "NOT_OPTED_IN");

    let mut paused = pokeable(10 * USDC_1, true);
    as_(ALICE, ZERO, START);
    paused.pause();
    assert_eq!(code(poke_refusal(&mut paused, POKE_DEPOSIT, now, 300, 100, None)), "PAUSED");

    let mut poor = pokeable(USDC_1, true);
    assert_eq!(code(poke_refusal(&mut poor, POKE_DEPOSIT, now, 300, 100, None)), "INSUFFICIENT_RESERVE");

    let mut nobody = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, now, 300, 100);
    assert_eq!(code(refusal(|| drop(nobody.poke(acc(ATTACKER), None)))), "NO_POLICY");

    // After a rescue: the cooldown, then the daily cap.
    let mut busy = pokeable(100 * USDC_1, true);
    rescue(&mut busy, START, 25 * USDC_1, "c3-a");
    assert_eq!(code(poke_refusal(&mut busy, POKE_DEPOSIT, START + 60 * SEC_NS, 300, 100, None)), "COOLDOWN");
    rescue(&mut busy, START + 3 * MINUTE_NS, 24 * USDC_1, "c3-b");
    assert_eq!(code(poke_refusal(&mut busy, POKE_DEPOSIT, START + 6 * MINUTE_NS, 300, 100, None)), "OVER_DAILY");
}

#[test]
fn the_programs_input_comes_from_chain_state_only() {
    let input = poke::program_input(&acc(ALICE), &HL.to_ascii_lowercase(), program::HL_API_TESTNET, 1.5, 2.0, 25 * USDC_1, &acc(USDC));
    let value: Value = near_sdk::serde_json::from_str(&input).unwrap();
    assert_eq!(
        value,
        json!({
            "v": 1, "user": ALICE, "hl_address": HL.to_ascii_lowercase(), "hl_api": "https://api.hyperliquid-testnet.xyz",
            "trigger": "1.5", "target": "2", "max_amount": "25000000", "min_amount": "2000000",
            "origin_asset": "nep141:usdc.near", "destination_asset": quote::HYPERLIQUID_USDC, "refund_to": ALICE,
        })
    );
}

#[test]
fn outlayer_gets_the_pinned_program_and_the_poker_as_payer() {
    let args = poke::request_args(&testnet_setup(), 0, "{}", &acc(POKER));
    assert_eq!(args["source"]["WasmUrl"]["hash"], "4a4299fb21fafdfe7a70518bc3f3e41bbe73dab1f63ee90e4d4aeffb3320209b");
    assert_eq!(args["source"]["WasmUrl"]["build_target"], "wasm32-wasip2");
    assert_eq!(args["resource_limits"], json!({ "max_instructions": 2_000_000_000u64, "max_memory_mb": 128, "max_execution_seconds": 30 }));
    assert_eq!(args["secrets_ref"], json!({ "account_id": "lifeline-team.testnet", "profile": "stand-in" }));
    assert_eq!(args["response_format"], "Json");
    assert_eq!(args["payer_account_id"], POKER);
}

#[test]
fn the_max_amount_is_the_least_of_the_cap_whats_left_today_and_the_reserve() {
    let mut vault = pokeable(7 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    let poke = events().into_iter().find(|e| e["event"] == "poke").unwrap();
    assert_eq!(poke["data"][0]["max_amount"], "7000000");
}

#[test]
fn settling_clears_the_pending_poke_and_ignores_an_unknown_one() {
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    callback(PromiseResult::Successful(b"null".to_vec()), START + MINUTE_NS);
    assert!(matches!(vault.on_health_result(acc(ALICE), 7), PromiseOrValue::Value(false)));
    assert!(vault.get_pending_poke(acc(ALICE)).is_some());
    assert!(matches!(vault.on_health_result(acc(ALICE), 0), PromiseOrValue::Value(false)));
    assert_eq!(vault.get_pending_poke(acc(ALICE)), None);
    assert_eq!(reserve(&vault), 10 * USDC_1);
}

#[test]
fn when_outlayer_refuses_the_poker_gets_the_whole_deposit_back() {
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    callback(PromiseResult::Failed, START + MINUTE_NS);
    assert!(matches!(vault.on_health_result(acc(ALICE), 0), PromiseOrValue::Value(false)));
    let refused = events().into_iter().find(|e| e["event"] == "poke_refused_by_outlayer").unwrap();
    assert_eq!(refused["data"][0]["refunded"], POKE_DEPOSIT.as_yoctonear().to_string());
    assert_eq!(refused["data"][0]["caller"], POKER);
    assert_eq!(vault.get_pending_poke(acc(ALICE)), None);
}

#[test]
fn when_outlayer_answers_only_the_held_part_comes_back() {
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    callback(PromiseResult::Successful(b"null".to_vec()), START + MINUTE_NS);
    assert!(matches!(vault.on_health_result(acc(ALICE), 0), PromiseOrValue::Value(false)));
    let settled = events().into_iter().find(|e| e["event"] == "poke_failed").unwrap();
    assert_eq!(settled["data"][0]["refunded"], poke::POKE_HELD.as_yoctonear().to_string());
}

// ---- C4: on_health_result, one test per branch ----

/// An answer as the program gives it, for Alice under the default policy (trigger 1.5).
fn answer(now: u64, decision: &str, value: &str, margin: &str, amount: u128, quote_id: &str) -> Value {
    let deposit = deposit_for(quote_id);
    let quote = quote_json(now, USDC, amount, &HL.to_ascii_lowercase(), &deposit).to_string();
    let signature = sign(&quote);
    let mut a = json!({
        "v": 1, "user": ALICE, "hl_address": HL.to_ascii_lowercase(), "observed_at_ms": now / 1_000_000 - 5_000,
        "account_value": value, "maintenance_margin": margin, "health": "1.1", "decision": decision, "reason": "test",
    });
    if decision == "rescue" {
        a["rescue"] = json!({
            "token": USDC, "amount": amount.to_string(), "deposit_address": deposit,
            "recipient": HL.to_ascii_lowercase(), "quote_id": quote_id, "quote": quote, "signature": signature,
        });
    }
    a
}

/// Pokes Alice, then settles the poke with `result`; returns what the callback logged.
fn settle(vault: &mut Vault, now: u64, result: PromiseResult) -> (PromiseOrValue<bool>, Vec<Value>) {
    as_poker(POKE_DEPOSIT, now, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    callback(result, now);
    let outcome = vault.on_health_result(acc(ALICE), 0);
    (outcome, events())
}

fn answered(a: &Value) -> PromiseResult {
    PromiseResult::Successful(a.to_string().into_bytes())
}

fn last_event(events: &[Value]) -> (String, Value) {
    let e = events.last().unwrap().clone();
    (e["event"].as_str().unwrap().to_string(), e["data"][0].clone())
}

#[test]
fn c4_outlayer_refused_returns_everything() {
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, START + MINUTE_NS, PromiseResult::Failed);
    assert_eq!(last_event(&ev).0, "poke_refused_by_outlayer");
    assert_eq!(reserve(&vault), 10 * USDC_1);
}

#[test]
fn c4_a_failed_run_is_unknown_and_moves_nothing() {
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, START + MINUTE_NS, PromiseResult::Successful(b"null".to_vec()));
    assert_eq!(last_event(&ev).0, "poke_failed");
    assert_eq!(reserve(&vault), 10 * USDC_1);
    assert_eq!(vault.get_pending_poke(acc(ALICE)), None);
}

#[test]
fn c4_answers_that_arent_this_pokes_are_rejected() {
    let now = START + MINUTE_NS;
    let base = || answer(now, "rescue", "100", "80", 3 * USDC_1, "c4-x");
    let cases: Vec<(Value, &str)> = vec![
        ({ let mut a = base(); a["user"] = json!(ATTACKER); a }, "WRONG_USER"),
        ({ let mut a = base(); a["hl_address"] = json!(OTHER_HL); a }, "WRONG_ADDRESS"),
        ({ let mut a = base(); a["observed_at_ms"] = json!(now / 1_000_000 - 61_000); a }, "STALE_READING"),
        ({ let mut a = base(); a["observed_at_ms"] = json!(now / 1_000_000 + 61_000); a }, "STALE_READING"),
        ({ let mut a = base(); a["v"] = json!(2); a }, "BAD_VERSION"),
        ({ let mut a = base(); a["decision"] = json!("yes"); a }, "BAD_DECISION"),
    ];
    for (a, reason) in cases {
        let mut vault = pokeable(10 * USDC_1, true);
        let (_, ev) = settle(&mut vault, now, answered(&a));
        assert_eq!(last_event(&ev), ("poke_answer_rejected".to_string(), last_event(&ev).1.clone()));
        assert_eq!(last_event(&ev).1["reason"], reason);
        assert_eq!(reserve(&vault), 10 * USDC_1);
    }
}

#[test]
fn c4_none_and_unknown_only_log_the_reading() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, now, answered(&answer(now, "none", "300", "100", 0, "c4-n")));
    let (event, data) = last_event(&ev);
    assert_eq!(event, "health_checked");
    assert_eq!(data["health"], "3");
    assert_eq!(data["decision"], "none");
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, now, answered(&json!({ "v": 1, "user": ALICE, "decision": "unknown", "reason": "ISOLATED_ONLY" })));
    assert_eq!(last_event(&ev).1["decision"], "unknown");
    assert_eq!(reserve(&vault), 10 * USDC_1);
}

#[test]
fn c4_a_lying_answer_is_refused_and_moves_nothing() {
    // decision "rescue" and health "1.1", but its own numbers give 2.0: above the 1.5 trigger.
    let now = START + MINUTE_NS;
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, now, answered(&answer(now, "rescue", "200", "100", 3 * USDC_1, "c4-lie")));
    let (event, data) = last_event(&ev);
    assert_eq!((event.as_str(), data["reason"].as_str()), ("poke_answer_rejected", Some("NOT_BELOW_TRIGGER")));
    assert_eq!(reserve(&vault), 10 * USDC_1);
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 0);
}

#[test]
fn c4_health_exactly_at_the_trigger_a_zero_margin_or_bad_numbers_never_rescue() {
    let now = START + MINUTE_NS;
    for (value, margin) in [("150", "100"), ("100", "0"), ("100", "-5"), ("1e9", "100"), ("abc", "100"), ("", "100")] {
        let mut vault = pokeable(10 * USDC_1, true);
        let (_, ev) = settle(&mut vault, now, answered(&answer(now, "rescue", value, margin, 3 * USDC_1, "c4-edge")));
        assert_eq!(last_event(&ev).1["reason"], "NOT_BELOW_TRIGGER", "{value}/{margin}");
        assert_eq!(reserve(&vault), 10 * USDC_1);
    }
}

#[test]
fn c4_a_rescue_the_v1_rules_refuse_moves_nothing() {
    let now = START + MINUTE_NS;
    let mut forged = answer(now, "rescue", "100", "80", 3 * USDC_1, "c4-forged");
    forged["rescue"]["signature"] = json!(sign("not the quote"));
    let mut vault = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut vault, now, answered(&forged));
    let (event, data) = last_event(&ev);
    assert_eq!((event.as_str(), data["code"].as_str()), ("poke_rescue_refused", Some("BAD_QUOTE")));
    let mut big = pokeable(10 * USDC_1, true);
    let (_, ev) = settle(&mut big, now, answered(&answer(now, "rescue", "100", "80", 26 * USDC_1, "c4-big")));
    assert_eq!(last_event(&ev).1["code"], "OVER_PER_RESCUE");
    assert_eq!(reserve(&big), 10 * USDC_1);
}

#[test]
fn c4_a_sound_rescue_is_sent_and_says_it_came_from_a_poke() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(10 * USDC_1, true);
    let (outcome, ev) = settle(&mut vault, now, answered(&answer(now, "rescue", "100", "80", 3 * USDC_1, "c4-ok")));
    assert!(matches!(outcome, PromiseOrValue::Promise(_)));
    assert_eq!(reserve(&vault), 7 * USDC_1);
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 1);
    let rescue = ev.iter().find(|e| e["event"] == "rescue").unwrap();
    assert_eq!(rescue["data"][0]["via"], "poke");
    assert_eq!(rescue["data"][0]["caller"], POKER);
    assert_eq!(rescue["data"][0]["recipient"], HL.to_ascii_lowercase());
}

#[test]
fn c4_switching_pokes_off_while_one_is_in_flight_stops_its_rescue() {
    let now = START + MINUTE_NS;
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, now, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    // Alice turns pokes off before OutLayer answers.
    as_(ALICE, NearToken::from_yoctonear(1), now);
    vault.set_policy(policy());
    callback(answered(&answer(now, "rescue", "100", "80", 3 * USDC_1, "c4-off")), now);
    let outcome = vault.on_health_result(acc(ALICE), 0);
    assert!(matches!(outcome, PromiseOrValue::Value(false)));
    let (event, data) = last_event(&events());
    assert_eq!((event.as_str(), data["code"].as_str()), ("poke_rescue_refused", Some("NOT_OPTED_IN")));
    assert_eq!(reserve(&vault), 10 * USDC_1);
    assert_eq!(vault.get_rescue_count(acc(ALICE)), 0);
    assert!(vault.get_pending_poke(acc(ALICE)).is_none());
}

#[test]
fn c4_a_v1_rescue_event_is_unchanged() {
    let mut vault = vault_with(10 * USDC_1);
    rescue(&mut vault, START + MINUTE_NS, 3 * USDC_1, "c4-v1");
    let rescue = events().into_iter().find(|e| e["event"] == "rescue").unwrap();
    assert!(rescue["data"][0].get("via").is_none());
}

#[test]
fn c3_a_deposit_over_four_times_the_minimum_is_refused() {
    let mut vault = pokeable(10 * USDC_1, true);
    let why = poke_refusal(&mut vault, NearToken::from_yoctonear(POKE_DEPOSIT.as_yoctonear() * 4 + 1), START + MINUTE_NS, 300, 100, None).unwrap_or_default();
    assert!(why.contains("DEPOSIT_TOO_LARGE"), "{why}");
    assert_eq!(poke_refusal(&mut vault, NearToken::from_yoctonear(POKE_DEPOSIT.as_yoctonear() * 4), START + MINUTE_NS, 300, 100, None), None);
}

#[test]
fn c3_a_stale_pokes_late_callback_still_settles_it() {
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    // 400 blocks on, a second poke replaces the stale one.
    as_poker(POKE_DEPOSIT, START + 2 * MINUTE_NS, 300, 600);
    let _ = vault.poke(acc(ALICE), None);
    callback(PromiseResult::Failed, START + 2 * MINUTE_NS);
    let _ = vault.on_health_result(acc(ALICE), 0);
    let refused = events().into_iter().find(|e| e["event"] == "poke_refused_by_outlayer").unwrap();
    assert_eq!(refused["data"][0]["nonce"], "0");
    assert_eq!(vault.get_pending_poke(acc(ALICE)).unwrap()["nonce"], "1");
}

#[test]
fn c3_a_refusal_at_the_door_frees_the_30_seconds() {
    let mut vault = pokeable(10 * USDC_1, true);
    as_poker(POKE_DEPOSIT, START + MINUTE_NS, 300, 100);
    let _ = vault.poke(acc(ALICE), None);
    callback(PromiseResult::Failed, START + MINUTE_NS);
    let _ = vault.on_health_result(acc(ALICE), 0);
    assert_eq!(poke_refusal(&mut vault, POKE_DEPOSIT, START + MINUTE_NS + SEC_NS, 300, 101, None), None);
}
