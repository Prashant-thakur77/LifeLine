//! The same recorded responses, and the same cases, as packages/hyperliquid/test/health.test.ts.
//! The fixtures are read from packages/hyperliquid itself, not copied, so the two can't drift.

use lifeline_health_check::health::{parse_clearinghouse_state, Health, Position, Snapshot, UnknownReason};
use serde_json::{json, Value};

const ADDRESS: &str = "0x1111111111111111111111111111111111111111";

fn recorded(text: &str) -> Value {
    serde_json::from_str(text).expect("a recorded fixture is JSON")
}
fn cross() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-cross.json"))
}
fn isolated_only() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-isolated-only.json"))
}
fn mixed() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-mixed-constructed.json"))
}
fn no_positions() -> Value {
    recorded(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-no-positions.json"))
}

fn ok(raw: &Value) -> (Snapshot, Vec<String>) {
    match parse_clearinghouse_state(ADDRESS, raw) {
        Health::Ok { snapshot, isolated_coins } => (snapshot, isolated_coins),
        Health::Unknown(reason) => panic!("expected ok, got {reason:?}"),
    }
}
fn unknown(raw: &Value) -> UnknownReason {
    match parse_clearinghouse_state(ADDRESS, raw) {
        Health::Unknown(reason) => reason,
        Health::Ok { snapshot, .. } => panic!("expected unknown, got health {}", snapshot.health),
    }
}
/// The cross fixture with one change, the way the TypeScript tests spread `...cross`.
fn cross_with(edit: impl FnOnce(&mut Value)) -> Value {
    let mut raw = cross();
    edit(&mut raw);
    raw
}
fn position_with(key: &str, value: Value) -> Value {
    cross_with(|raw| raw["assetPositions"][0]["position"][key] = value)
}

// ---- parseClearinghouseState on recorded responses ----

#[test]
fn computes_health_for_a_cross_account_as_account_value_over_maintenance_margin() {
    let (snapshot, _) = ok(&cross());
    assert_eq!(snapshot.account_value, 106737.083711);
    assert_eq!(snapshot.maintenance_margin_used, 8289.285705);
    // The same IEEE division TypeScript does, so exactly equal, not just close.
    assert_eq!(snapshot.health, 106737.083711 / 8289.285705);
    assert_eq!(snapshot.hl_address, ADDRESS);
}

#[test]
fn maps_a_position_to_coin_signed_size_entry_and_liquidation_price() {
    let (snapshot, _) = ok(&cross());
    assert_eq!(snapshot.positions, vec![Position { coin: "ETH".into(), size: 184.5755, entry_px: 2698.87, liquidation_px: Some(1446.5304976853) }]);
}

#[test]
fn uses_the_servers_time_as_the_snapshot_time() {
    let raw = cross();
    assert_eq!(ok(&raw).0.time_ms, raw["time"].as_f64().unwrap());
}

#[test]
fn reports_health_as_infinity_when_there_are_no_positions() {
    let (snapshot, isolated_coins) = ok(&no_positions());
    assert_eq!(snapshot.health, f64::INFINITY);
    assert!(snapshot.positions.is_empty());
    assert!(isolated_coins.is_empty());
}

#[test]
fn refuses_to_call_an_isolated_only_account_safe_though_its_cross_margin_is_0() {
    assert_eq!(unknown(&isolated_only()), UnknownReason::IsolatedOnly);
}

#[test]
fn takes_account_value_from_the_cross_summary_which_excludes_isolated_margin() {
    let raw = mixed();
    let (snapshot, _) = ok(&raw);
    let total: f64 = raw["marginSummary"]["accountValue"].as_str().unwrap().parse().unwrap();
    let cross_value: f64 = raw["crossMarginSummary"]["accountValue"].as_str().unwrap().parse().unwrap();
    assert!(total > snapshot.account_value);
    assert_eq!(snapshot.account_value, cross_value);
    assert_eq!(snapshot.health, 106737.083711 / 8289.285705);
}

#[test]
fn names_isolated_coins_which_a_top_up_cannot_protect_and_still_lists_them() {
    let (snapshot, isolated_coins) = ok(&mixed());
    assert_eq!(isolated_coins, vec!["BTC", "SOL"]);
    assert_eq!(snapshot.positions.iter().map(|p| p.coin.as_str()).collect::<Vec<_>>(), vec!["ETH", "BTC", "SOL"]);
}

// ---- parseClearinghouseState on bad data ----

#[test]
fn keeps_a_null_liquidation_price() {
    assert_eq!(ok(&position_with("liquidationPx", Value::Null)).0.positions[0].liquidation_px, None);
}

#[test]
fn keeps_a_short_positions_negative_size() {
    assert_eq!(ok(&position_with("szi", json!("-0.5"))).0.positions[0].size, -0.5);
}

#[test]
fn reports_health_below_1_rather_than_hiding_a_losing_account() {
    let raw = cross_with(|raw| raw["crossMarginSummary"]["accountValue"] = json!("-10.5"));
    assert!(ok(&raw).0.health < 0.0);
}

#[test]
fn is_unknown_when_cross_positions_exist_but_maintenance_margin_reads_0() {
    let raw = cross_with(|raw| raw["crossMaintenanceMarginUsed"] = json!("0.0"));
    assert_eq!(unknown(&raw), UnknownReason::InconsistentMargin);
}

#[test]
fn is_unknown_never_safe_given_malformed_data() {
    let remove = |key: &'static str| cross_with(move |raw| _ = raw.as_object_mut().unwrap().remove(key));
    let cases: Vec<(&str, Value)> = vec![
        ("null", Value::Null),
        ("a string", json!("oops")),
        ("an empty object", json!({})),
        ("a missing margin field", remove("crossMaintenanceMarginUsed")),
        ("a non-numeric account value", cross_with(|raw| raw["crossMarginSummary"] = json!({ "accountValue": "abc" }))),
        ("an empty-string margin", cross_with(|raw| raw["crossMaintenanceMarginUsed"] = json!(""))),
        ("a negative margin", cross_with(|raw| raw["crossMaintenanceMarginUsed"] = json!("-1"))),
        ("a missing time", remove("time")),
        ("positions that are not a list", cross_with(|raw| raw["assetPositions"] = json!({}))),
        ("an unknown margin mode", position_with("leverage", json!({ "type": "portfolio" }))),
        ("a position with a bad size", position_with("szi", json!("NaN"))),
    ];
    for (name, raw) in cases {
        assert_eq!(parse_clearinghouse_state(ADDRESS, &raw), Health::Unknown(UnknownReason::MalformedResponse), "given {name}");
    }
}

// ---- Rust only: where JavaScript's own rules decide ----

#[test]
fn is_unknown_given_a_missing_liquidation_price_which_typescript_also_refuses() {
    // TypeScript: liquidationPx undefined -> toNumber gives null and it isn't null -> malformed.
    let raw = cross_with(|raw| _ = raw["assetPositions"][0]["position"].as_object_mut().unwrap().remove("liquidationPx"));
    assert_eq!(unknown(&raw), UnknownReason::MalformedResponse);
}

#[test]
fn is_unknown_given_a_time_javascript_cannot_hold_as_a_date() {
    let raw = cross_with(|raw| raw["time"] = json!(8.7e15));
    assert_eq!(unknown(&raw), UnknownReason::MalformedResponse);
}
