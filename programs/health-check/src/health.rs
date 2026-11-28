//! A port of `parseClearinghouseState` in packages/hyperliquid/src/health.ts, with the
//! same rules and the same answers on the same recorded responses (tests/health.rs).
//!
//! Health covers cross margin only, because that's the balance a top-up adds to: both
//! sides are cross figures (`crossMarginSummary.accountValue` and
//! `crossMaintenanceMarginUsed`), never `marginSummary`, which also counts isolated
//! margin that can't save a cross position.

use crate::number::to_number;
use serde_json::{Map, Value};

/// Why a reading is unknown. Unknown has no snapshot on purpose, so a failed read
/// can't be mistaken for a safe account.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnknownReason {
    MalformedResponse,
    IsolatedOnly,
    InconsistentMargin,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Position {
    pub coin: String,
    /// Signed: negative is short.
    pub size: f64,
    pub entry_px: f64,
    pub liquidation_px: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub hl_address: String,
    pub account_value: f64,
    pub maintenance_margin_used: f64,
    /// `account_value / maintenance_margin_used`; infinite when the account holds nothing.
    pub health: f64,
    pub positions: Vec<Position>,
    /// The server's `time`, milliseconds since the epoch.
    pub time_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Health {
    Ok {
        snapshot: Snapshot,
        /// Isolated positions in this account. A top-up can't protect them.
        isolated_coins: Vec<String>,
    },
    Unknown(UnknownReason),
}

/// JavaScript's `Date` holds at most 8.64e15 ms either side of the epoch; a `time`
/// outside that is an invalid date there, so it is malformed here too.
const MAX_DATE_MS: f64 = 8.64e15;

fn record(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

struct Parsed {
    position: Position,
    isolated: bool,
}

fn parse_position(entry: &Value) -> Option<Parsed> {
    let p = record(record(entry)?.get("position")?)?;
    let coin = p.get("coin")?.as_str()?;
    let leverage = record(p.get("leverage")?)?;
    let isolated = match leverage.get("type")?.as_str()? {
        "cross" => false,
        "isolated" => true,
        _ => return None,
    };
    let size = to_number(p.get("szi")?)?;
    let entry_px = to_number(p.get("entryPx")?)?;
    // null is "no liquidation price"; a missing or non-numeric one is malformed.
    let liquidation_px = match p.get("liquidationPx")? {
        Value::Null => None,
        v => Some(to_number(v)?),
    };
    Some(Parsed { position: Position { coin: coin.to_owned(), size, entry_px, liquidation_px }, isolated })
}

/// Turns a `clearinghouseState` response into a health reading.
pub fn parse_clearinghouse_state(hl_address: &str, raw: &Value) -> Health {
    use UnknownReason::*;
    let malformed = Health::Unknown(MalformedResponse);

    let Some(raw) = record(raw) else { return malformed };
    let (Some(summary), Some(Value::Array(asset_positions))) =
        (raw.get("crossMarginSummary").and_then(record), raw.get("assetPositions"))
    else {
        return malformed;
    };

    let account_value = summary.get("accountValue").and_then(to_number);
    let maintenance = raw.get("crossMaintenanceMarginUsed").and_then(to_number);
    let (Some(account_value), Some(maintenance_margin_used)) = (account_value, maintenance) else { return malformed };
    if maintenance_margin_used < 0.0 {
        return malformed;
    }
    let Some(time_ms) = raw.get("time").and_then(to_number).filter(|t| t.abs() <= MAX_DATE_MS) else { return malformed };

    let Some(all) = asset_positions.iter().map(parse_position).collect::<Option<Vec<_>>>() else { return malformed };
    let isolated_coins: Vec<String> = all.iter().filter(|p| p.isolated).map(|p| p.position.coin.clone()).collect();
    let has_cross_positions = all.iter().any(|p| !p.isolated);

    // Zero margin only means "safe" when the account truly holds nothing.
    if maintenance_margin_used == 0.0 {
        if has_cross_positions {
            return Health::Unknown(InconsistentMargin);
        }
        if !isolated_coins.is_empty() {
            return Health::Unknown(IsolatedOnly);
        }
    }

    Health::Ok {
        isolated_coins,
        snapshot: Snapshot {
            hl_address: hl_address.to_owned(),
            account_value,
            maintenance_margin_used,
            health: if maintenance_margin_used == 0.0 { f64::INFINITY } else { account_value / maintenance_margin_used },
            positions: all.into_iter().map(|p| p.position).collect(),
            time_ms,
        },
    }
}
