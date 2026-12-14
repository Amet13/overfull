//! The part of JavaScript's `Date.parse` that a `Retry-After` header needs: the three HTTP
//! date formats (RFC 1123, RFC 850, `asctime`) and ISO 8601. Anything else is NaN here; V8
//! reads more shapes (any text with a month name, for one), which no server sends. A date
//! without a zone is read as UTC (the TypeScript reads it in the local zone).

use regex::Regex;
use std::sync::LazyLock;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Days from 1970-01-01 to the given civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_number(name: &str) -> Option<i64> {
    let lower = name.to_ascii_lowercase();
    MONTHS
        .iter()
        .position(|m| lower.starts_with(m))
        .and_then(|i| i64::try_from(i + 1).ok())
}

#[allow(clippy::cast_precision_loss)]
fn millis(y: i64, mo: i64, d: i64, h: i64, mi: i64, s: i64, ms: i64, offset_min: i64) -> f64 {
    let days = days_from_civil(y, mo, d);
    ((((days * 24 + h) * 60 + mi - offset_min) * 60 + s) * 1000 + ms) as f64
}

fn num(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

/// The zone of a legacy date: `GMT`, `UTC`, `Z` or `+HHMM`, as minutes east of UTC.
fn zone_minutes(zone: Option<&str>) -> i64 {
    let Some(z) = zone else { return 0 };
    let z = z.trim();
    let sign = match z.as_bytes().first() {
        Some(b'+') => 1,
        Some(b'-') => -1,
        _ => return 0,
    };
    let digits: String = z[1..].chars().filter(char::is_ascii_digit).collect();
    if digits.len() < 4 {
        return 0;
    }
    sign * (num(&digits[..2]) * 60 + num(&digits[2..4]))
}

/// `Date.parse(text)` as milliseconds since the epoch, `None` for NaN.
#[must_use]
pub fn parse(text: &str) -> Option<f64> {
    static ISO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^([+-]\d{6}|\d{4})(?:-(\d{2})(?:-(\d{2}))?)?(?:T(\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?(Z|[+-]\d{2}:\d{2})?)?$",
        )
        .expect("regex")
    });
    // Tue, 15 Nov 1994 08:12:31 GMT   |   Sunday, 06-Nov-94 08:49:37 GMT
    static HTTP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:[A-Za-z]{3,9},?\s+)?(\d{1,2})[\s-]+([A-Za-z]{3,9})[\s-]+(\d{2,4})\s+(\d{1,2}):(\d{2})(?::(\d{2}))?(?:\s*(GMT|UTC|UT|Z|[+-]\d{4}))?$",
        )
        .expect("regex")
    });
    // Sun Nov  6 08:49:37 1994
    static ASCTIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"^(?:[A-Za-z]{3,9}\s+)?([A-Za-z]{3,9})\s+(\d{1,2})\s+(\d{1,2}):(\d{2})(?::(\d{2}))?\s+(\d{4})$",
        )
        .expect("regex")
    });
    let t = text.trim();
    if let Some(m) = ISO.captures(t) {
        let year = num(m.get(1)?.as_str());
        let month = m.get(2).map_or(1, |g| num(g.as_str()));
        let day = m.get(3).map_or(1, |g| num(g.as_str()));
        let (h, mi) = (
            m.get(4).map_or(0, |g| num(g.as_str())),
            m.get(5).map_or(0, |g| num(g.as_str())),
        );
        let s = m.get(6).map_or(0, |g| num(g.as_str()));
        let ms = m.get(7).map_or(0, |g| {
            let frac = format!("{:0<3}", g.as_str());
            num(&frac[..3])
        });
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) || h > 24 || mi > 59 || s > 59 {
            return None;
        }
        if h == 24 && (mi != 0 || s != 0 || ms != 0) {
            return None;
        }
        let offset = match m.get(8).map(|g| g.as_str()) {
            Some(z) if z != "Z" => {
                let sign = if z.starts_with('-') { -1 } else { 1 };
                sign * (num(&z[1..3]) * 60 + num(&z[4..6]))
            }
            _ => 0,
        };
        return Some(millis(year, month, day, h, mi, s, ms, offset));
    }
    if let Some(m) = HTTP.captures(t) {
        let month = month_number(m.get(2)?.as_str())?;
        let raw_year = m.get(3)?.as_str();
        let mut year = num(raw_year);
        if raw_year.len() <= 2 {
            year += if year < 50 { 2000 } else { 1900 };
        }
        let zone = zone_minutes(m.get(7).map(|g| g.as_str()));
        return Some(millis(
            year,
            month,
            num(m.get(1)?.as_str()),
            num(m.get(4)?.as_str()),
            num(m.get(5)?.as_str()),
            m.get(6).map_or(0, |g| num(g.as_str())),
            0,
            zone,
        ));
    }
    if let Some(m) = ASCTIME.captures(t) {
        let month = month_number(m.get(1)?.as_str())?;
        return Some(millis(
            num(m.get(6)?.as_str()),
            month,
            num(m.get(2)?.as_str()),
            num(m.get(3)?.as_str()),
            num(m.get(4)?.as_str()),
            m.get(5).map_or(0, |g| num(g.as_str())),
            0,
            0,
        ));
    }
    None
}
