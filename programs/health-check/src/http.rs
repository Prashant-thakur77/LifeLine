//! `read::Info` over `wasi:http`, for the wasm32-wasip2 build (docs/v2-design.md §2).
//!
//! OutLayer fails a run after two requests run past their timeout [S-WK L224], so a
//! transport error (which includes a timeout) is never sent again. Only an answer the
//! server gave and might give differently (5xx, 408, 429) is retried, as info.ts does.

use crate::read::{should_retry, Info, INFO_URL};
use serde_json::Value;
use std::time::Duration;
use wasi_http_client::Client;

const ATTEMPTS: u32 = 3;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const RETRY_DELAY: Duration = Duration::from_millis(200);

pub struct HttpInfo;

impl Info for HttpInfo {
    fn post(&mut self, body: &Value) -> Result<Value, String> {
        let bytes = serde_json::to_vec(body).map_err(|e| e.to_string())?;
        let mut failure = String::from("no attempt made");
        for attempt in 0..ATTEMPTS {
            if attempt > 0 {
                std::thread::sleep(RETRY_DELAY * 2u32.pow(attempt - 1));
            }
            let response = Client::new()
                .post(INFO_URL)
                .header("content-type", "application/json")
                .body(&bytes)
                .connect_timeout(CONNECT_TIMEOUT)
                .send()
                .map_err(|e| e.to_string())?;
            let status = response.status();
            if (200..300).contains(&status) {
                let text = response.body().map_err(|e| e.to_string())?;
                return serde_json::from_slice(&text).map_err(|e| format!("not JSON: {e}"));
            }
            failure = format!("HTTP {status}");
            if !should_retry(status) {
                break;
            }
        }
        Err(failure)
    }
}
