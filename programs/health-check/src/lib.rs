//! Lifeline v2-beta's health-check program: the code OutLayer will run in a TEE when
//! someone pokes the vault (docs/v2-design.md, §2 and §3.5).
//!
//! Steps A1–A3 only: the answer's shape, health from a `clearinghouseState` response,
//! and the rescue size. No network yet: everything here is a pure function.

pub mod health;
pub mod number;
pub mod read;
pub mod sizing;

use serde_json::{json, Value};

/// The answer format's version, the `v` the vault checks (docs/v2-design.md §3.5).
pub const ANSWER_VERSION: u64 = 1;

/// The program's answer to one run. Until the reads are wired (step A4) it is always
/// `unknown`, and unknown never rescues.
pub fn answer(stdin: &str) -> Value {
    let reason = match serde_json::from_str::<Value>(stdin) {
        Ok(Value::Object(_)) => "health reads are not wired yet",
        Ok(_) => "the input is not a JSON object",
        Err(_) => "the input is not JSON",
    };
    json!({ "v": ANSWER_VERSION, "decision": "unknown", "reason": reason })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_unknown_with_the_format_version() {
        let out = answer(r#"{"v":1,"user":"alice.testnet"}"#);
        assert_eq!(out["v"], 1);
        assert_eq!(out["decision"], "unknown");
        assert_eq!(out["reason"], "health reads are not wired yet");
    }

    #[test]
    fn answers_unknown_never_rescue_for_bad_input() {
        for (input, reason) in [("", "the input is not JSON"), ("not json", "the input is not JSON"), ("[1,2]", "the input is not a JSON object"), ("null", "the input is not a JSON object")] {
            let out = answer(input);
            assert_eq!(out["decision"], "unknown", "{input:?}");
            assert_eq!(out["reason"], reason, "{input:?}");
        }
    }
}
