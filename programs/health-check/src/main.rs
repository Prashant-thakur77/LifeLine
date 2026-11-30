//! OutLayer's entry point: the request on stdin, exactly one JSON value on stdout
//! (OutLayer reads stdout as the request's `Json` response format).

use std::io::{self, Read, Write};
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let mut input = String::new();
    // A read error leaves the input empty, which answers unknown: never a rescue.
    let _ = io::stdin().read_to_string(&mut input);

    let env = lifeline_health_check::Env {
        now_ms: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0),
        // Testnet only: the stand-in quote key, an OutLayer secret (docs/v2-design.md §3.7).
        stand_in_key: std::env::var("STAND_IN_QUOTE_KEY").ok().filter(|k| !k.trim().is_empty()),
    };

    #[cfg(target_os = "wasi")]
    let mut net = lifeline_health_check::http::HttpInfo;
    #[cfg(not(target_os = "wasi"))]
    let mut net = lifeline_health_check::NoNetwork;

    let out = lifeline_health_check::answer(&input, &mut net, &env);
    let mut stdout = io::stdout();
    let _ = write!(stdout, "{out}");
    let _ = stdout.flush();
}
