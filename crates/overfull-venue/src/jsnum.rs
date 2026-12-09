//! JavaScript number formatting and rounding, for messages and `data` objects that must be
//! byte-identical to the TypeScript.

use serde_json::{Number, Value};

/// A number as JavaScript's template literal prints it (no exponent for the sizes used here).
pub fn text(n: f64) -> String {
    if n == 0.0 {
        "0".into()
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{n:.0}")
    } else {
        format!("{n}")
    }
}

/// `Math.round`: halves round toward positive infinity.
pub fn round(n: f64) -> f64 {
    (n + 0.5).floor()
}

/// A JSON number the way `JSON.stringify` writes it: integral values as integers.
pub fn value(n: f64) -> Value {
    if !n.is_finite() {
        Value::Null
    } else if n.fract() == 0.0 && n.abs() < 9.0e15 {
        #[allow(clippy::cast_possible_truncation)]
        Value::from(n as i64)
    } else {
        Number::from_f64(n).map_or(Value::Null, Value::Number)
    }
}
