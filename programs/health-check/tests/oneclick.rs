//! 1Click quotes on the real responses packages/intents recorded (a dry and a live quote,
//! 6 November 2026): the request body, 1Click's signature checked first, and the refusal
//! of every answer that doesn't echo what was asked. To reach the checks behind the
//! signature, a changed quote is signed again with a throwaway key and checked against it.

use lifeline_health_check::oneclick::{check, get_quote, request, Ask, Quote, Quoter, Signed};
use lifeline_health_check::signed::{public_key, signed_payload, ONE_CLICK_QUOTE_SIGNER};
use lifeline_health_check::stand_in::sign;
use serde_json::{json, Value};

const USDC: &str = "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
/// Seed bytes 7, 7, 7, …: the throwaway key of fixtures/stand-in-quote.json.
const TEST_KEY: &str = "ed25519:99eUso3aSbE9tqGSTXzo3TLfKb9RkMTURrHKQ1K7Zh3StnzFNUx8FKCPPPPpR479qsw5zv2WNBKmgiz7WqgAJfM";

fn recorded(name: &str) -> Value {
    serde_json::from_str(match name {
        "dry" => include_str!("../../../packages/intents/test/recorded/quote-dry.json"),
        _ => include_str!("../../../packages/intents/test/recorded/quote-real.json"),
    })
    .unwrap()
}

fn one_click() -> ed25519_dalek::VerifyingKey {
    public_key(ONE_CLICK_QUOTE_SIGNER).unwrap()
}

fn test_signer() -> ed25519_dalek::VerifyingKey {
    let bytes = bs58::decode(TEST_KEY.strip_prefix("ed25519:").unwrap()).into_vec().unwrap();
    ed25519_dalek::VerifyingKey::from_bytes(bytes[32..].try_into().unwrap()).unwrap()
}

/// The quote with one change, signed again with the throwaway key.
fn changed(name: &str, change: impl Fn(&mut Value)) -> Value {
    let mut raw = recorded(name);
    change(&mut raw);
    raw["signature"] = json!(sign(&signed_payload(&raw), TEST_KEY).unwrap());
    raw
}

/// The ask that the recorded quotes answered.
fn ask(dry: bool) -> Ask<'static> {
    Ask { amount: "5000000", recipient: "0x1111111111111111111111111111111111111111", refund_to: "wrap.near", origin_asset: USDC, dry, now_ms: 1_793_952_867_573 }
}

#[test]
fn the_request_is_the_one_packages_intents_sends() {
    let body = request(&ask(true));
    assert_eq!(
        body,
        json!({
            "dry": true, "swapType": "EXACT_INPUT", "slippageTolerance": 100, "originAsset": USDC,
            "depositType": "ORIGIN_CHAIN", "destinationAsset": "1cs_v1:hypercore:hip1:0x6d1e7cde53ba9467b783cb7c530ce054",
            "amount": "5000000", "refundTo": "wrap.near", "refundType": "ORIGIN_CHAIN",
            "recipient": "0x1111111111111111111111111111111111111111", "recipientType": "DESTINATION_CHAIN",
            "deadline": "2026-11-06T08:19:27.573Z",
        })
    );
    let echoed = recorded("dry")["quoteRequest"].clone();
    for (k, v) in body.as_object().unwrap() {
        if k != "deadline" {
            assert_eq!(&echoed[k], v, "{k}");
        }
    }
}

#[test]
fn a_recorded_dry_quote_reads_with_no_deposit_address_and_nothing_to_sign_for() {
    let q = check(&recorded("dry"), &request(&ask(true)), &one_click()).unwrap();
    assert_eq!(
        q,
        Quote {
            quote_id: "a92af441-0a6a-4fb9-8b31-9eaf65cab328".into(),
            deposit_address: None,
            amount_in: "5000000".into(),
            amount_out: "468422200".into(),
            min_amount_out: "463427900".into(),
            withdraw_fee: "31530000".into(),
            quoted_at: "2026-11-06T08:14:27.920Z".into(),
            signed: None,
        }
    );
}

#[test]
fn a_recorded_live_quote_carries_the_text_and_signature_the_vault_checks() {
    let q = check(&recorded("real"), &request(&ask(false)), &one_click()).unwrap();
    assert_eq!(q.deposit_address.as_deref(), Some("94147b6fc4cdf438ec1968bec88c2e677e0f984a955f6ef3389f4be0dc4cd148"));
    let vault: Value = serde_json::from_str(include_str!("../../../contracts/vault/tests/fixtures/quote-real.json")).unwrap();
    assert_eq!(q.signed, Some(Signed { text: vault["payload"].as_str().unwrap().into(), signature: vault["signature"].as_str().unwrap().into() }));
}

#[test]
fn a_quote_one_click_didnt_sign_is_refused_before_anything_is_read() {
    // Re-signed with another key: 1Click's key refuses it.
    let raw = changed("real", |_| {});
    assert_eq!(check(&raw, &request(&ask(false)), &one_click()), Err("the quote's signature is invalid".into()));
    // A signed field changed and the old signature kept.
    let mut raw = recorded("real");
    raw["quoteRequest"]["recipient"] = json!("0x9999999999999999999999999999999999999999");
    assert_eq!(check(&raw, &request(&ask(false)), &one_click()), Err("the quote's signature is invalid".into()));
}

#[test]
fn a_changed_recipient_refund_account_or_asset_is_refused_by_name() {
    for (field, value, why) in [
        ("recipient", "0x9999999999999999999999999999999999999999", "the quote's recipient isn't the one asked for"),
        ("refundTo", "mallory.near", "the quote's refund account isn't the one asked for"),
        ("originAsset", "nep141:wrap.near", "the quote's origin asset isn't the one asked for"),
        ("destinationAsset", "1cs_v1:hypercore:erc20:0x6d1e7cde53ba9467b783cb7c530ce054", "the quote's destination asset isn't the one asked for"),
    ] {
        let raw = changed("real", |r| r["quoteRequest"][field] = json!(value));
        assert_eq!(check(&raw, &request(&ask(false)), &test_signer()), Err(why.to_owned()), "{field}");
    }
}

#[test]
fn any_other_changed_field_is_refused_but_the_deadline_isnt_compared() {
    for (field, value) in [("amount", json!("5000001")), ("dry", json!(true)), ("slippageTolerance", json!(500)), ("swapType", json!("EXACT_OUTPUT")), ("refundType", json!("INTENTS"))] {
        let raw = changed("real", |r| r["quoteRequest"][field] = value.clone());
        assert_eq!(check(&raw, &request(&ask(false)), &test_signer()), Err(format!("the quote doesn't answer what was asked: {field} differs")), "{field}");
    }
    let raw = changed("real", |r| r["quoteRequest"]["deadline"] = json!("2030-01-01T00:00:00.000Z"));
    assert!(check(&raw, &request(&ask(false)), &test_signer()).is_ok());
}

#[test]
fn a_dry_answer_to_a_live_ask_and_missing_fields_are_refused() {
    let raw = changed("dry", |r| r["quoteRequest"]["dry"] = json!(false));
    assert_eq!(check(&raw, &request(&ask(false)), &test_signer()), Err("a live quote has no deposit address".into()));

    for field in ["amountIn", "amountOut", "minAmountOut", "withdrawFee"] {
        let raw = changed("dry", |r| {
            r["quote"].as_object_mut().unwrap().remove(field);
        });
        assert_eq!(check(&raw, &request(&ask(true)), &test_signer()), Err("the quote is missing a field".into()), "{field}");
    }
    let raw = changed("dry", |r| {
        r.as_object_mut().unwrap().remove("quoteRequest");
    });
    assert!(check(&raw, &request(&ask(true)), &test_signer()).is_err());
}

struct Fixed(Result<Value, String>, Vec<Value>);
impl Quoter for Fixed {
    fn quote(&mut self, body: &Value) -> Result<Value, String> {
        self.1.push(body.clone());
        self.0.clone()
    }
}

#[test]
fn get_quote_sends_the_request_and_passes_errors_through() {
    let mut quoter = Fixed(Ok(recorded("dry")), vec![]);
    assert_eq!(get_quote(&mut quoter, &ask(true), &one_click()).unwrap().withdraw_fee, "31530000");
    assert_eq!(quoter.1, vec![request(&ask(true))]);

    let mut failing = Fixed(Err("HTTP 400: Amount is too low for the destination chain".into()), vec![]);
    assert_eq!(get_quote(&mut failing, &ask(true), &one_click()), Err("HTTP 400: Amount is too low for the destination chain".into()));
}
