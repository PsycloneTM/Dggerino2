// SPDX-License-Identifier: MIT
//! Duration formatting. Ported from `src/util/FormatTime.*`.

use jiff::{Timestamp, civil::Date, tz::Offset};

/// `1d 2h 3m 4s`, keeping at most `components` most significant components.
pub fn format_time(total_seconds: i32, components: i32) -> String {
    let mut components = components;
    let mut out = String::new();
    let seconds = total_seconds % 60;
    let total_minutes = total_seconds / 60;
    let minutes = total_minutes % 60;
    let total_hours = total_minutes / 60;
    let hours = total_hours % 24;
    let days = total_hours / 24;
    for (value, suffix) in [(days, 'd'), (hours, 'h'), (minutes, 'm'), (seconds, 's')] {
        if value > 0 && components > 0 {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&value.to_string());
            out.push(suffix);
            components -= 1;
        }
    }
    out
}

/// Like [`format_time`] but takes a decimal string; `"n/a"` if it isn't an integer.
pub fn format_time_str(total_seconds: &str, components: i32) -> String {
    match total_seconds.trim().parse::<i32>() {
        Ok(secs) => format_time(secs, components),
        Err(_) => "n/a".to_owned(),
    }
}

/// Like [`format_time`] for a 64-bit second count, clamped to the `i32` range as in C++.
pub fn format_time_secs(total_seconds: i64, components: i32) -> String {
    let clamped = total_seconds.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    format_time(i32::try_from(clamped).unwrap_or(0), components)
}

/// One component, exact: `2` → `2s`, `120` → `2m`, `121` → `121s`. Supports s/m/h/d.
///
/// C++ formats the number with the system locale (`localizeNumbers`); this uses plain decimal
/// digits. Use [`format_duration_exact_with`] to inject a localiser.
pub fn format_duration_exact(seconds: i64) -> String {
    format_duration_exact_with(seconds, |n| n.to_string())
}

/// [`format_duration_exact`] with a caller-supplied number formatter.
pub fn format_duration_exact_with(seconds: i64, localize: impl Fn(i64) -> String) -> String {
    if seconds == 0 {
        return "0s".to_owned();
    }
    let (value, unit) = {
        let mut value = seconds;
        if value % 60 != 0 {
            (value, 's')
        } else {
            value /= 60;
            if value % 60 != 0 {
                (value, 'm')
            } else {
                value /= 60;
                if value % 24 != 0 {
                    (value, 'h')
                } else {
                    (value / 24, 'd')
                }
            }
        }
    };
    let mut out = localize(value);
    out.push(unit);
    out
}

/// Countdown rounded up to the next second: `00:05`, `10:03`, `1:02:03` (hours only if ≥ 1h).
pub fn format_countdown(remaining_ms: i64) -> String {
    // Match the C++ rounding formula while keeping `remaining_ms + 999` in range.
    let total_secs = (i128::from(remaining_ms) + 999) / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}

// ---- long friendly duration -------------------------------------------------------------

#[derive(Default)]
struct BalancedDuration {
    years: u16,
    months: u16,
    days: u16,
    hours: u16,
    minutes: u16,
    seconds: u16,
}

impl BalancedDuration {
    fn components(&self) -> [(u16, &'static str); 6] {
        [
            (self.years, "year"),
            (self.months, "month"),
            (self.days, "day"),
            (self.hours, "hour"),
            (self.minutes, "minute"),
            (self.seconds, "second"),
        ]
    }

    fn count(&self) -> usize {
        self.components().iter().filter(|(n, _)| *n != 0).count()
    }
}

/// A date, or `None` outside the calendar (bad day or year out of range).
fn ymd(year: i32, month: i32, day: i32) -> Option<Date> {
    Date::new(
        i16::try_from(year).ok()?,
        i8::try_from(month).ok()?,
        i8::try_from(day).ok()?,
    )
    .ok()
}

fn days_in_month(year: i32, month: i32) -> i32 {
    ymd(year, month, 1).map_or(28, |d| i32::from(d.days_in_month()))
}

/// Boost `year_iterator` step: +1 year from the *current* date, Feb 29 → Feb 28 off leap years.
fn next_year(d: Date) -> Option<Date> {
    let y = i32::from(d.year()) + 1;
    let m = i32::from(d.month());
    ymd(y, m, i32::from(d.day()).min(days_in_month(y, m)))
}

/// Whole years between `first` and `second` and the last date reached.
fn years_between(first: Date, second: Date) -> (u16, Date) {
    let (mut years, mut last_ok) = (0u16, first);
    let mut cur = next_year(first);
    while let Some(d) = cur.filter(|d| *d <= second) {
        years = years.saturating_add(1);
        last_ok = d;
        cur = next_year(d);
    }
    (years, last_ok)
}

/// Whole months between `first` and `second`, mimicking Boost's `month_iterator`: it remembers
/// the original day of month and clamps it; a date on the last day of its month stays there.
fn months_between(first: Date, second: Date) -> (u16, Date) {
    let (first_year, first_month) = (i32::from(first.year()), i32::from(first.month()));
    let orig_day = i32::from(first.day());
    let orig_is_eom = orig_day == days_in_month(first_year, first_month);
    let (mut months, mut last_ok) = (0u16, first);
    let mut n = 1i32;
    loop {
        let total = first_year * 12 + (first_month - 1) + n;
        let (y, m) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        let dim = days_in_month(y, m);
        let day = if orig_is_eom { dim } else { orig_day.min(dim) };
        let Some(d) = ymd(y, m, day).filter(|d| *d <= second) else {
            break;
        };
        months = months.saturating_add(1);
        last_ok = d;
        n += 1;
    }
    (months, last_ok)
}

/// Whole epoch seconds, rounding towards negative infinity (C++ goes through epoch seconds).
fn epoch_seconds(t: Timestamp) -> i64 {
    t.as_second() - i64::from(t.subsec_nanosecond() < 0)
}

fn duration_between(a: Timestamp, b: Timestamp) -> BalancedDuration {
    let (mut from, mut to) = (epoch_seconds(a), epoch_seconds(b));
    if from > to {
        std::mem::swap(&mut from, &mut to);
    }
    let civil = |secs| Timestamp::from_second(secs).map(|t| Offset::UTC.to_datetime(t));
    let (Ok(from_dt), Ok(to_dt)) = (civil(from), civil(to)) else {
        return BalancedDuration::default();
    };
    let from_d = from_dt.date();
    let mut to_d = to_dt.date();
    let from_t = from_dt.time();
    if to_dt.time() < from_t {
        to_d = to_d.yesterday().unwrap_or(to_d);
    }
    let (years, yd) = years_between(from_d, to_d);
    let (months, md) = months_between(yd, to_d);
    let Ok(anchor) = Offset::UTC.to_timestamp(md.to_datetime(from_t)) else {
        return BalancedDuration::default();
    };
    let rem = to - anchor.as_second();
    let part = |value: i64| u16::try_from(value).unwrap_or(0);
    BalancedDuration {
        years,
        months,
        days: u16::try_from(rem / 86_400).unwrap_or(u16::MAX),
        hours: part(rem / 3600 % 24),
        minutes: part(rem / 60 % 60),
        seconds: part(rem % 60),
    }
}

/// "4 years, 5 days, and 8 hours" (Oxford comma when 3+ components, as the C++ code does) — up to four non-zero components out of
/// year/month/day/hour/minute/second; `"0 seconds"` if equal.
pub fn format_long_friendly_duration(from: Timestamp, to: Timestamp) -> String {
    let bd = duration_between(from, to);
    let total = bd.count().min(4);
    let mut remaining = total;
    if remaining == 0 {
        return "0 seconds".to_owned();
    }
    let mut out = String::new();
    for (n, name) in bd.components() {
        if n == 0 {
            continue;
        }
        if !out.is_empty() {
            if remaining == 1 {
                if total > 2 {
                    out.push(',');
                }
                out.push_str(" and ");
            } else {
                out.push_str(", ");
            }
        }
        out.push_str(&format!("{n} {name}"));
        if n != 1 {
            out.push('s');
        }
        remaining -= 1;
        if remaining == 0 {
            break;
        }
    }
    out
}
