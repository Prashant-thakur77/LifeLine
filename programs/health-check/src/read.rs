//! Step A4: the Hyperliquid reads (docs/v2-design.md §2, requests 1–3). They go through
//! the small `Info` trait, so this logic runs in native tests on recorded responses and
//! the wasm build sends the same requests over `wasi:http` (src/http.rs).
//!
//! It reads health the way `getHealth` in packages/hyperliquid/src/health.ts does, from
//! `clearinghouseState` only (the locked formula), and adds one thing the keeper doesn't
//! check: the margin mode, since portfolio margin liquidates on its own ratio, which
//! this health doesn't describe (CLAUDE.md, "Checked on 2026-11-24").

use crate::health::{parse_clearinghouse_state, Health, Snapshot, UnknownReason};
use serde_json::{json, Value};

/// Hyperliquid's mainnet API.
pub const HL_MAINNET: &str = "https://api.hyperliquid.xyz";
/// Hyperliquid's testnet API.
pub const HL_TESTNET: &str = "https://api.hyperliquid-testnet.xyz";

/// The info endpoint for an API base, only for the two bases a vault can name. The base
/// comes from the vault's input, which the vault builds from its own init arguments, so
/// a poker never chooses it; any other value is refused here too.
pub fn info_url(api: &str) -> Option<String> {
    (api == HL_MAINNET || api == HL_TESTNET).then(|| format!("{api}/info"))
}

/// One POST to a Hyperliquid info endpoint: the parsed JSON body, or why there is none.
pub trait Info {
    fn post(&mut self, url: &str, body: &Value) -> Result<Value, String>;
}

/// `userAbstraction`'s answer, as `modeOf` in packages/hyperliquid/src/account.ts reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Standard,
    Unified,
    Portfolio,
}

pub fn mode_of(raw: &Value) -> Option<Mode> {
    match raw.as_str()? {
        "disabled" | "default" => Some(Mode::Standard),
        "unifiedAccount" => Some(Mode::Unified),
        "portfolioMargin" => Some(Mode::Portfolio),
        _ => None,
    }
}

/// Why a reading is unknown: health.ts's reasons, plus the two the margin mode adds.
/// Unknown never rescues.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unknown {
    InvalidAddress,
    ApiError(String),
    Health(UnknownReason),
    UnknownMarginMode,
    PortfolioMargin,
}

impl Unknown {
    /// The code in the answer's `reason`: health.ts's names, so both sides read alike.
    pub fn code(&self) -> &'static str {
        match self {
            Unknown::InvalidAddress => "INVALID_ADDRESS",
            Unknown::ApiError(_) => "API_ERROR",
            Unknown::Health(UnknownReason::MalformedResponse) => "MALFORMED_RESPONSE",
            Unknown::Health(UnknownReason::IsolatedOnly) => "ISOLATED_ONLY",
            Unknown::Health(UnknownReason::InconsistentMargin) => "INCONSISTENT_MARGIN",
            Unknown::UnknownMarginMode => "UNKNOWN_MARGIN_MODE",
            Unknown::PortfolioMargin => "PORTFOLIO_MARGIN",
        }
    }
}

/// `^0x[0-9a-fA-F]{40}$`, health.ts's `ADDRESS`.
pub fn is_address(s: &str) -> bool {
    s.len() == 42 && s.starts_with("0x") && s[2..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// A status worth sending again: the server answered but may answer differently next
/// time. `isFinal` in packages/hyperliquid/src/info.ts, inverted.
pub fn should_retry(status: u16) -> bool {
    !(400..500).contains(&status) || status == 408 || status == 429
}

/// Requests 1 and 3: `clearinghouseState` from `url` (an `info_url`), parsed as health.ts
/// parses it.
pub fn read_health(info: &mut dyn Info, url: &str, address: &str) -> Result<Snapshot, Unknown> {
    if !is_address(address) {
        return Err(Unknown::InvalidAddress);
    }
    let raw = info.post(url, &json!({ "type": "clearinghouseState", "user": address })).map_err(Unknown::ApiError)?;
    match parse_clearinghouse_state(address, &raw) {
        Health::Ok { snapshot, .. } => Ok(snapshot),
        Health::Unknown(reason) => Err(Unknown::Health(reason)),
    }
}

/// Request 2: the margin mode. Portfolio margin, or a mode we don't know, is unknown.
pub fn read_mode(info: &mut dyn Info, url: &str, address: &str) -> Result<Mode, Unknown> {
    let raw = info.post(url, &json!({ "type": "userAbstraction", "user": address })).map_err(Unknown::ApiError)?;
    match mode_of(&raw) {
        Some(Mode::Portfolio) => Err(Unknown::PortfolioMargin),
        Some(mode) => Ok(mode),
        None => Err(Unknown::UnknownMarginMode),
    }
}

/// Requests 1 then 2: the account's health, known only when its margin mode is one the
/// health formula describes.
pub fn read_account(info: &mut dyn Info, url: &str, address: &str) -> Result<(Snapshot, Mode), Unknown> {
    let snapshot = read_health(info, url, address)?;
    let mode = read_mode(info, url, address)?;
    Ok((snapshot, mode))
}
