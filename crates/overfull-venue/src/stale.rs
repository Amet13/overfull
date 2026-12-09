//! `venue-profile-stale` and the past-edition page limit warning, ported from `stale.ts`.
//!
//! Dates are the JavaScript `Date.UTC` values of `YYYY-MM-DD` strings (months and days that
//! overflow roll over, years 0 to 99 mean 1900 to 1999), and `now` is a time in
//! milliseconds since the epoch.

use crate::types::VenueProfile;
use overfull_model::{CheckId, Problem, Severity};
use serde_json::{Map, Value};

/// A profile is flagged when its `checkedOn` date is more than this many months old.
pub const STALE_AFTER_MONTHS: i64 = 14;

/// A profile is flagged this many days after its edition's submission deadline.
pub const DEADLINE_GRACE_DAYS: i64 = 30;

const DAY_MS: f64 = 86_400_000.0;

/// Days since 1970-01-01 of a proleptic Gregorian date; `month0` may be any integer.
fn days_from_civil(year: i64, month0: i64, day: i64) -> i64 {
    let y = year + month0.div_euclid(12);
    let m = month0.rem_euclid(12) + 1;
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + (day - 1)
}

/// (year, month 0 to 11, day of month) of a day count.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m - 1, d)
}

/// `Date.UTC` of `^(\d{4})-(\d{2})-(\d{2})$` as a day count, or `None` for another shape.
fn utc_day(s: Option<&str>) -> Option<i64> {
    let b = s?.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| -> Option<i64> {
        let part = &b[r];
        if part.iter().all(u8::is_ascii_digit) {
            std::str::from_utf8(part).ok()?.parse().ok()
        } else {
            None
        }
    };
    let (mut y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if y < 100 {
        y += 1900;
    }
    Some(days_from_civil(y, m - 1, d))
}

/// Days since the submission deadline of the profile's edition, when that is more than
/// `DEADLINE_GRACE_DAYS`: the profile describes a past edition.
#[must_use]
pub fn days_past_edition(profile: &VenueProfile, now_ms: f64) -> Option<i64> {
    let deadline = utc_day(profile.deadline.as_deref())?;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let days = ((now_ms - deadline as f64 * DAY_MS) / DAY_MS).floor() as i64;
    (days > DEADLINE_GRACE_DAYS).then_some(days)
}

/// A past edition's page limit may not be the next one's: `page-limit-exceeded` becomes a
/// warning that says so.
#[must_use]
pub fn past_edition_limits(
    profile: &VenueProfile,
    now_ms: f64,
    problems: Vec<Problem>,
) -> Vec<Problem> {
    if days_past_edition(profile, now_ms).is_none() {
        return problems;
    }
    let edition = match &profile.year {
        Some(y @ crate::types::Year::Number(_)) => format!("the {} edition", y.display()),
        _ => "a past edition".to_string(),
    };
    let deadline = profile.deadline.as_deref().unwrap_or("");
    problems
        .into_iter()
        .map(|mut p| {
            if p.rule == "page-limit-exceeded" && p.severity == Severity::Error {
                p.severity = Severity::Warning;
                p.message = format!(
                    "{}. That is the limit of {edition}, whose deadline ({deadline}) has passed: check the current call for papers",
                    p.message
                );
            }
            p
        })
        .collect()
}

/// Info note when the venue profile is for an edition whose submission deadline passed more
/// than 30 days ago, or else when it was last compared with the official pages long ago.
#[must_use]
pub fn stale_profile_problems(profile: &VenueProfile, now_ms: f64) -> Vec<Problem> {
    let sources = match profile.source.as_deref() {
        Some(s) if !s.is_empty() => format!(" ({})", s.join(", ")),
        _ => String::new(),
    };
    let mut data = Map::new();
    data.insert("profile".into(), Value::String(profile.id.clone()));
    if let Some(days) = days_past_edition(profile, now_ms) {
        let deadline = profile.deadline.clone().unwrap_or_default();
        data.insert("deadline".into(), Value::String(deadline.clone()));
        data.insert("days".into(), Value::from(days));
        return vec![info(
            format!(
                "Profile {} is for an edition whose submission deadline ({deadline}) passed {days} days ago; a later edition may have other rules",
                profile.id
            ),
            format!(
                "For a camera-ready version, follow the venue's final instructions. For a later edition, read its call for papers{sources} and use its profile when there is one"
            ),
            data,
        )];
    }
    let Some(checked) = utc_day(profile.checked_on.as_deref()) else {
        return Vec::new();
    };
    let (y, m0, d) = civil_from_days(checked);
    let limit = days_from_civil(y, m0 + STALE_AFTER_MONTHS, d);
    #[allow(clippy::cast_precision_loss)]
    if now_ms <= limit as f64 * DAY_MS {
        return Vec::new();
    }
    let on = profile.checked_on.clone().unwrap_or_default();
    data.insert("checkedOn".into(), Value::String(on.clone()));
    data.insert("months".into(), Value::from(STALE_AFTER_MONTHS));
    vec![info(
        format!(
            "Profile {} was last checked against the venue's pages on {on}; it may be out of date",
            profile.id
        ),
        format!("Read the venue's current instructions{sources} before you submit"),
        data,
    )]
}

fn info(message: String, fix: String, data: Map<String, Value>) -> Problem {
    Problem {
        rule: "venue-profile-stale".into(),
        check: CheckId::Venue,
        severity: Severity::Info,
        message,
        location: None,
        detail: None,
        fix: Some(fix),
        related: None,
        evidence: None,
        data: Some(data),
    }
}
