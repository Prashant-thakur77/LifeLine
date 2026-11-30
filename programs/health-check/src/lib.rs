//! Lifeline v2-beta's health-check program: the code OutLayer will run in a TEE when
//! someone pokes the vault (docs/v2-design.md, §2 and §3.5).
//!
//! Steps A1–A4: the answer's shape, health from a `clearinghouseState` response, the
//! rescue size, and the Hyperliquid reads (requests 1–3). The reads go through
//! `read::Info`; the wasm32-wasip2 build sends them over `wasi:http` (src/http.rs).
//! The quote (A5) isn't wired yet, so the answer is never `rescue`.

#[cfg(target_os = "wasi")]
pub mod http;
pub mod health;
pub mod number;
pub mod oneclick;
pub mod read;
pub mod signed;
pub mod sizing;
pub mod stand_in;

use number::to_number;
use read::{read_account, read_health, Info, Unknown};
use serde_json::{json, Map, Value};

/// The answer format's version, the `v` the vault checks (docs/v2-design.md §3.5).
pub const ANSWER_VERSION: u64 = 1;

/// A number as the answer carries it: a string, so the vault parses it exactly. Health
/// with no positions is infinite, which JSON can't hold, so it reads "Infinity" as
/// JavaScript prints it.
pub fn number_text(x: f64) -> String {
    if x.is_infinite() {
        if x > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else {
        format!("{x}")
    }
}

fn unknown(base: Map<String, Value>, reason: &str) -> Value {
    let mut out = base;
    out.insert("decision".into(), json!("unknown"));
    out.insert("reason".into(), json!(reason));
    Value::Object(out)
}

fn unknown_from(base: Map<String, Value>, why: &Unknown) -> Value {
    match why {
        Unknown::ApiError(detail) => unknown(base, &format!("API_ERROR: {detail}")),
        other => unknown(base, other.code()),
    }
}

/// The program's answer to one run. The input is the vault's `input_data`
/// (docs/v2-design.md §3.3): this step reads `user`, `hl_address` and `trigger`.
///
/// - Any read that fails, or a margin mode the health formula doesn't describe, is
///   `unknown`, and unknown never rescues.
/// - Health at or above the trigger is `none`.
/// - Under the trigger, request 3 reads health again. Still under, it stays `unknown`
///   until the quote step (A5) exists; recovered, it is `none`.
pub fn answer(stdin: &str, info: &mut dyn Info) -> Value {
    let mut base = Map::new();
    base.insert("v".into(), json!(ANSWER_VERSION));
    let input = match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(input)) => input,
        Ok(_) => return unknown(base, "the input is not a JSON object"),
        Err(_) => return unknown(base, "the input is not JSON"),
    };
    if let Some(user) = input.get("user").and_then(Value::as_str) {
        base.insert("user".into(), json!(user));
    }
    let Some(address) = input.get("hl_address").and_then(Value::as_str) else {
        return unknown(base, "the input has no hl_address");
    };
    base.insert("hl_address".into(), json!(address));
    let Some(trigger) = input.get("trigger").and_then(to_number).filter(|t| *t > 0.0) else {
        return unknown(base, "the input has no positive trigger");
    };

    let first = match read_account(info, address) {
        Ok((snapshot, _mode)) => snapshot,
        Err(why) => return unknown_from(base, &why),
    };
    let (snapshot, decision, reason) = if first.health >= trigger {
        (first, "none", "at or above the trigger")
    } else {
        // Request 3: still under the trigger on a second read? (After the quote, in A5.)
        match read_health(info, address) {
            Err(why) => return unknown_from(base, &why),
            Ok(again) if again.health >= trigger => (again, "none", "recovered above the trigger on the second read"),
            Ok(again) => (again, "unknown", "under the trigger; the quote step (A5) isn't wired yet"),
        }
    };

    let mut out = base;
    out.insert("observed_at_ms".into(), json!(snapshot.time_ms as u64));
    out.insert("account_value".into(), json!(number_text(snapshot.account_value)));
    out.insert("maintenance_margin".into(), json!(number_text(snapshot.maintenance_margin_used)));
    out.insert("health".into(), json!(number_text(snapshot.health)));
    out.insert("decision".into(), json!(decision));
    out.insert("reason".into(), json!(reason));
    Value::Object(out)
}

/// What the program reads with outside a wasm32-wasip2 build: nothing. Every read fails,
/// so a native run answers unknown.
pub struct NoNetwork;

impl Info for NoNetwork {
    fn post(&mut self, _body: &Value) -> Result<Value, String> {
        Err("no network outside the wasm32-wasip2 build".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_unknown_never_rescue_for_bad_input() {
        for (input, reason) in [
            ("", "the input is not JSON"),
            ("not json", "the input is not JSON"),
            ("[1,2]", "the input is not a JSON object"),
            ("null", "the input is not a JSON object"),
            (r#"{"v":1,"user":"alice.testnet"}"#, "the input has no hl_address"),
            (r#"{"hl_address":"0x1111111111111111111111111111111111111111"}"#, "the input has no positive trigger"),
            (r#"{"hl_address":"0x1111111111111111111111111111111111111111","trigger":"0"}"#, "the input has no positive trigger"),
        ] {
            let out = answer(input, &mut NoNetwork);
            assert_eq!(out["v"], 1, "{input:?}");
            assert_eq!(out["decision"], "unknown", "{input:?}");
            assert_eq!(out["reason"], reason, "{input:?}");
        }
    }

    #[test]
    fn a_failed_read_is_unknown_with_its_detail() {
        let out = answer(r#"{"user":"alice.testnet","hl_address":"0x1111111111111111111111111111111111111111","trigger":1.5}"#, &mut NoNetwork);
        assert_eq!(out["user"], "alice.testnet");
        assert_eq!(out["decision"], "unknown");
        assert_eq!(out["reason"], "API_ERROR: no network outside the wasm32-wasip2 build");
    }

    #[test]
    fn numbers_print_as_javascript_prints_them() {
        assert_eq!(number_text(1.5), "1.5");
        assert_eq!(number_text(2.0), "2");
        assert_eq!(number_text(12345.678901), "12345.678901");
        assert_eq!(number_text(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_text(f64::INFINITY), "Infinity");
    }
}
