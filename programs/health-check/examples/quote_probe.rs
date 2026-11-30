//! One live dry 1Click quote through the program's own code (oneclick.rs over wasi:http),
//! to check step A5 against the real API. Dry only: it never asks for a deposit address.
//!
//!   cargo build --release --target wasm32-wasip2 --example quote_probe
//!   echo '{"amount":"2000000","recipient":"0x…","refund_to":"demo.near"}' \
//!     | wasmtime run -S http target/wasm32-wasip2/release/examples/quote_probe.wasm
//!
//! Compare with `pnpm --filter intents live-quote 2 0x… demo.near`.

#[cfg(target_os = "wasi")]
fn main() {
    use lifeline_health_check::oneclick::{get_quote, Ask};
    use std::io::Read;
    use std::time::{SystemTime, UNIX_EPOCH};

    const NEAR_USDC: &str = "nep141:17208628f84f5d6ad33f0da3bbbeb27ffcb398eac501a31bd6ad2011e36133a1";
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).expect("stdin");
    let input: serde_json::Value = serde_json::from_str(&input).expect("JSON on stdin");
    let field = |k: &str| input[k].as_str().unwrap_or_else(|| panic!("{k} is missing")).to_owned();
    let (amount, recipient, refund_to) = (field("amount"), field("recipient"), field("refund_to"));
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    let ask = Ask { amount: &amount, recipient: &recipient, refund_to: &refund_to, origin_asset: NEAR_USDC, dry: true, now_ms };
    let one_click = lifeline_health_check::signed::public_key(lifeline_health_check::signed::ONE_CLICK_QUOTE_SIGNER).expect("1Click's key");
    let out = match get_quote(&mut lifeline_health_check::http::HttpInfo, &ask, &one_click) {
        Ok(q) => serde_json::json!({
            "quote_id": q.quote_id, "quoted_at": q.quoted_at, "amount_in": q.amount_in,
            "amount_out": q.amount_out, "min_amount_out": q.min_amount_out, "withdraw_fee": q.withdraw_fee,
            "deposit_address": q.deposit_address,
        }),
        Err(why) => serde_json::json!({ "refused": why }),
    };
    println!("{out}");
}

#[cfg(not(target_os = "wasi"))]
fn main() {
    eprintln!("build this for wasm32-wasip2 and run it with wasmtime run -S http");
}
