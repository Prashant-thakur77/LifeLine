//! Every case in apps/keeper/test/sizing.test.ts, with the same inputs and the same
//! expected answers. That suite keeps its cases inline (no fixture file), so they are
//! carried over one for one, each under its TypeScript test's name. The policy is
//! POLICY_DEFAULTS from packages/shared/src/constants.ts: target 2.0, 25 USDC per
//! rescue, 50 USDC per day.

use lifeline_health_check::sizing::{size_rescue, RescueSize, SizingInput, SizingPolicy, MIN_RESCUE_UNITS};

const FEE: f64 = 0.3153;

struct Case<'a> {
    account_value: f64,
    maintenance_margin_used: f64,
    target: f64,
    max_per_rescue: &'a str,
    reserve: &'a str,
    spent: u128,
    fee: f64,
}

impl Default for Case<'_> {
    fn default() -> Self {
        Case { account_value: 0.0, maintenance_margin_used: 0.0, target: 2.0, max_per_rescue: "25000000", reserve: "100000000", spent: 0, fee: FEE }
    }
}

fn size(c: Case) -> RescueSize {
    size_rescue(&SizingInput {
        account_value: c.account_value,
        maintenance_margin_used: c.maintenance_margin_used,
        policy: SizingPolicy { target: c.target, max_per_rescue: c.max_per_rescue, max_per_day: "50000000" },
        withdraw_fee_usd: c.fee,
        reserve: c.reserve,
        spent_today: c.spent,
    })
    .expect("finite inputs size")
}

/// The snapshot helper in sizing.test.ts: `snapshot(accountValue, maintenanceMarginUsed)`.
fn snapshot<'a>(account_value: f64, maintenance_margin_used: f64) -> Case<'a> {
    Case { account_value, maintenance_margin_used, ..Case::default() }
}

/// vitest's `toBeCloseTo(expected, digits)`: |a − b| < 10^−digits / 2.
fn close_to(actual: f64, expected: f64, digits: i32) {
    assert!((actual - expected).abs() < 10f64.powi(-digits) / 2.0, "{actual} is not close to {expected} ({digits} digits)");
}

#[test]
fn sends_the_need_plus_the_live_fee_plus_1_percent() {
    // target 2 × 10 − 17 = 3 needed; (3 + 0.3153) × 1.01 = 3.348453
    let result = size(snapshot(17.0, 10.0));
    assert_eq!(result.amount, 3_348_453);
    close_to(result.needed_usd, 3.0, 6);
    close_to(result.usd_needed, 3.0, 4);
    assert!(!result.capped);
}

#[test]
fn uses_the_policys_target() {
    // target 3 × 10 − 17 = 13 needed; (13 + 0.3153) × 1.01 = 13.448453
    assert_eq!(size(Case { target: 3.0, ..snapshot(17.0, 10.0) }).amount, 13_448_453);
}

#[test]
fn uses_the_fee_it_is_given_not_a_fixed_one() {
    assert_eq!(size(Case { fee: 1.0, ..snapshot(17.0, 10.0) }).amount, 4_040_000); // (3 + 1) × 1.01
}

#[test]
fn cuts_to_the_per_rescue_cap_and_lowers_usd_needed_to_match() {
    // 40 needed, but the cap is 25.
    let result = size(snapshot(10.0, 25.0));
    assert_eq!(result.amount, 25_000_000);
    assert!(result.capped);
    close_to(result.usd_needed, 25.0 / 1.01 - FEE, 6);
    close_to(result.needed_usd, 40.0, 6);
}

#[test]
fn cuts_to_what_is_left_of_the_daily_cap() {
    let result = size(Case { spent: 40_000_000, ..snapshot(10.0, 25.0) });
    assert_eq!(result.amount, 10_000_000);
    assert!(result.capped);
}

#[test]
fn cuts_to_the_reserve() {
    let result = size(Case { reserve: "8000000", ..snapshot(10.0, 25.0) });
    assert_eq!(result.amount, 8_000_000);
    assert!(result.capped);
}

#[test]
fn raises_a_tiny_rescue_to_the_minimum_1click_accepts() {
    // 0.1 needed, which would quote below the minimum and be rejected.
    let result = size(snapshot(19.9, 10.0));
    assert_eq!(result.amount, MIN_RESCUE_UNITS as u128);
    assert!(result.usd_needed > 0.0);
}

#[test]
fn keeps_the_amount_when_a_limit_is_below_the_minimum_so_the_engine_names_that_limit() {
    // A cut to 0.5 USDC couldn't be quoted, and the reason would be lost.
    assert!(size(Case { reserve: "500000", ..snapshot(17.0, 10.0) }).amount > 500_000);
    assert!(size(Case { spent: 50_000_000, ..snapshot(17.0, 10.0) }).amount > 0);
    assert!(size(Case { max_per_rescue: "0", ..snapshot(17.0, 10.0) }).amount > 0);
}

#[test]
fn always_asks_to_deliver_something_positive() {
    for reserve in ["2000000", "3000000", "100000000"] {
        assert!(size(Case { reserve, ..snapshot(10.0, 25.0) }).usd_needed > 0.0, "reserve {reserve}");
    }
}

#[test]
fn never_returns_a_fractional_base_unit() {
    // The amount is an integer type here, so this pins it to the base unit TypeScript's
    // sizeRescue gave for the same input on 2026-11-29.
    assert_eq!(size(snapshot(17.123456789, 10.987654321)).amount, 5_218_824);
}

// ---- Rust only ----

#[test]
fn refuses_to_size_from_numbers_that_are_not_finite() {
    for (account_value, margin, fee) in [(f64::NAN, 10.0, FEE), (17.0, f64::INFINITY, FEE), (17.0, 10.0, f64::NAN)] {
        let input = SizingInput {
            account_value,
            maintenance_margin_used: margin,
            policy: SizingPolicy { target: 2.0, max_per_rescue: "25000000", max_per_day: "50000000" },
            withdraw_fee_usd: fee,
            reserve: "100000000",
            spent_today: 0,
        };
        assert_eq!(size_rescue(&input), None, "{account_value} {margin} {fee}");
    }
}

#[test]
fn reads_a_cap_that_is_not_a_whole_number_of_units_as_no_cap_as_typescript_does() {
    // toUnits gives null for "25.5" or "", and a null limit doesn't cut: (40 + 0.3153) × 1.01,
    // under the 50 USDC daily cap. Expected values in this section are what the
    // TypeScript sizeRescue returned for the same inputs on 2026-11-29.
    assert_eq!(size(Case { max_per_rescue: "25.5", ..snapshot(10.0, 25.0) }).amount, 40_718_453);
    assert_eq!(size(Case { reserve: "", ..snapshot(17.0, 10.0) }).amount, 3_348_453);
}

#[test]
fn reads_a_cap_too_long_for_i128_as_no_cut() {
    let huge = "9".repeat(45);
    assert_eq!(size(Case { reserve: &huge, ..snapshot(17.0, 10.0) }).amount, 3_348_453);
}
