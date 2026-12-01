//! `read::Info` and `oneclick::Quoter` over `wasi:http`, for the wasm32-wasip2 build
//! (docs/v2-design.md §2).
//!
//! OutLayer fails a run after two requests run past their timeout [S-WK L224], so a
//! transport error (which includes a timeout) is never sent again. Only an answer the
//! server gave and might give differently (5xx, 408, 429) is retried, as info.ts does.

use crate::oneclick::{Quoter, QUOTE_URL};
use crate::read::{should_retry, Info};
use serde_json::Value;
use std::time::Duration;
use wasi_http_client::Client;

const ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(200);

/// POSTs JSON and returns the JSON answer. An error answer's `message`, as 1Click sends
/// one, is kept in the error.
pub fn post_json(url: &str, body: &Value) -> Result<Value, String> {
    let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
    let mut failure = String::from("no attempt made");
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(RETRY_DELAY * 2u32.pow(attempt - 1));
        }
        let response = Client::new()
            .post(url)
            .header("content-type", "application/json")
            .body(&bytes)
            .connect_timeout(CONNECT_TIMEOUT)
            .send()
            .map_err(|e| e.to_string())?;
        let status = response.status();
        let text = response.body().map_err(|e| e.to_string())?;
        if (200..300).contains(&status) {
            return serde_json::from_slice(&text).map_err(|e| format!("not JSON: {e}"));
        }
        let message = serde_json::from_slice::<Value>(&text).ok().and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_owned));
        failure = match message {
            Some(m) => format!("HTTP {status}: {m}"),
            None => format!("HTTP {status}"),
        };
        if !should_retry(status) {
            break;
        }
    }
    Err(failure)
}

/// Hyperliquid's info endpoint and 1Click's quote endpoint, over `wasi:http`.
pub struct HttpInfo;

impl Info for HttpInfo {
    /// `url` is always an `info_url`: one of the two Hyperliquid bases, never the poker's.
    fn post(&mut self, url: &str, body: &Value) -> Result<Value, String> {
        post_json(url, body)
    }
}

impl Quoter for HttpInfo {
    fn quote(&mut self, body: &Value) -> Result<Value, String> {
        post_json(QUOTE_URL, body)
    }
}
