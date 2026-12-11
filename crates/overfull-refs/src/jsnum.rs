//! `String(number)` as JavaScript prints it.

/// The decimal text of a finite number: shortest round-trip digits, exponent form from
/// 1e21 up and below 1e-6, `-0` as `0`.
pub(crate) fn js_string(n: f64) -> String {
    if n == 0.0 {
        return "0".to_string();
    }
    if n < 0.0 {
        return format!("-{}", js_string(-n));
    }
    // `{:e}` gives the shortest digits and the exponent: "1.2345e-7".
    let sci = format!("{n:e}");
    let (mantissa, exp) = sci.split_once('e').expect("scientific form");
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let exp: i32 = exp.parse().expect("exponent");
    let k = i32::try_from(digits.len()).expect("short");
    let point = exp + 1;
    let zeros = |count: i32| "0".repeat(usize::try_from(count).unwrap_or(0));
    if k <= point && point <= 21 {
        format!("{digits}{}", zeros(point - k))
    } else if 0 < point && point <= 21 {
        let at = usize::try_from(point).expect("positive");
        format!("{}.{}", &digits[..at], &digits[at..])
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", zeros(-point))
    } else {
        let sign = if exp < 0 { '-' } else { '+' };
        let tail = format!("e{sign}{}", exp.abs());
        if k == 1 {
            format!("{digits}{tail}")
        } else {
            format!("{}.{}{tail}", &digits[..1], &digits[1..])
        }
    }
}
