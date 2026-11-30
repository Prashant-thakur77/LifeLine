//! OutLayer's entry point: the request on stdin, exactly one JSON value on stdout
//! (OutLayer reads stdout as the request's `Json` response format).

use std::io::{self, Read, Write};

fn main() {
    let mut input = String::new();
    // A read error leaves the input empty, which answers unknown: never a rescue.
    let _ = io::stdin().read_to_string(&mut input);

    #[cfg(target_os = "wasi")]
    let mut info = lifeline_health_check::http::HttpInfo;
    #[cfg(not(target_os = "wasi"))]
    let mut info = lifeline_health_check::NoNetwork;

    let out = lifeline_health_check::answer(&input, &mut info);
    let mut stdout = io::stdout();
    let _ = write!(stdout, "{out}");
    let _ = stdout.flush();
}
