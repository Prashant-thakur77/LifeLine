//! `answer()` end to end on scripted endpoints: which requests it sends, in what order,
//! and the answer each case gives. The 1Click replies are the real quotes packages/intents
//! recorded on 6 November 2026, so the rescue's quote text and signature are 1Click's own.

use lifeline_health_check::oneclick::Quoter;
use lifeline_health_check::read::{Info, HL_MAINNET, HL_TESTNET};
use lifeline_health_check::signed::{is_signed, public_key, ONE_CLICK_QUOTE_SIGNER};
use lifeline_health_check::{answer, Env, MAX_ANSWER_BYTES};
use serde_json::{json, Value};
use std::collections::VecDeque;

/// What the recorded quotes were asked for: 5 USDC to this address, refunding wrap.near.
const HL: &str = "0x1111111111111111111111111111111111111111";
const USER: &str = "wrap.near";
const USDC: &str = "17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
/// Seed bytes 7, 7, 7, …: the throwaway key of fixtures/stand-in-quote.json.
const TEST_KEY: &str = "ed25519:99eUso3aSbE9tqGSTXzo3TLfKb9RkMTURrHKQ1K7Zh3StnzFNUx8FKCPPPPpR479qsw5zv2WNBKmgiz7WqgAJfM";
const NOW_MS: u64 = 1_793_952_867_573; // 2026-11-06T08:14:27.573Z

/// The recorded cross account, with its account value set so health is `health`.
fn state(health: f64) -> Value {
    let mut raw: Value = serde_json::from_str(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-cross.json")).unwrap();
    let maintenance: f64 = raw["crossMaintenanceMarginUsed"].as_str().unwrap().parse().unwrap();
    raw["crossMarginSummary"]["accountValue"] = json!(format!("{}", health * maintenance));
    raw
}

fn quote(name: &str) -> Value {
    serde_json::from_str(match name {
        "dry" => include_str!("../../../packages/intents/test/recorded/quote-dry.json"),
        _ => include_str!("../../../packages/intents/test/recorded/quote-real.json"),
    })
    .unwrap()
}

/// Answers every request, of either kind, in order from one script.
struct Scripted {
    replies: VecDeque<Result<Value, String>>,
    sent: Vec<String>,
    /// Where each Hyperliquid read went.
    urls: Vec<String>,
    /// The body of each 1Click request.
    quotes: Vec<Value>,
}

impl Scripted {
    fn new(replies: Vec<Result<Value, String>>) -> Self {
        Scripted { replies: replies.into(), sent: vec![], urls: vec![], quotes: vec![] }
    }
    fn next(&mut self) -> Result<Value, String> {
        self.replies.pop_front().unwrap_or_else(|| Err("script ran out".into()))
    }
}

impl Info for Scripted {
    fn post(&mut self, url: &str, body: &Value) -> Result<Value, String> {
        self.sent.push(body["type"].as_str().unwrap().to_owned());
        self.urls.push(url.to_owned());
        self.next()
    }
}

impl Quoter for Scripted {
    fn quote(&mut self, body: &Value) -> Result<Value, String> {
        self.sent.push(if body["dry"] == json!(true) { "quote (dry)" } else { "quote (live)" }.to_owned());
        self.quotes.push(body.clone());
        self.next()
    }
}

fn input(max_amount: &str) -> String {
    json!({
        "v": 1, "user": USER, "hl_address": HL, "hl_api": HL_MAINNET, "trigger": "1.5", "target": "2",
        "max_amount": max_amount, "min_amount": "2000000",
        "origin_asset": format!("nep141:{USDC}"), "destination_asset": "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054",
        "refund_to": USER,
    })
    .to_string()
}

fn mainnet() -> Env {
    Env { now_ms: NOW_MS, stand_in_key: None }
}
fn testnet() -> Env {
    Env { now_ms: NOW_MS, stand_in_key: Some(TEST_KEY.into()) }
}
fn health_of(out: &Value) -> f64 {
    out["health"].as_str().unwrap().parse().unwrap()
}

#[test]
fn healthy_is_none_after_requests_1_and_2_only() {
    let mut net = Scripted::new(vec![Ok(state(2.5)), Ok(json!("default"))]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction"]);
    assert_eq!(out["decision"], "none");
    assert!((health_of(&out) - 2.5).abs() < 1e-9);
    let value: f64 = out["account_value"].as_str().unwrap().parse().unwrap();
    let margin: f64 = out["maintenance_margin"].as_str().unwrap().parse().unwrap();
    assert_eq!(value / margin, health_of(&out), "health is exactly the two numbers the vault recomputes from");
    assert!(out.get("rescue").is_none());
}

#[test]
fn under_the_trigger_on_mainnet_answers_rescue_with_one_clicks_own_quote() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("unifiedAccount")), Ok(quote("dry")), Ok(quote("real")), Ok(state(1.25))]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "quote (live)", "clearinghouseState"]);
    assert_eq!(out["decision"], "rescue", "{out}");
    assert!((health_of(&out) - 1.25).abs() < 1e-9, "the second reading is reported");

    let r = &out["rescue"];
    let vault: Value = serde_json::from_str(include_str!("../../../contracts/vault/tests/fixtures/quote-real.json")).unwrap();
    assert_eq!(r["token"], USDC);
    assert_eq!(r["amount"], "5000000");
    assert_eq!(r["recipient"], HL);
    assert_eq!(r["deposit_address"], "94147b6fc4cdf438ec1968bec88c2e677e0f984a955f6ef3389f4be0dc4cd148");
    assert_eq!(r["quote_id"], "d4abe441-f833-41b0-a7cf-9a9890a48ac5");
    assert_eq!(r["quote"], vault["payload"], "the text TypeScript built and the vault's tests verify");
    assert_eq!(r["signature"], vault["signature"]);
    assert!(is_signed(r["quote"].as_str().unwrap(), r["signature"].as_str().unwrap(), &public_key(ONE_CLICK_QUOTE_SIGNER).unwrap()));
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES, "{} bytes", out.to_string().len());
}

#[test]
fn under_the_trigger_on_testnet_signs_a_stand_in_quote_and_asks_1click_only_for_a_dry_one() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Ok(state(1.25))]);
    let out = answer(&input("5000000"), &mut net, &testnet());
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "clearinghouseState"], "no live quote");
    assert_eq!(out["decision"], "rescue", "{out}");
    let r = &out["rescue"];
    let text = r["quote"].as_str().unwrap();
    let signed: Value = serde_json::from_str(text).unwrap();
    assert_eq!(signed["amount"], "5000000");
    assert_eq!(signed["recipient"], HL);
    assert_eq!(signed["refundTo"], USER);
    assert_eq!(signed["originAsset"], format!("nep141:{USDC}"));
    assert_eq!(signed["depositAddress"], r["deposit_address"]);
    assert_eq!(signed["dry"], false);
    assert!(r["quote_id"].as_str().unwrap().starts_with("stand-in-"));
    let bytes = bs58::decode(TEST_KEY.strip_prefix("ed25519:").unwrap()).into_vec().unwrap();
    let stand_in = ed25519_dalek::VerifyingKey::from_bytes(bytes[32..].try_into().unwrap()).unwrap();
    assert!(is_signed(text, r["signature"].as_str().unwrap(), &stand_in));
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES);
}

#[test]
fn recovered_on_the_second_read_is_none_with_no_rescue() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Ok(state(1.6))]);
    let out = answer(&input("5000000"), &mut net, &testnet());
    assert_eq!(out["decision"], "none");
    assert_eq!(out["reason"], "recovered above the trigger on the second read");
    assert!(out.get("rescue").is_none());
}

#[test]
fn a_failed_second_read_is_unknown_with_no_numbers() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Err("HTTP 503".into())]);
    let out = answer(&input("5000000"), &mut net, &testnet());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "API_ERROR: HTTP 503");
    assert!(out.get("health").is_none() && out.get("rescue").is_none());
}

#[test]
fn a_refused_or_forged_dry_quote_is_unknown() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Err("HTTP 400: Amount is too low for the destination chain".into())]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "the dry quote was refused: HTTP 400: Amount is too low for the destination chain");
    assert!(out.get("health").is_some(), "the reading it rests on is reported");

    let mut forged = quote("dry");
    forged["quote"]["amountOut"] = json!("999999999");
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(forged)]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(out["reason"], "the dry quote was refused: the quote's signature is invalid");
}

#[test]
fn a_forged_live_quote_is_unknown() {
    let mut forged = quote("real");
    forged["quote"]["depositAddress"] = json!("lifeline-hq.near");
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Ok(forged)]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "the live quote was refused: the quote's signature is invalid");
}

#[test]
fn isolated_only_and_portfolio_margin_are_unknown() {
    let isolated: Value = serde_json::from_str(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-isolated-only.json")).unwrap();
    let mut net = Scripted::new(vec![Ok(isolated)]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!((out["decision"].as_str(), out["reason"].as_str()), (Some("unknown"), Some("ISOLATED_ONLY")));

    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("portfolioMargin"))]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(out["reason"], "PORTFOLIO_MARGIN");
}

#[test]
fn limits_under_the_smallest_rescue_are_unknown_before_any_quote() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default"))]);
    let out = answer(&input("1148452"), &mut net, &mainnet());
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction"]);
    assert_eq!(out["reason"], "the vault's limits leave less than the smallest rescue");
}

#[test]
fn mainnet_mode_reads_mainnet_hyperliquid() {
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Ok(quote("real")), Ok(state(1.25))]);
    let out = answer(&input("5000000"), &mut net, &mainnet());
    assert_eq!(out["decision"], "rescue");
    assert!(net.urls.iter().all(|u| u == "https://api.hyperliquid.xyz/info"), "{:?}", net.urls);
}

#[test]
fn mainnet_mode_refuses_the_testnet_api_before_any_request() {
    let text = input("5000000").replace(HL_MAINNET, HL_TESTNET);
    let mut net = Scripted::new(vec![]);
    let out = answer(&text, &mut net, &mainnet());
    assert!(net.sent.is_empty());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "a live 1Click quote pays Hyperliquid mainnet, not the API this vault names");
}

#[test]
fn a_testnet_vault_prices_the_fee_on_mainnet_usdc_and_reads_testnet_hyperliquid() {
    // What a testnet vault sends: a testnet user, the testnet stand-in token, testnet Hyperliquid.
    let testnet_user = "soham-lifeline.testnet";
    let text = json!({
        "v": 1, "user": testnet_user, "hl_address": HL, "hl_api": HL_TESTNET, "trigger": "1.5", "target": "2",
        "max_amount": "5000000", "min_amount": "2000000",
        "origin_asset": "nep141:usdc.lifeline-team.testnet", "destination_asset": "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054",
        "refund_to": testnet_user,
    })
    .to_string();
    let mut net = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(quote("dry")), Ok(state(1.25))]);
    let out = answer(&text, &mut net, &testnet());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert!(net.urls.iter().all(|u| u == "https://api.hyperliquid-testnet.xyz/info"), "{:?}", net.urls);

    // The fee's dry quote: mainnet USDC, refunding an account that exists on mainnet.
    assert_eq!(net.quotes.len(), 1, "one dry quote, nothing live");
    assert_eq!(net.quotes[0]["originAsset"], format!("nep141:{USDC}"));
    assert_eq!(net.quotes[0]["refundTo"], "wrap.near");
    assert_eq!(net.quotes[0]["dry"], true);

    // The quote the vault checks names the testnet token and refunds the testnet user.
    let r = &out["rescue"];
    assert_eq!(r["token"], "usdc.lifeline-team.testnet");
    let signed: Value = serde_json::from_str(r["quote"].as_str().unwrap()).unwrap();
    assert_eq!(signed["originAsset"], "nep141:usdc.lifeline-team.testnet");
    assert_eq!(signed["refundTo"], testnet_user);
    assert_eq!(signed["recipient"], HL);
}
