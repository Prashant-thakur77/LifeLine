//! Requests 1–3 on recorded responses, with a fake info endpoint that records what it was sent.

use lifeline_health_check::health::UnknownReason;
use lifeline_health_check::read::{info_url, is_address, mode_of, read_account, read_health, read_mode, should_retry, Info, Mode, Unknown, HL_MAINNET, HL_TESTNET};
use serde_json::{json, Value};

const ADDRESS: &str = "0x1111111111111111111111111111111111111111";
const URL: &str = "https://api.hyperliquid.xyz/info";

fn recorded(text: &str) -> Value {
    serde_json::from_str(text).expect("a recorded fixture is JSON")
}
fn cross() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-cross.json"))
}
fn isolated_only() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-isolated-only.json"))
}

/// Answers each request type with a fixed result and keeps every body it was sent.
struct Fake {
    clearinghouse: Result<Value, String>,
    abstraction: Result<Value, String>,
    sent: Vec<Value>,
    urls: Vec<String>,
}

impl Fake {
    fn new(clearinghouse: Value, abstraction: &str) -> Self {
        Fake { clearinghouse: Ok(clearinghouse), abstraction: Ok(json!(abstraction)), sent: vec![], urls: vec![] }
    }
}

impl Info for Fake {
    fn post(&mut self, url: &str, body: &Value) -> Result<Value, String> {
        self.sent.push(body.clone());
        self.urls.push(url.to_owned());
        match body["type"].as_str() {
            Some("clearinghouseState") => self.clearinghouse.clone(),
            Some("userAbstraction") => self.abstraction.clone(),
            other => panic!("unexpected request {other:?}"),
        }
    }
}

#[test]
fn reads_health_then_mode_with_the_exact_request_bodies() {
    let mut info = Fake::new(cross(), "unifiedAccount");
    let (snapshot, mode) = read_account(&mut info, URL, ADDRESS).unwrap();
    assert_eq!(mode, Mode::Unified);
    assert_eq!(snapshot.hl_address, ADDRESS);
    assert!(snapshot.health.is_finite() && snapshot.health > 0.0);
    assert_eq!(
        info.sent,
        vec![json!({ "type": "clearinghouseState", "user": ADDRESS }), json!({ "type": "userAbstraction", "user": ADDRESS })]
    );
}

#[test]
fn the_health_read_matches_parse_clearinghouse_state_on_the_same_response() {
    use lifeline_health_check::health::{parse_clearinghouse_state, Health};
    let Health::Ok { snapshot: expected, .. } = parse_clearinghouse_state(ADDRESS, &cross()) else { panic!("fixture reads ok") };
    let mut info = Fake::new(cross(), "default");
    assert_eq!(read_health(&mut info, URL, ADDRESS).unwrap(), expected);
}

#[test]
fn an_invalid_address_is_unknown_and_sends_nothing() {
    for address in ["", "0x123", "1111111111111111111111111111111111111111xx", "0xZZ11111111111111111111111111111111111111", "0x11111111111111111111111111111111111111111"] {
        let mut info = Fake::new(cross(), "default");
        assert_eq!(read_account(&mut info, URL, address), Err(Unknown::InvalidAddress), "{address:?}");
        assert!(info.sent.is_empty());
    }
    assert!(is_address("0x1311b80F726cfA860b948037b455882713908De0"));
}

#[test]
fn a_failed_request_is_unknown_never_safe() {
    let mut info = Fake::new(cross(), "default");
    info.clearinghouse = Err("HTTP 500".into());
    assert_eq!(read_account(&mut info, URL, ADDRESS), Err(Unknown::ApiError("HTTP 500".into())));
    assert_eq!(info.sent.len(), 1, "no mode read after a failed health read");

    let mut info = Fake::new(cross(), "default");
    info.abstraction = Err("connection reset".into());
    assert_eq!(read_account(&mut info, URL, ADDRESS).unwrap_err().code(), "API_ERROR");
}

#[test]
fn health_unknowns_pass_through_with_health_ts_codes() {
    let mut info = Fake::new(isolated_only(), "default");
    let err = read_account(&mut info, URL, ADDRESS).unwrap_err();
    assert_eq!(err, Unknown::Health(UnknownReason::IsolatedOnly));
    assert_eq!(err.code(), "ISOLATED_ONLY");

    let mut info = Fake::new(json!({ "not": "a clearinghouse state" }), "default");
    assert_eq!(read_account(&mut info, URL, ADDRESS).unwrap_err().code(), "MALFORMED_RESPONSE");
}

#[test]
fn portfolio_margin_and_unknown_modes_are_unknown() {
    let mut info = Fake::new(cross(), "portfolioMargin");
    assert_eq!(read_account(&mut info, URL, ADDRESS), Err(Unknown::PortfolioMargin));
    for raw in ["dexAbstraction", "", "UNIFIEDACCOUNT"] {
        let mut info = Fake::new(cross(), raw);
        assert_eq!(read_mode(&mut info, URL, ADDRESS), Err(Unknown::UnknownMarginMode), "{raw:?}");
    }
}

#[test]
fn modes_read_as_account_ts_reads_them() {
    assert_eq!(mode_of(&json!("disabled")), Some(Mode::Standard));
    assert_eq!(mode_of(&json!("default")), Some(Mode::Standard));
    assert_eq!(mode_of(&json!("unifiedAccount")), Some(Mode::Unified));
    assert_eq!(mode_of(&json!("portfolioMargin")), Some(Mode::Portfolio));
    assert_eq!(mode_of(&json!(null)), None);
    assert_eq!(mode_of(&json!({ "mode": "default" })), None);
}

#[test]
fn retries_only_what_info_ts_retries() {
    for status in [500, 502, 503, 408, 429, 301] {
        assert!(should_retry(status), "{status}");
    }
    for status in [400, 401, 403, 404, 422] {
        assert!(!should_retry(status), "{status}");
    }
}

#[test]
fn only_the_two_hyperliquid_bases_give_an_info_url() {
    assert_eq!(info_url(HL_MAINNET).as_deref(), Some("https://api.hyperliquid.xyz/info"));
    assert_eq!(info_url(HL_TESTNET).as_deref(), Some("https://api.hyperliquid-testnet.xyz/info"));
    for other in ["", "https://api.hyperliquid.xyz/", "http://api.hyperliquid.xyz", "https://api.hyperliquid.xyz.evil.example", "https://API.hyperliquid.xyz", "https://evil.example"] {
        assert_eq!(info_url(other), None, "{other:?}");
    }
}

#[test]
fn every_read_goes_to_the_url_it_is_given() {
    let testnet = info_url(HL_TESTNET).unwrap();
    let mut info = Fake::new(cross(), "default");
    read_account(&mut info, &testnet, ADDRESS).unwrap();
    read_health(&mut info, &testnet, ADDRESS).unwrap();
    assert_eq!(info.urls, vec![testnet.clone(), testnet.clone(), testnet]);
}
