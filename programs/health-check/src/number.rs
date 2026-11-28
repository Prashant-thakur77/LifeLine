//! A port of `toNumber` in packages/hyperliquid/src/parse.ts: Hyperliquid sends numbers
//! as strings, and anything that isn't a finite number is `None`, never zero.

use serde_json::Value;

/// A finite number from a JSON number or a numeric string, or `None`.
///
/// Like `Number(value.trim())` in JavaScript for every decimal string Hyperliquid sends.
/// It is stricter on two forms Hyperliquid never sends: JavaScript also reads hex,
/// octal and binary literals (`"0x10"`), which this refuses. Refusing only ever gives
/// `None`, which reads as unknown, never safe.
pub fn to_number(value: &Value) -> Option<f64> {
    let n = match value {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => {
            let s = s.trim();
            if s.is_empty() {
                return None;
            }
            s.parse::<f64>().ok()?
        }
        _ => return None,
    };
    n.is_finite().then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_numbers_and_numeric_strings() {
        assert_eq!(to_number(&json!(1.5)), Some(1.5));
        assert_eq!(to_number(&json!("106737.083711")), Some(106737.083711));
        assert_eq!(to_number(&json!(" -10.5 ")), Some(-10.5));
        assert_eq!(to_number(&json!("0.0")), Some(0.0));
        assert_eq!(to_number(&json!("1e3")), Some(1000.0));
    }

    #[test]
    fn refuses_anything_else() {
        for v in [json!(""), json!("   "), json!("abc"), json!("NaN"), json!("Infinity"), json!("inf"), json!("0x10"), json!(null), json!(true), json!([1]), json!({})] {
            assert_eq!(to_number(&v), None, "{v}");
        }
    }
}
