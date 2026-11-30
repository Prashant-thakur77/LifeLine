//! `answer()` end to end on a scripted info endpoint: which requests it sends, and the
//! decision each reading gives.

use lifeline_health_check::answer;
use lifeline_health_check::read::Info;
use serde_json::{json, Value};
use std::collections::VecDeque;

const ADDRESS: &str = "0x1111111111111111111111111111111111111111";

/// The recorded cross account, with its account value set so health is `health`.
fn state(health: f64) -> Value {
    let mut raw: Value = serde_json::from_str(include_str!("../../../packages/hyperliquid/test/recorded/clearinghouse-cross.json")).unwrap();
    let maintenance: f64 = raw["crossMaintenanceMarginUsed"].as_str().unwrap().parse().unwrap();
    raw["crossMarginSummary"]["accountValue"] = json!(format!("{}", health * maintenance));
    raw
}

/// Answers requests in order from a script, and fails when it runs out.
struct Scripted {
    replies: VecDeque<Result<Value, String>>,
    sent: Vec<String>,
}

impl Scripted {
    fn new(replies: Vec<Result<Value, String>>) -> Self {
        Scripted { replies: replies.into(), sent: vec![] }
    }
}

impl Info for Scripted {
    fn post(&mut self, body: &Value) -> Result<Value, String> {
        self.sent.push(body["type"].as_str().unwrap().to_owned());
        self.replies.pop_front().unwrap_or_else(|| Err("script ran out".into()))
    }
}

fn input(trigger: f64) -> String {
    json!({ "v": 1, "user": "alice.testnet", "hl_address": ADDRESS, "trigger": trigger }).to_string()
}

#[test]
fn healthy_is_none_after_requests_1_and_2() {
    let mut info = Scripted::new(vec![Ok(state(2.5)), Ok(json!("default"))]);
    let out = answer(&input(1.5), &mut info);
    assert_eq!(info.sent, ["clearinghouseState", "userAbstraction"]);
    assert_eq!(out["decision"], "none");
    assert_eq!(out["user"], "alice.testnet");
    assert_eq!(out["hl_address"], ADDRESS);
    let health: f64 = out["health"].as_str().unwrap().parse().unwrap();
    assert!((health - 2.5).abs() < 1e-9, "{health}");
    let value: f64 = out["account_value"].as_str().unwrap().parse().unwrap();
    let margin: f64 = out["maintenance_margin"].as_str().unwrap().parse().unwrap();
    assert_eq!(value / margin, health, "health is exactly the two numbers the vault recomputes from");
    assert!(out["observed_at_ms"].as_u64().unwrap() > 1_600_000_000_000);
}

#[test]
fn under_the_trigger_reads_again_and_stays_unknown_until_a5() {
    let mut info = Scripted::new(vec![Ok(state(1.3)), Ok(json!("unifiedAccount")), Ok(state(1.25))]);
    let out = answer(&input(1.5), &mut info);
    assert_eq!(info.sent, ["clearinghouseState", "userAbstraction", "clearinghouseState"]);
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "under the trigger; the quote step (A5) isn't wired yet");
    let health: f64 = out["health"].as_str().unwrap().parse().unwrap();
    assert!((health - 1.25).abs() < 1e-9, "the second reading is reported: {health}");
}

#[test]
fn recovered_on_the_second_read_is_none() {
    let mut info = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Ok(state(1.6))]);
    let out = answer(&input(1.5), &mut info);
    assert_eq!(out["decision"], "none");
    assert_eq!(out["reason"], "recovered above the trigger on the second read");
}

#[test]
fn a_failed_second_read_is_unknown() {
    let mut info = Scripted::new(vec![Ok(state(1.3)), Ok(json!("default")), Err("HTTP 503".into())]);
    let out = answer(&input(1.5), &mut info);
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "API_ERROR: HTTP 503");
    assert!(out.get("health").is_none(), "no numbers from a failed read");
}

#[test]
fn portfolio_margin_is_unknown_even_when_healthy() {
    let mut info = Scripted::new(vec![Ok(state(3.0)), Ok(json!("portfolioMargin"))]);
    let out = answer(&input(1.5), &mut info);
    assert_eq!(out["decision"], "unknown");
    assert_eq!(out["reason"], "PORTFOLIO_MARGIN");
}

#[test]
fn an_invalid_address_sends_nothing() {
    let mut info = Scripted::new(vec![]);
    let out = answer(&json!({ "hl_address": "0x12", "trigger": 1.5 }).to_string(), &mut info);
    assert!(info.sent.is_empty());
    assert_eq!(out["reason"], "INVALID_ADDRESS");
}

#[test]
fn the_trigger_may_be_a_string() {
    let mut info = Scripted::new(vec![Ok(state(2.0)), Ok(json!("default"))]);
    let out = answer(&json!({ "hl_address": ADDRESS, "trigger": "1.5" }).to_string(), &mut info);
    assert_eq!(out["decision"], "none");
}
