//! A port of `sizeRescue` in apps/keeper/src/sizing.ts: the same formula, the same float
//! operations in the same order, and the same answers on the same cases (tests/sizing.rs).
//!
//! How much to send: (needed + the quote's withdrawFee) × 1.01, cut to the caps and the
//! reserve. A limit too small to quote leaves the amount alone, so the policy engine
//! (and, in v2-beta, the vault) refuses it and names that limit instead of 1Click
//! rejecting it.

/// 2 USDC. On 2026-11-06 1Click rejected 1 USDC to Hyperliquid as too low and accepted
/// 2, so a smaller rescue would fail at the quote.
pub const MIN_RESCUE_UNITS: i128 = 2_000_000;

/// `MAX_QUOTE_SLIPPAGE_BPS` in packages/shared/src/constants.ts: 1%.
pub const MAX_QUOTE_SLIPPAGE_BPS: f64 = 100.0;

const USDC_UNITS: f64 = 1_000_000.0;
const BUFFER: f64 = 1.0 + MAX_QUOTE_SLIPPAGE_BPS / 10_000.0;

/// The policy fields sizing reads; amounts are USDC base units as decimal strings.
#[derive(Debug, Clone)]
pub struct SizingPolicy<'a> {
    pub target: f64,
    pub max_per_rescue: &'a str,
    pub max_per_day: &'a str,
}

#[derive(Debug, Clone)]
pub struct SizingInput<'a> {
    pub account_value: f64,
    pub maintenance_margin_used: f64,
    pub policy: SizingPolicy<'a>,
    pub withdraw_fee_usd: f64,
    /// The reserve, USDC base units.
    pub reserve: &'a str,
    /// Already sent in the last 24 hours, USDC base units.
    pub spent_today: u128,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RescueSize {
    /// USDC base units to send into 1Click.
    pub amount: u128,
    /// What it would take to reach the policy's target.
    pub needed_usd: f64,
    /// What this amount should deliver.
    pub usd_needed: f64,
    /// A cap or the reserve cut this below the full need.
    pub capped: bool,
}

/// `/^\d+$/` then `BigInt`, as `toUnits` does. A number too long for an i128 (39+
/// digits) caps at `i128::MAX` where JavaScript's BigInt would keep it exactly; either
/// way it is far above any amount, so it never cuts one.
fn to_units(value: &str) -> Option<i128> {
    if value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(value.parse::<i128>().unwrap_or(i128::MAX))
}

/// The rescue's size, or `None` when an input isn't a finite number (TypeScript would
/// throw at `BigInt(NaN)`): a size that can't be computed is never guessed.
pub fn size_rescue(input: &SizingInput) -> Option<RescueSize> {
    let SizingInput { account_value, maintenance_margin_used, policy, withdraw_fee_usd, reserve, spent_today } = input;
    let needed_usd = policy.target * maintenance_margin_used - account_value;

    // The small subtraction stops float noise from rounding a whole unit up.
    let wanted_units = (needed_usd.max(0.0) + withdraw_fee_usd) * BUFFER * USDC_UNITS;
    if !needed_usd.is_finite() || !wanted_units.is_finite() {
        return None;
    }
    let wanted = (wanted_units - 1e-6).ceil() as i128;

    let spent = i128::try_from(*spent_today).unwrap_or(i128::MAX);
    let limits = [
        to_units(policy.max_per_rescue),
        to_units(policy.max_per_day).map(|max| max.saturating_sub(spent)),
        to_units(reserve),
    ];

    let mut amount = wanted.max(MIN_RESCUE_UNITS);
    for limit in limits.into_iter().flatten() {
        if limit >= MIN_RESCUE_UNITS && amount > limit {
            amount = limit;
        }
    }

    Some(RescueSize {
        amount: amount as u128, // at least MIN_RESCUE_UNITS, so never negative
        needed_usd,
        usd_needed: amount as f64 / USDC_UNITS / BUFFER - withdraw_fee_usd,
        capped: amount < wanted,
    })
}
