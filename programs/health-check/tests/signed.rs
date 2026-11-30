//! The signed-text port against the TypeScript and against 1Click itself: on real quotes,
//! the text equals what packages/intents built for the vault's fixture, and 1Click's own
//! signature verifies over it, which it would not if one byte differed.

use lifeline_health_check::signed::{is_signed, public_key, signed_payload, verified, ONE_CLICK_QUOTE_SIGNER};
use serde_json::{json, Value};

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

#[test]
fn the_live_quotes_text_is_the_one_typescript_built_for_the_vault() {
    let vault: Value = serde_json::from_str(include_str!("../../../contracts/vault/tests/fixtures/quote-real.json")).unwrap();
    assert_eq!(signed_payload(&recorded("real")), vault["payload"].as_str().unwrap());
    assert_eq!(recorded("real")["signature"], vault["signature"]);
}

#[test]
fn one_clicks_signature_verifies_on_real_dry_and_live_quotes() {
    for name in ["dry", "real"] {
        let raw = recorded(name);
        let (text, signature) = verified(&raw, &one_click()).unwrap_or_else(|| panic!("{name}: 1Click's signature should verify"));
        assert_eq!(signature, raw["signature"].as_str().unwrap());
        assert!(text.contains("\"timestamp\""), "{name}");
    }
    // A dry quote signs only the amounts: no deposit address or fee.
    let dry = signed_payload(&recorded("dry"));
    assert!(!dry.contains("withdrawFee") && !dry.contains("depositAddress"));
    let live = signed_payload(&recorded("real"));
    assert!(live.contains("\"depositAddress\":\"94147b6fc4cdf438ec1968bec88c2e677e0f984a955f6ef3389f4be0dc4cd148\""));
}

#[test]
fn the_mainnet_rescues_quote_and_signature_verify() {
    let tx: Value = serde_json::from_str(include_str!("../../../contracts/vault/tests/fixtures/mainnet-rescue-2026-11-14.json")).unwrap();
    let args = &tx["args"];
    assert!(is_signed(args["quote"].as_str().unwrap(), args["signature"].as_str().unwrap(), &one_click()));
}

#[test]
fn every_signed_field_changed_breaks_the_signature() {
    for (part, field, value) in [
        ("quoteRequest", "recipient", json!("0x9999999999999999999999999999999999999999")),
        ("quoteRequest", "refundTo", json!("mallory.near")),
        ("quoteRequest", "amount", json!("5000001")),
        ("quoteRequest", "destinationAsset", json!("1cs_v1:hypercore:erc20:0x6d1e7cde53ba9467b783cb7c530ce054")),
        ("quote", "deadline", json!("2030-01-01T00:00:00.000Z")),
        ("quote", "depositAddress", json!("lifeline-hq.near")),
        ("quote", "amountOut", json!("500000000")),
        ("quote", "withdrawFee", json!("0")),
    ] {
        let mut raw = recorded("real");
        raw[part][field] = value;
        assert!(verified(&raw, &one_click()).is_none(), "{part}.{field}");
    }
    let mut raw = recorded("real");
    raw["timestamp"] = json!("2026-11-06T08:14:29.000Z");
    assert!(verified(&raw, &one_click()).is_none(), "timestamp");
}

#[test]
fn what_one_click_doesnt_sign_can_change_without_breaking_it() {
    let mut raw = recorded("real");
    raw["quoteRequest"]["appFees"] = json!([{ "recipient": "mallory.near", "fee": 500 }]);
    raw["correlationId"] = json!("another-id");
    raw["quoteRequest"]["confidentiality"] = json!("private");
    // On a live quote the quote's own deadline replaces the request's, as in signed.ts.
    raw["quoteRequest"]["deadline"] = json!("2030-01-01T00:00:00.000Z");
    assert!(verified(&raw, &one_click()).is_some());
}

#[test]
fn javascript_rules_for_missing_and_falsy_fields() {
    let raw = json!({
        "quoteRequest": { "dry": false, "amount": "5", "deadline": "R", "quoteWaitingTimeMs": 0, "referral": "", "customRecipientMsg": null, "virtualChainRecipient": "v" },
        "quote": { "amountIn": "5", "refundFee": "0", "timeEstimate": 0, "depositMemo": null, "withdrawFee": "1" },
        "timestamp": "T",
    });
    // 0, "" and null under present() are left out; "0" is kept; the quote has no deadline,
    // so the request's is replaced by undefined and neither is in the text.
    assert_eq!(
        signed_payload(&raw),
        r#"{"amount":"5","amountIn":"5","dry":false,"refundFee":"0","timestamp":"T","virtualChainRecipient":"v","withdrawFee":"1"}"#
    );
    // On a dry quote the request's deadline stays, and a null outside present() is kept.
    let dry = json!({ "quoteRequest": { "dry": true, "deadline": "R", "recipient": null }, "quote": { "amountOut": "1", "withdrawFee": "1" } });
    assert_eq!(signed_payload(&dry), r#"{"amountOut":"1","deadline":"R","dry":true,"recipient":null}"#);
}

#[test]
fn bad_signatures_and_keys_are_refused() {
    let raw = recorded("real");
    let text = signed_payload(&raw);
    for signature in ["", "ed25519:", "ed25519:abc", "5AGGMx4WEtYUXAnLHLgQjyotzqX8e98XHhhNt8Mmr7wPVfVp3zJz9Kw5FCFwHrKxzZ4T2nSGpCY5eXw2TdrVCSeF"] {
        assert!(!is_signed(&text, signature, &one_click()), "{signature:?}");
    }
    assert!(public_key("ed25519:abc").is_err());
    assert!(public_key("ed25519:not-base58!").is_err());
}
