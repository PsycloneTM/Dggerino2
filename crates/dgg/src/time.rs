// SPDX-License-Identifier: MIT
//! Small calendar helpers, so the crate needs no date-time dependency.

use std::time::{SystemTime, UNIX_EPOCH};

/// Days since 1970-01-01 of a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date of a day count since 1970-01-01, as `(year, month 1-12, day 1-31)`.
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn digits(s: &[u8], from: usize, len: usize) -> Option<i64> {
    let part = s.get(from..from + len)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    part.iter()
        .try_fold(0i64, |acc, b| Some(acc * 10 + i64::from(b - b'0')))
}

/// Whether `year` is a leap year in the proleptic Gregorian calendar.
fn is_leap_year(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: i64) -> Option<i64> {
    Some(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => return None,
    })
}

/// Parses an ISO 8601 date-time as the site sends it (`2026-11-22T18:15:56+0000`,
/// `...+00:00`, `...Z`, optional fraction) to Unix seconds. A missing offset means UTC. `None` if
/// the text isn't a complete, valid date-time.
#[must_use]
pub fn parse_iso_seconds(text: &str) -> Option<i64> {
    let s = text.as_bytes();
    if s.len() < 19
        || s[4] != b'-'
        || s[7] != b'-'
        || !(s[10] == b'T' || s[10] == b' ')
        || s[13] != b':'
        || s[16] != b':'
    {
        return None;
    }

    let (year, month, day) = (digits(s, 0, 4)?, digits(s, 5, 2)?, digits(s, 8, 2)?);
    let (hour, minute, second) = (digits(s, 11, 2)?, digits(s, 14, 2)?, digits(s, 17, 2)?);
    if day == 0 || day > days_in_month(year, month)? || hour > 23 || minute > 59 || second > 60 {
        return None;
    }

    let mut index = 19;
    if s.get(index) == Some(&b'.') {
        index += 1;
        let fraction_start = index;
        while s.get(index).is_some_and(u8::is_ascii_digit) {
            index += 1;
        }
        // A decimal point must introduce at least one fractional digit.
        if index == fraction_start {
            return None;
        }
    }

    let offset_seconds = match s.get(index).copied() {
        None => 0,
        Some(b'Z' | b'z') if index + 1 == s.len() => 0,
        Some(sign @ (b'+' | b'-')) => {
            let offset_hour = digits(s, index + 1, 2)?;
            let offset_minute = if s.get(index + 3) == Some(&b':') {
                index += 6;
                digits(s, index - 2, 2)?
            } else {
                index += 5;
                digits(s, index - 2, 2)?
            };
            if offset_hour > 23 || offset_minute > 59 || index != s.len() {
                return None;
            }
            let total = offset_hour * 3600 + offset_minute * 60;
            if sign == b'-' { -total } else { total }
        }
        _ => return None,
    };

    Some(
        days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second
            - offset_seconds,
    )
}

/// The current time as Unix seconds.
#[must_use]
pub fn now_seconds() -> i64 {
    now_millis() / 1000
}

/// The current time as Unix milliseconds.
#[must_use]
pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `1st`, `2nd`, `3rd`, `4th`, `11th`, `22nd`, ...
#[must_use]
pub fn ordinal(number: i64) -> String {
    let last_two = number % 100;
    let suffix = if (11..=13).contains(&last_two) {
        "th"
    } else {
        match number % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{number}{suffix}")
}

/// chat-gui's `MMMM Do YYYY, h:mm:ss a` (`November 20th 2026, 9:14:28 am`), always in English, for
/// a time in UTC. Callers wanting local time shift `unix_seconds` by the offset first.
#[must_use]
pub fn mentions_date_text(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let (hour, minute, second) = (secs / 3600, secs % 3600 / 60, secs % 60);
    let meridiem = if hour < 12 { "am" } else { "pm" };
    let hour12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    let month_name = usize::try_from(month - 1)
        .ok()
        .and_then(|i| MONTHS.get(i))
        .copied()
        .unwrap_or("");
    format!(
        "{month_name} {} {year}, {hour12}:{minute:02}:{second:02} {meridiem}",
        ordinal(day)
    )
}

#[cfg(test)]
mod tests {
    use super::{ordinal, parse_iso_seconds};

    #[test]
    fn parses_supported_site_timestamp_forms() {
        let utc = parse_iso_seconds("2026-11-22T18:15:56Z").unwrap();
        assert_eq!(parse_iso_seconds("2026-11-22T18:15:56+0000"), Some(utc));
        assert_eq!(parse_iso_seconds("2026-11-22T18:15:56+00:00"), Some(utc));
        assert_eq!(parse_iso_seconds("2026-11-22 18:15:56"), Some(utc));
        assert_eq!(parse_iso_seconds("2026-11-22T19:15:56+01:00"), Some(utc));
        assert_eq!(parse_iso_seconds("2026-11-22T13:15:56-05:00"), Some(utc));
        assert_eq!(parse_iso_seconds("2026-11-22T18:15:56.123Z"), Some(utc));
    }

    #[test]
    fn rejects_invalid_calendar_dates_and_clock_values() {
        for invalid in [
            "2026-02-29T00:00:00Z",
            "2024-02-30T00:00:00Z",
            "2026-04-31T00:00:00Z",
            "2026-13-01T00:00:00Z",
            "2026-00-01T00:00:00Z",
            "2026-01-00T00:00:00Z",
            "2026-01-01T24:00:00Z",
            "2026-01-01T00:60:00Z",
            "2026-01-01T00:00:61Z",
        ] {
            assert_eq!(parse_iso_seconds(invalid), None, "{invalid}");
        }
        assert!(parse_iso_seconds("2024-02-29T00:00:00Z").is_some());
    }

    #[test]
    fn rejects_malformed_offsets_and_trailing_garbage() {
        for invalid in [
            "2026-01-01T00:00:00+",
            "2026-01-01T00:00:00+000",
            "2026-01-01T00:00:00+00000",
            "2026-01-01T00:00:00+00:0",
            "2026-01-01T00:00:00+24:00",
            "2026-01-01T00:00:00+00:60",
            "2026-01-01T00:00:00+0000junk",
            "2026-01-01T00:00:00.Z",
            "2026-01-01T00:00:00Zjunk",
            "2026-01-01T00:00:00junk",
            " 2026-01-01T00:00:00Z",
            "2026-01-01T00:00:00Z ",
        ] {
            assert_eq!(parse_iso_seconds(invalid), None, "{invalid}");
        }
    }

    #[test]
    fn ordinals_handle_teens_and_negative_values() {
        assert_eq!(ordinal(1), "1st");
        assert_eq!(ordinal(2), "2nd");
        assert_eq!(ordinal(3), "3rd");
        assert_eq!(ordinal(11), "11th");
        assert_eq!(ordinal(12), "12th");
        assert_eq!(ordinal(13), "13th");
        assert_eq!(ordinal(21), "21st");
        assert_eq!(ordinal(-1), "-1th");
    }
}
