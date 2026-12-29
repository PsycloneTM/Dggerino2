// SPDX-License-Identifier: MIT
//! The one date format Kick sends, so the crate needs no date-time dependency.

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

/// Milliseconds since 1970 of `2026-12-29T02:05:38+00:00` or `...38.123456Z`.
pub(crate) fn parse_iso8601_ms(text: &str) -> Option<i64> {
    let number = |from: usize, to: usize| -> Option<i64> {
        let part = text.get(from..to)?;
        part.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let date = days_from_civil(number(0, 4)?, number(5, 7)?, number(8, 10)?);
    let seconds = date * 86_400 + number(11, 13)? * 3600 + number(14, 16)? * 60 + number(17, 19)?;
    let mut rest = text.get(19..)?;
    if let Some(fraction) = rest.strip_prefix('.') {
        rest = fraction.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.as_bytes().first() {
        Some(b'Z') | None => 0,
        Some(sign @ (b'+' | b'-')) => {
            let hours: i64 = rest.get(1..3)?.parse().ok()?;
            let minutes: i64 = rest.get(4..6)?.parse().ok()?;
            let offset = hours * 3600 + minutes * 60;
            if *sign == b'-' { -offset } else { offset }
        }
        Some(_) => return None,
    };
    Some((seconds - offset) * 1000)
}

#[cfg(test)]
mod tests {
    use super::parse_iso8601_ms;

    #[test]
    fn offsets_and_fractions() {
        let utc = Some(1_798_509_938_000);
        assert_eq!(parse_iso8601_ms("2026-12-29T02:05:38+00:00"), utc);
        assert_eq!(parse_iso8601_ms("2026-12-29T02:05:38.125Z"), utc);
        assert_eq!(parse_iso8601_ms("2026-12-28T19:05:38-07:00"), utc);
        assert_eq!(parse_iso8601_ms("yesterday"), None);
    }
}
