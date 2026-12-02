//! Step I4 (docs/v3-intents.md §4): `deposit_type`, `max_usd`/`min_usd` and pricing a
//! reserve that isn't USDC. 1Click's key can't sign new quotes, so the wNEAR cases run
//! `run` with a fake 1Click that signs with a throwaway key; the USDC-twin case uses
//! 1Click's own recorded dry quote through the public `answer`.

use super::*;
use crate::oneclick::request_as;
use crate::read::{HL_MAINNET, HL_TESTNET};
use crate::signed::{is_signed, signed_payload};
use crate::stand_in::{sign, StandIn};
use std::collections::VecDeque;

const HL: &str = "0x1111111111111111111111111111111111111111";
/// Seed bytes 7, 7, 7, …: the throwaway key of tests/fixtures/stand-in-quote.json.
const TEST_KEY: &str = "ed25519:99eUso3aSbE9tqGSTXzo3TLfKb9RkMTURrHKQ1K7Zh3StnzFNUx8FKCPPPPpR479qsw5zv2WNBKmgiz7WqgAJfM";
const NOW_MS: u64 = 1_793_952_867_573; // 2026-11-06T08:14:27.573Z, as the recorded quotes
const USDC: &str = "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
const TESTNET_USDC: &str = "nep141:usdc.lifeline-team.testnet";
const WNEAR_TESTNET: &str = "nep141:wrap.testnet";
const PERPS: &str = "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054";
/// 10 wNEAR, in yocto.
const TEN_NEAR: &str = "10000000000000000000000000";
const FEE: u128 = 31_530_000;

/// The price the program reads from the fake's dry quote for `reserve`: (amountOut +
/// withdrawFee) / reserve, where the fake's amountOut is floor(reserve × per_unit) − fee.
fn fake_price(reserve: u128, per_unit: f64) -> f64 {
    ((reserve as f64 * per_unit).floor() as u128) as f64 / reserve as f64
}

fn test_signer() -> VerifyingKey {
    let bytes = bs58::decode(TEST_KEY.strip_prefix("ed25519:").unwrap()).into_vec().unwrap();
    VerifyingKey::from_bytes(bytes[32..].try_into().unwrap()).unwrap()
}

/// The recorded cross account, with its account value set so health is `health`.
fn state(health: f64) -> Value {
    let mut raw: Value = serde_json::from_str(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-cross.json")).unwrap();
    let maintenance: f64 = raw["crossMaintenanceMarginUsed"].as_str().unwrap().parse().unwrap();
    raw["crossMarginSummary"]["accountValue"] = json!(format!("{}", health * maintenance));
    raw
}

fn recorded_dry() -> Value {
    serde_json::from_str(include_str!("../../../packages/intents/test/recorded/quote-dry.json")).unwrap()
}

/// The same request with `depositType` and `refundType` INTENTS, as 1Click answered it live
/// on 2 December 2026 (dry, no funds), signed with 1Click's key.
fn recorded_dry_intents() -> Value {
    serde_json::from_str(include_str!("../tests/fixtures/quote-dry-intents.json")).unwrap()
}

/// A reply for the fake 1Click to give.
enum Reply {
    Value(Value),
    /// A quote it builds from the request and signs with the throwaway key: `amountOut`
    /// at `per_unit` 8-decimal USDC for each base unit, less the fee.
    Signed { per_unit: f64 },
}

/// Hyperliquid and 1Click, scripted in order. Records what was sent.
struct Fake {
    replies: VecDeque<Result<Reply, String>>,
    sent: Vec<String>,
    quotes: Vec<Value>,
}

impl Fake {
    fn new(replies: Vec<Result<Reply, String>>) -> Self {
        Fake { replies: replies.into(), sent: vec![], quotes: vec![] }
    }
    fn next(&mut self) -> Result<Reply, String> {
        self.replies.pop_front().unwrap_or_else(|| Err("script ran out".into()))
    }
}

fn ok(v: Value) -> Result<Reply, String> {
    Ok(Reply::Value(v))
}

impl Info for Fake {
    fn post(&mut self, _url: &str, body: &Value) -> Result<Value, String> {
        self.sent.push(body["type"].as_str().unwrap().to_owned());
        match self.next()? {
            Reply::Value(v) => Ok(v),
            Reply::Signed { .. } => Err("a quote reply for a Hyperliquid read".into()),
        }
    }
}

impl Quoter for Fake {
    fn quote(&mut self, body: &Value) -> Result<Value, String> {
        let dry = body["dry"] == json!(true);
        self.sent.push(if dry { "quote (dry)" } else { "quote (live)" }.to_owned());
        self.quotes.push(body.clone());
        match self.next()? {
            Reply::Value(v) => Ok(v),
            Reply::Signed { per_unit } => {
                let amount: u128 = body["amount"].as_str().unwrap().parse().unwrap();
                let out = ((amount as f64 * per_unit).floor() as u128).saturating_sub(FEE);
                let mut quote = json!({
                    "amountIn": body["amount"], "minAmountIn": body["amount"], "amountOut": out.to_string(),
                    "minAmountOut": (out - out / 100).to_string(), "withdrawFee": FEE.to_string(), "timeEstimate": 20,
                });
                if !dry {
                    quote["depositAddress"] = json!("d8cb4180aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa2fb4");
                    quote["deadline"] = json!("2026-11-09T08:14:27.573Z");
                }
                let mut raw = json!({ "quote": quote, "quoteRequest": body, "timestamp": "2026-11-06T08:14:27.900Z", "correlationId": "c0ffee00-0000-4000-8000-000000000000" });
                raw["signature"] = json!(sign(&signed_payload(&raw), TEST_KEY).unwrap());
                Ok(raw)
            }
        }
    }
}

/// A testnet vault's input; `extra` adds or replaces fields.
fn input(user: &str, hl_api: &str, origin: &str, max_amount: &str, extra: Value) -> String {
    let mut v = json!({
        "v": 1, "user": user, "hl_address": HL, "hl_api": hl_api, "trigger": "1.5", "target": "2",
        "max_amount": max_amount, "min_amount": "2000000", "origin_asset": origin, "destination_asset": PERPS, "refund_to": user,
    });
    for (k, x) in extra.as_object().unwrap() {
        v[k] = x.clone();
    }
    v.to_string()
}

fn testnet() -> Env {
    Env { now_ms: NOW_MS, stand_in_key: Some(TEST_KEY.into()) }
}
fn mainnet() -> Env {
    Env { now_ms: NOW_MS, stand_in_key: None }
}

/// The keys of a stand-in quote text, in their order (values hold no `,"`).
fn key_order(text: &str) -> Vec<String> {
    text.trim_start_matches('{').split(",\"").map(|part| part.trim_start_matches('"').split('"').next().unwrap().to_owned()).collect()
}

/// What docs/v3-intents.md §3.4 has the v3 vault check on a quote, for a reserve in
/// `asset` paid as `amount`.
fn passes_v3_vault_checks(q: &Value, user: &str, asset: &str, amount: &str, usd_asset: bool) {
    let n = |k: &str| q[k].as_str().unwrap().parse::<u128>().unwrap();
    assert_eq!(q["depositType"], "INTENTS");
    assert_eq!(q["refundType"], "INTENTS");
    assert_eq!(q["refundTo"], user);
    assert_eq!(q["originAsset"], asset);
    assert_eq!(q["amount"], amount);
    assert_eq!(q["amountIn"], amount);
    assert_eq!(q["recipient"], HL);
    assert_eq!(q["recipientType"], "DESTINATION_CHAIN");
    assert_eq!(q["destinationAsset"], PERPS);
    assert_eq!(q["swapType"], "EXACT_INPUT");
    assert_eq!(q["dry"], false);
    assert!(q["slippageTolerance"].as_u64().unwrap() <= 100);
    let (out, min, fee) = (n("amountOut"), n("minAmountOut"), n("withdrawFee"));
    assert!(fee <= 100_000_000, "fee at most 1 USDC");
    assert!(fee * 5 <= out + fee, "fee at most a fifth of the value");
    if usd_asset {
        // As v1's quote.rs: the floor and the price against the amount's 8-decimal value.
        let value = n("amount") * 100;
        assert!(out - min <= value / 10_000 * 100, "floor at most 1% under the value");
        assert!((out + fee) * 1000 >= value * 997, "out + fee at least 99.7% of the amount");
    } else {
        assert!(out - min <= out / 100, "floor at most 1% under amountOut");
    }
}

#[test]
fn intents_on_the_usd_path_testnet_signs_a_stand_in_quote_with_intents_twice() {
    let user = "alice.lifeline-team.testnet";
    let text = input(user, HL_TESTNET, TESTNET_USDC, "5000000", json!({ "deposit_type": "INTENTS" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), ok(recorded_dry()), ok(state(1.25))]);
    let out = answer(&text, &mut net, &testnet());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "clearinghouseState"]);
    // The fee's dry quote is as today: ORIGIN_CHAIN, mainnet USDC, refunding wrap.near.
    assert_eq!(net.quotes[0]["depositType"], "ORIGIN_CHAIN");
    assert_eq!(net.quotes[0]["refundTo"], "wrap.near");
    assert_eq!(net.quotes[0]["originAsset"], USDC);

    let r = &out["rescue"];
    let quote = r["quote"].as_str().unwrap();
    assert!(is_signed(quote, r["signature"].as_str().unwrap(), &test_signer()));
    let q: Value = serde_json::from_str(quote).unwrap();
    passes_v3_vault_checks(&q, user, TESTNET_USDC, "5000000", true);
    assert_eq!(r["token"], "usdc.lifeline-team.testnet");
    assert_eq!(r["deposit_address"], q["depositAddress"]);

    // Exactly today's text, but for the two values.
    let today = stand_in::payload(&StandIn {
        user, token: "usdc.lifeline-team.testnet", amount: "5000000", recipient: HL, deposit_address: r["deposit_address"].as_str().unwrap(),
        now_ms: NOW_MS, refund_to: Some(user), timestamp_ms: None,
    })
    .unwrap();
    assert_eq!(quote, today.replace("\"depositType\":\"ORIGIN_CHAIN\"", "\"depositType\":\"INTENTS\"").replace("\"refundType\":\"ORIGIN_CHAIN\"", "\"refundType\":\"INTENTS\""));
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES);
}

#[test]
fn intents_on_the_usd_path_mainnet_asks_1click_for_intents_twice() {
    let text = input("wrap.near", HL_MAINNET, USDC, "5000000", json!({ "deposit_type": "INTENTS" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), ok(recorded_dry()), Ok(Reply::Signed { per_unit: 99.99 })]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    // The recorded dry quote is 1Click's, not the test key's: refused, so nothing more.
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)"]);
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "the dry quote was refused: the quote's signature is invalid");

    // With every quote from the fake 1Click, the live INTENTS quote goes into the answer.
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 99.99 }), Ok(Reply::Signed { per_unit: 99.99 }), ok(state(1.25))]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "quote (live)", "clearinghouseState"]);
    assert_eq!(net.quotes[0]["depositType"], "ORIGIN_CHAIN", "the fee's dry quote is as today");
    let live = &net.quotes[1];
    assert_eq!(live["depositType"], "INTENTS");
    assert_eq!(live["refundType"], "INTENTS");
    assert_eq!(live["refundTo"], "wrap.near");
    assert_eq!(live["dry"], false);
    assert_eq!(*live, request_as(&Ask { amount: "5000000", recipient: HL, refund_to: "wrap.near", origin_asset: USDC, dry: false, now_ms: NOW_MS }, DepositType::Intents));
    let q: Value = serde_json::from_str(out["rescue"]["quote"].as_str().unwrap()).unwrap();
    assert_eq!((q["depositType"].as_str(), q["refundType"].as_str()), (Some("INTENTS"), Some("INTENTS")));
}

#[test]
fn a_quote_answering_origin_chain_to_an_intents_ask_is_refused() {
    let text = input("wrap.near", HL_MAINNET, USDC, "5000000", json!({ "deposit_type": "INTENTS" }));
    let mut real: Value = serde_json::from_str(include_str!("../../../packages/intents/test/recorded/quote-real.json")).unwrap();
    real["signature"] = json!(sign(&signed_payload(&real), TEST_KEY).unwrap());
    let mut dry = recorded_dry();
    dry["signature"] = json!(sign(&signed_payload(&dry), TEST_KEY).unwrap());
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), ok(dry), ok(real)]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "the live quote was refused: the quote doesn't answer what was asked: depositType differs");
}

#[test]
fn absent_fields_give_todays_answers_and_explicit_origin_chain_the_same() {
    for env in [testnet(), mainnet()] {
        let live = env.stand_in_key.is_none();
        let today = || {
            let quotes = if live { 2 } else { 1 };
            let replies = [ok(state(1.3)), ok(json!("default"))].into_iter().chain((0..quotes).map(|_| Ok(Reply::Signed { per_unit: 99.99 }))).chain([ok(state(1.25))]);
            Fake::new(replies.collect())
        };
        let (mut a, mut b) = (today(), today());
        let plain = run(&input("wrap.near", HL_MAINNET, USDC, "5000000", json!({})), &mut a, &env, &test_signer());
        let explicit = run(&input("wrap.near", HL_MAINNET, USDC, "5000000", json!({ "deposit_type": "ORIGIN_CHAIN" })), &mut b, &env, &test_signer());
        assert_eq!(plain["decision"], "rescue", "{plain}");
        assert_eq!(plain, explicit);
        assert_eq!(a.quotes, b.quotes);
        assert!(a.quotes.iter().all(|q| q["depositType"] == "ORIGIN_CHAIN" && q["refundType"] == "ORIGIN_CHAIN"));
        let q: Value = serde_json::from_str(plain["rescue"]["quote"].as_str().unwrap()).unwrap();
        assert_eq!((q["depositType"].as_str(), q["refundType"].as_str()), (Some("ORIGIN_CHAIN"), Some("ORIGIN_CHAIN")));
    }
    // The testnet stand-in text is payload()'s, byte for byte.
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), ok(recorded_dry()), ok(state(1.25))]);
    let out = answer(&input("wrap.near", HL_MAINNET, USDC, "5000000", json!({})), &mut net, &testnet());
    let r = &out["rescue"];
    let today = stand_in::payload(&StandIn {
        user: "wrap.near", token: &USDC[7..], amount: "5000000", recipient: HL, deposit_address: r["deposit_address"].as_str().unwrap(),
        now_ms: NOW_MS, refund_to: Some("wrap.near"), timestamp_ms: None,
    })
    .unwrap();
    assert_eq!(r["quote"], today);
}

/// The amount the spec asks for: ceil(usd × 100 / price), at most the reserve.
fn spec_amount_in(usd: u128, price: f64, reserve: u128) -> u128 {
    ((usd as f64 * 100.0 / price * (1.0 + 1e-12)).ceil() as u128).min(reserve)
}

#[test]
fn a_wnear_reserve_on_testnet_is_priced_by_wrap_near_and_sized_in_dollars() {
    let user = "alice.lifeline-team.testnet";
    let text = input(user, HL_TESTNET, WNEAR_TESTNET, TEN_NEAR, json!({ "deposit_type": "INTENTS", "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" }));
    let per_unit = 2.9e-16; // $2.90 a wNEAR, in 8-decimal USDC per yocto
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit }), ok(state(1.25))]);
    let out = run(&text, &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "clearinghouseState"], "one dry quote, nothing live");

    // The dry quote: the whole reserve of the mainnet twin, refunding wrap.near.
    let dry = &net.quotes[0];
    assert_eq!(dry["originAsset"], "nep141:wrap.near");
    assert_eq!(dry["amount"], TEN_NEAR);
    assert_eq!(dry["swapType"], "EXACT_INPUT");
    assert_eq!(dry["recipient"], HL);
    assert_eq!(dry["refundTo"], "wrap.near");
    assert_eq!(dry["dry"], true);
    // INTENTS, as the rescue's: 1Click refuses an ORIGIN_CHAIN wNEAR quote refunding wrap.near
    // (the wNEAR contract isn't registered with itself), with "HTTP 400: Internal server error".
    assert_eq!((dry["depositType"].as_str(), dry["refundType"].as_str()), (Some("INTENTS"), Some("INTENTS")));

    // Needed is far over the $25 cap, so the size is the cap.
    let price = fake_price(10u128.pow(25), per_unit);
    let amount_in = spec_amount_in(25_000_000, price, 10u128.pow(25));
    let r = &out["rescue"];
    assert_eq!(r["token"], "wrap.testnet");
    assert_eq!(r["amount"], amount_in.to_string());
    let near = amount_in as f64 / 1e24;
    assert!((near - 25.0 / 2.9).abs() < 1e-9, "{near} wNEAR");

    let quote = r["quote"].as_str().unwrap();
    assert!(is_signed(quote, r["signature"].as_str().unwrap(), &test_signer()), "signed by the stand-in key");
    let q: Value = serde_json::from_str(quote).unwrap();
    passes_v3_vault_checks(&q, user, WNEAR_TESTNET, &amount_in.to_string(), false);
    let worth = (amount_in as f64 * price).floor() as u128;
    let out_8dp = worth - FEE;
    assert_eq!(q["amountOut"], out_8dp.to_string());
    assert_eq!(q["minAmountOut"], (out_8dp - out_8dp / 100).to_string());
    assert_eq!(q["withdrawFee"], FEE.to_string());
    // The vault's dollar value, (amountOut + withdrawFee) / 100, is the cap.
    assert_eq!((out_8dp + FEE) / 100, 25_000_000);
    assert_eq!(q["depositAddress"], r["deposit_address"]);

    // payload()'s field order.
    let usdc = stand_in::payload(&StandIn { user, token: "t", amount: "1", recipient: HL, deposit_address: "d", now_ms: 0, refund_to: None, timestamp_ms: None }).unwrap();
    assert_eq!(key_order(quote), key_order(&usdc));
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES, "{} bytes", out.to_string().len());
}

#[test]
fn a_wnear_reserve_worth_less_than_the_cap_is_spent_whole() {
    // 5 wNEAR at $2.90 is $14.50, under the $25 cap.
    let five = "5000000000000000000000000";
    let text = input("alice.lifeline-team.testnet", HL_TESTNET, WNEAR_TESTNET, five, json!({ "deposit_type": "INTENTS", "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    let out = run(&text, &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(out["rescue"]["amount"], five);
}

#[test]
fn a_wnear_rescue_on_the_2_usdc_floor_is_worth_at_least_2_usdc() {
    // Health 1.499 on a tiny account: needed is cents, so the size is the 2 USDC floor.
    let mut tiny = state(1.0);
    tiny["crossMaintenanceMarginUsed"] = json!("1.0");
    tiny["crossMarginSummary"]["accountValue"] = json!("1.499");
    for per_unit in [2.9e-16, 3.1234567e-16, 1.7e-16, 4.44444e-16] {
        let text = input("alice.lifeline-team.testnet", HL_TESTNET, WNEAR_TESTNET, TEN_NEAR, json!({ "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" }));
        let mut net = Fake::new(vec![ok(tiny.clone()), ok(json!("default")), Ok(Reply::Signed { per_unit }), ok(tiny.clone())]);
        let out = run(&text, &mut net, &testnet(), &test_signer());
        assert_eq!(out["decision"], "rescue", "{out}");
        let q: Value = serde_json::from_str(out["rescue"]["quote"].as_str().unwrap()).unwrap();
        let value = (q["amountOut"].as_str().unwrap().parse::<u128>().unwrap() + FEE) / 100;
        assert!((2_000_000..=2_000_001).contains(&value), "{per_unit}: worth {value}");
        // Absent deposit_type: ORIGIN_CHAIN, as today.
        assert_eq!(q["depositType"], "ORIGIN_CHAIN");
        assert_eq!(q["refundType"], "ORIGIN_CHAIN");
    }
}

#[test]
fn a_testnet_usdc_reserve_with_max_usd_is_priced_by_1clicks_own_dry_quote() {
    // The recorded INTENTS dry quote is what this asks for: 5 NEAR USDC to HL, refunding wrap.near.
    let user = "alice.lifeline-team.testnet";
    let text = input(user, HL_TESTNET, TESTNET_USDC, "5000000", json!({ "deposit_type": "INTENTS", "max_usd": "3000000", "min_usd": "2000000" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), ok(recorded_dry_intents()), ok(state(1.25))]);
    let out = answer(&text, &mut net, &testnet());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.quotes[0]["originAsset"], USDC);
    assert_eq!(net.quotes[0]["amount"], "5000000");
    assert_eq!((net.quotes[0]["depositType"].as_str(), net.quotes[0]["refundType"].as_str()), (Some("INTENTS"), Some("INTENTS")));
    // price = (468364458 + 31530000) / 5000000 = 99.9788916 per base unit.
    let price = (468_364_458u128 + FEE) as f64 / 5_000_000.0;
    let amount_in = spec_amount_in(3_000_000, price, 5_000_000);
    assert_eq!(amount_in, 3_000_634);
    assert_eq!(out["rescue"]["amount"], "3000634");
    let q: Value = serde_json::from_str(out["rescue"]["quote"].as_str().unwrap()).unwrap();
    passes_v3_vault_checks(&q, user, TESTNET_USDC, "3000634", true);
    assert_eq!(q["amountOut"], ((3_000_634f64 * price).floor() as u128 - FEE).to_string());
}

#[test]
fn a_wnear_reserve_on_mainnet_asks_1click_live_for_the_priced_amount() {
    let user = "alice.near";
    let text = input(user, HL_MAINNET, "nep141:wrap.near", TEN_NEAR, json!({ "deposit_type": "INTENTS", "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    let amount_in = spec_amount_in(25_000_000, fake_price(10u128.pow(25), 2.9e-16), 10u128.pow(25)).to_string();
    assert_eq!(net.quotes[0]["refundTo"], user, "mainnet's dry quote refunds the user, as today");
    assert_eq!(net.quotes[0]["originAsset"], "nep141:wrap.near");
    assert_eq!(net.quotes[1], request_as(&Ask { amount: &amount_in, recipient: HL, refund_to: user, origin_asset: "nep141:wrap.near", dry: false, now_ms: NOW_MS }, DepositType::Intents));
    let r = &out["rescue"];
    assert_eq!(r["token"], "wrap.near");
    assert_eq!(r["amount"], amount_in);
    assert_eq!(r["quote_id"], "c0ffee00-0000-4000-8000-000000000000");
    assert!(is_signed(r["quote"].as_str().unwrap(), r["signature"].as_str().unwrap(), &test_signer()));
    let q: Value = serde_json::from_str(r["quote"].as_str().unwrap()).unwrap();
    passes_v3_vault_checks(&q, user, "nep141:wrap.near", &amount_in, false);
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES);
}

#[test]
fn bad_v3_inputs_are_unknown_before_any_request() {
    let user = "alice.lifeline-team.testnet";
    let wnear = |extra: Value| input(user, HL_TESTNET, WNEAR_TESTNET, TEN_NEAR, extra);
    for (text, reason) in [
        (wnear(json!({ "deposit_type": "intents" })), "the input's deposit_type isn't INTENTS or ORIGIN_CHAIN"),
        (wnear(json!({ "deposit_type": "DESTINATION_CHAIN" })), "the input's deposit_type isn't INTENTS or ORIGIN_CHAIN"),
        (wnear(json!({ "deposit_type": 1 })), "the input's deposit_type isn't INTENTS or ORIGIN_CHAIN"),
        (wnear(json!({ "deposit_type": null })), "the input's deposit_type isn't INTENTS or ORIGIN_CHAIN"),
        (wnear(json!({ "max_usd": "25000000" })), "the input has max_usd without min_usd"),
        (wnear(json!({ "min_usd": "2000000" })), "the input has min_usd without max_usd"),
        (wnear(json!({ "max_usd": "25 USDC", "min_usd": "2000000" })), "the input's max_usd isn't a digit string"),
        (wnear(json!({ "max_usd": 25000000, "min_usd": "2000000" })), "the input's max_usd isn't a digit string"),
        (wnear(json!({ "max_usd": "25000000", "min_usd": "-1" })), "the input's min_usd isn't a digit string"),
        (wnear(json!({ "max_usd": "25000000", "min_usd": "2000000", "min_amount": "" })), "the input has no min_amount"),
        (input(user, HL_TESTNET, "nep141:usdt.fakes.testnet", "5000000", json!({ "max_usd": "25000000", "min_usd": "2000000" })), "no mainnet price for this testnet asset"),
        (input(user, HL_TESTNET, "nep141:wrap.near", TEN_NEAR, json!({ "max_usd": "25000000", "min_usd": "2000000" })), "no mainnet price for this testnet asset"),
    ] {
        let mut net = Fake::new(vec![]);
        let out = run(&text, &mut net, &testnet(), &test_signer());
        assert!(net.sent.is_empty(), "{text}");
        assert_eq!(out["decision"], "unknown", "{text}");
        assert_eq!(out["reason"], reason, "{text}");
    }
}

#[test]
fn wnear_reserves_too_small_or_empty_are_unknown() {
    let user = "alice.lifeline-team.testnet";
    let run_with = |max_amount: &str, extra: Value, replies: Vec<Result<Reply, String>>| {
        let mut net = Fake::new([ok(state(1.3)), ok(json!("default"))].into_iter().chain(replies).collect());
        let out = run(&input(user, HL_TESTNET, WNEAR_TESTNET, max_amount, extra), &mut net, &testnet(), &test_signer());
        assert_eq!(out["decision"], "unknown", "{out}");
        assert!(out.get("rescue").is_none());
        (out["reason"].as_str().unwrap().to_owned(), net.sent.len())
    };
    let limits = json!({ "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" });
    // An empty reserve: before any quote.
    assert_eq!(run_with("0", limits.clone(), vec![]), ("the reserve is empty".into(), 2));
    // Dollar limits under the smallest rescue: before any quote.
    assert_eq!(
        run_with(TEN_NEAR, json!({ "max_usd": "1500000", "min_usd": "2000000", "min_amount": "0" }), vec![]),
        ("the vault's limits leave less than the smallest rescue".into(), 2)
    );
    // Half a wNEAR is $1.45, under the $2 floor.
    assert_eq!(
        run_with("500000000000000000000000", limits, vec![Ok(Reply::Signed { per_unit: 2.9e-16 })]),
        ("the reserve is worth less than the smallest rescue".into(), 3)
    );
    // With no floor, 0.1 wNEAR ($0.29) fetches nothing after 1Click's $0.3153 fee.
    assert_eq!(
        run_with("100000000000000000000000", json!({ "max_usd": "25000000", "min_usd": "0", "min_amount": "0" }), vec![Ok(Reply::Signed { per_unit: 2.9e-16 })]),
        ("the rescue is worth less than 1Click's fee".into(), 3)
    );
    // A refused dry quote.
    assert_eq!(
        run_with(TEN_NEAR, json!({ "max_usd": "25000000", "min_usd": "2000000", "min_amount": "0" }), vec![Err("HTTP 400: tokenIn is not valid".into())]),
        ("the dry quote was refused: HTTP 400: tokenIn is not valid".into(), 3)
    );
}

#[test]
fn rounding_up_never_pushes_the_value_over_the_dollar_cap() {
    // A costly base unit ($0.0011 a unit, like a satoshi): ceil adds up to 0.11 cents.
    let text = input("alice.near", HL_MAINNET, "nep141:nbtc.bridge.near", "100000000", json!({ "max_usd": "25000000", "min_usd": "2000000" }));
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 113.7 }), Ok(Reply::Signed { per_unit: 113.7 }), ok(state(1.25))]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    let amount: u128 = out["rescue"]["amount"].as_str().unwrap().parse().unwrap();
    let price = fake_price(100_000_000, 113.7);
    assert!((amount as f64 * price).floor() as u128 / 100 <= 25_000_000);
    assert!((amount as f64 * price).floor() as u128 / 100 >= 24_999_000);
}

/// R-I7: a v3 input whose first asset is `first` (wNEAR priced in dollars) with testnet
/// USDC as a fallback.
fn with_usdc_fallback(first_amount: &str) -> String {
    input(
        "alice.lifeline-team.testnet",
        HL_TESTNET,
        WNEAR_TESTNET,
        first_amount,
        json!({ "deposit_type": "INTENTS", "max_usd": "3000000", "min_usd": "2000000", "min_amount": "0",
                "fallbacks": [{ "origin_asset": TESTNET_USDC, "max_amount": "3000000", "min_amount": "2000000" }] }),
    )
}

/// 0.01 wNEAR: $0.029 at $2.90.
const DUST_NEAR: &str = "10000000000000000000000";

#[test]
fn r_i7_wnear_dust_ahead_of_usdc_is_skipped_and_usdc_rescues() {
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), Ok(Reply::Signed { per_unit: 99.99 }), ok(state(1.25))]);
    let out = run(&with_usdc_fallback(DUST_NEAR), &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "quote (dry)", "clearinghouseState"]);
    assert_eq!(net.quotes[0]["originAsset"], WRAP_NEAR, "wNEAR is priced first");
    assert_eq!(net.quotes[1]["originAsset"], USDC, "then USDC's fee quote");
    assert_eq!(out["skipped"], json!([WNEAR_TESTNET]));
    let r = &out["rescue"];
    assert_eq!(r["token"], "usdc.lifeline-team.testnet");
    let q: Value = serde_json::from_str(r["quote"].as_str().unwrap()).unwrap();
    passes_v3_vault_checks(&q, "alice.lifeline-team.testnet", TESTNET_USDC, r["amount"].as_str().unwrap(), true);
    assert!(is_signed(r["quote"].as_str().unwrap(), r["signature"].as_str().unwrap(), &test_signer()));
    assert!(out.to_string().len() <= MAX_ANSWER_BYTES);
}

#[test]
fn r_i7_one_clicks_too_low_refusals_count_as_dust() {
    for refusal in ["HTTP 400: Amount is too low for bridge, try at least 1719804962654297688004", "HTTP 400: Amount is too low for the destination chain"] {
        let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Err(refusal.into()), Ok(Reply::Signed { per_unit: 99.99 }), ok(state(1.25))]);
        let out = run(&with_usdc_fallback(DUST_NEAR), &mut net, &testnet(), &test_signer());
        assert_eq!(out["decision"], "rescue", "{refusal}: {out}");
        assert_eq!(out["rescue"]["token"], "usdc.lifeline-team.testnet");
        assert_eq!(out["skipped"], json!([WNEAR_TESTNET]));
    }
}

#[test]
fn r_i7_any_other_miss_is_still_unknown_and_tries_nothing_else() {
    for (refusal, reason) in [
        ("HTTP 400: tokenIn is not valid", "the dry quote was refused: HTTP 400: tokenIn is not valid"),
        ("HTTP 500", "the dry quote was refused: HTTP 500"),
        ("HTTP 400: Internal server error", "the dry quote was refused: HTTP 400: Internal server error"),
        ("HTTP 429: Amount is too low", "the dry quote was refused: HTTP 429: Amount is too low"),
    ] {
        let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Err(refusal.into()), ok(recorded_dry()), ok(state(1.25))]);
        let out = run(&with_usdc_fallback(TEN_NEAR), &mut net, &testnet(), &test_signer());
        assert_eq!(out["decision"], "unknown", "{refusal}");
        assert_eq!(out["reason"], reason);
        assert_eq!(net.sent.len(), 3, "{refusal}: the fallback is never priced");
    }
}

#[test]
fn r_i7_a_wnear_reserve_that_is_not_dust_is_spent_and_the_fallback_untouched() {
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    let out = run(&with_usdc_fallback(TEN_NEAR), &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "clearinghouseState"]);
    assert_eq!(out["rescue"]["token"], "wrap.testnet");
    assert!(out.get("skipped").is_none());
    // $2.50 of wNEAR: worth more than the $2 floor though under the $3 cap, so spent whole.
    let small = "862068965517241379310345";
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    let out = run(&with_usdc_fallback(small), &mut net, &testnet(), &test_signer());
    assert_eq!(out["rescue"]["token"], "wrap.testnet", "{out}");
    assert_eq!(out["rescue"]["amount"], small);
}

#[test]
fn r_i7_when_every_asset_is_dust_the_answer_is_unknown_naming_each() {
    let text = input(
        "alice.lifeline-team.testnet",
        HL_TESTNET,
        WNEAR_TESTNET,
        DUST_NEAR,
        json!({ "deposit_type": "INTENTS", "max_usd": "3000000", "min_usd": "2000000", "min_amount": "0",
                "fallbacks": [{ "origin_asset": TESTNET_USDC, "max_amount": "1000000", "min_amount": "0", "max_usd": "3000000", "min_usd": "2000000" }] }),
    );
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), Err("HTTP 400: Amount is too low for the destination chain".into())]);
    let out = run(&text, &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(
        out["reason"],
        "every asset is too small for a rescue: nep141:wrap.testnet: the reserve is worth less than the smallest rescue; nep141:usdc.lifeline-team.testnet: the dry quote was refused: HTTP 400: Amount is too low for the destination chain"
    );
    assert!(out.get("rescue").is_none());
}

#[test]
fn r_i7_on_mainnet_the_usdc_fallback_gets_a_live_intents_quote() {
    let user = "alice.near";
    let text = input(user, HL_MAINNET, WRAP_NEAR, DUST_NEAR, json!({ "deposit_type": "INTENTS", "max_usd": "3000000", "min_usd": "2000000", "min_amount": "0",
        "fallbacks": [{ "origin_asset": USDC, "max_amount": "3000000", "min_amount": "2000000" }] }));
    let mut net = Fake::new(vec![
        ok(state(1.3)), ok(json!("default")), Err("HTTP 400: Amount is too low for bridge, try at least 1719804962654297688004".into()),
        Ok(Reply::Signed { per_unit: 99.99 }), Ok(Reply::Signed { per_unit: 99.99 }), ok(state(1.25)),
    ]);
    let out = run(&text, &mut net, &mainnet(), &test_signer());
    assert_eq!(out["decision"], "rescue", "{out}");
    assert_eq!(net.sent, ["clearinghouseState", "userAbstraction", "quote (dry)", "quote (dry)", "quote (live)", "clearinghouseState"]);
    let amount = out["rescue"]["amount"].as_str().unwrap();
    assert_eq!(net.quotes[2], request_as(&Ask { amount, recipient: HL, refund_to: user, origin_asset: USDC, dry: false, now_ms: NOW_MS }, DepositType::Intents));
    assert_eq!(out["rescue"]["token"], &USDC[7..]);
    assert_eq!(out["skipped"], json!([WRAP_NEAR]));
}

#[test]
fn r_i7_bad_fallbacks_are_unknown_before_any_request() {
    let user = "alice.lifeline-team.testnet";
    let usdc = json!({ "origin_asset": TESTNET_USDC, "max_amount": "3000000", "min_amount": "2000000" });
    let with = |fallbacks: Value| input(user, HL_TESTNET, WNEAR_TESTNET, TEN_NEAR, json!({ "max_usd": "3000000", "min_usd": "2000000", "min_amount": "0", "fallbacks": fallbacks }));
    for (text, reason) in [
        (with(json!("usdc")), "the input's fallbacks aren't a list of at most 4 assets"),
        (with(json!([usdc, usdc, usdc, usdc, usdc])), "the input's fallbacks aren't a list of at most 4 assets"),
        (with(json!(["usdc"])), "a fallback isn't an object"),
        (with(json!([{ "origin_asset": TESTNET_USDC, "max_amount": "3 USDC", "min_amount": "2000000" }])), "a fallback's fields aren't valid"),
        (with(json!([{ "origin_asset": TESTNET_USDC, "max_amount": "3000000" }])), "a fallback's fields aren't valid"),
        (with(json!([usdc, usdc])), "an asset is listed twice"),
        (with(json!([{ "origin_asset": WNEAR_TESTNET, "max_amount": "1", "min_amount": "0", "max_usd": "3000000", "min_usd": "2000000" }])), "an asset is listed twice"),
    ] {
        let mut net = Fake::new(vec![]);
        let out = run(&text, &mut net, &testnet(), &test_signer());
        assert!(net.sent.is_empty(), "{text}");
        assert_eq!(out["decision"], "unknown", "{text}");
        assert_eq!(out["reason"], reason, "{text}");
    }
    // An empty list is today's input.
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    assert_eq!(run(&with(json!([])), &mut net, &testnet(), &test_signer())["decision"], "rescue");
}

#[test]
fn r_i7_a_fallback_without_a_price_fails_only_when_reached() {
    let user = "alice.lifeline-team.testnet";
    let twinless = json!([{ "origin_asset": "nep141:usdt.fakes.testnet", "max_amount": "1", "min_amount": "0", "max_usd": "3000000", "min_usd": "2000000" }]);
    let text = |first: &str| input(user, HL_TESTNET, WNEAR_TESTNET, first, json!({ "max_usd": "3000000", "min_usd": "2000000", "min_amount": "0", "fallbacks": twinless }));
    // The first asset rescues: the fallback is never looked at.
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), ok(state(1.25))]);
    assert_eq!(run(&text(TEN_NEAR), &mut net, &testnet(), &test_signer())["rescue"]["token"], "wrap.testnet");
    // The first asset is dust: reaching the fallback with no price is unknown.
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 })]);
    let out = run(&text(DUST_NEAR), &mut net, &testnet(), &test_signer());
    assert_eq!((out["decision"].as_str(), out["reason"].as_str()), (Some("unknown"), Some("no mainnet price for this testnet asset")));
}

#[test]
fn r_i7_a_fail_on_a_fallback_after_a_dust_skip_is_unknown() {
    let mut net = Fake::new(vec![ok(state(1.3)), ok(json!("default")), Ok(Reply::Signed { per_unit: 2.9e-16 }), Err("HTTP 503".into())]);
    let out = run(&with_usdc_fallback(DUST_NEAR), &mut net, &testnet(), &test_signer());
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "the dry quote was refused: HTTP 503");
    assert!(out.get("rescue").is_none());
}

#[test]
fn r_i7_an_answer_too_long_with_skipped_drops_the_list_not_the_rescue() {
    let mut out = Map::new();
    out.insert("v".into(), json!(1));
    out.insert("rescue".into(), json!({ "quote": "q".repeat(1900) }));
    out.insert("skipped".into(), json!(vec!["nep141:eth-0x0000000000000000000000000000000000000000.omft.near"; 4]));
    let answer = bounded(finish(out, "rescue", "under the trigger on both reads"));
    assert_eq!(answer["decision"], "rescue");
    assert!(answer.get("skipped").is_none());
    assert!(answer.get("rescue").is_some());
    assert!(answer.to_string().len() <= MAX_ANSWER_BYTES);
}
