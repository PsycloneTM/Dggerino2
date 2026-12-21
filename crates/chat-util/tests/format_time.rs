// SPDX-License-Identifier: MIT
//! Regression tests for duration formatting. Countdown examples are from
//! `tests/src/FormatTime.cpp` (TEST(FormatTime, formatCountdown)).

use chat_util::format_time::{
    format_countdown, format_long_friendly_duration, format_time, format_time_secs, format_time_str,
};

#[test]
fn format_time_keeps_the_requested_most_significant_components() {
    assert_eq!(format_time(90_061, 4), "1d 1h 1m 1s");
    assert_eq!(format_time(90_061, 2), "1d 1h");
    assert_eq!(format_time(0, 4), "");
    assert_eq!(format_time(59, 1), "59s");
}

#[test]
fn format_time_string_and_wide_seconds_handle_inputs() {
    assert_eq!(format_time_str(" 120 ", 2), "2m");
    assert_eq!(format_time_str("not-a-number", 2), "n/a");
    assert_eq!(format_time_secs(i64::MAX, 1), "24855d");
    assert_eq!(format_time_secs(i64::MIN, 1), "");
}

#[test]
fn format_countdown_matches_cpp_examples() {
    let cases = [
        (0, "00:00"),
        (1, "00:01"),
        (999, "00:01"),
        (1_000, "00:01"),
        (1_001, "00:02"),
        (4_200, "00:05"),
        (59_000, "00:59"),
        (60_000, "01:00"),
        (603_000, "10:03"),
        (3_599_000, "59:59"),
        (3_599_001, "1:00:00"),
        (3_600_000, "1:00:00"),
        (3_723_000, "1:02:03"),
        (90_000_000, "25:00:00"),
    ];

    for (input, expected) in cases {
        assert_eq!(format_countdown(input), expected, "input: {input}ms");
    }
}

#[test]
fn format_countdown_does_not_overflow_at_i64_boundaries() {
    assert_eq!(format_countdown(i64::MAX), "2562047788015:12:56");
    // Preserve the C++ expression's truncation behavior for negative values too.
    assert_eq!(format_countdown(i64::MIN), "-12:-54");
}

/// The full `TEST(FormatTime, formatLongFriendlyDuration)` table.
#[test]
fn long_friendly_duration_matches_the_cpp_table() {
    let at = |s: &str| s.parse::<jiff::Timestamp>().unwrap();
    for (from, to, expected) in [
        (
            "2018-07-04T06:34:24Z",
            "2025-08-10T13:03:50Z",
            "7 years, 1 month, 6 days, and 6 hours",
        ),
        ("2018-07-04T06:34:24Z", "2018-07-04T06:34:24Z", "0 seconds"),
        ("2018-07-04T06:34:24Z", "2018-07-04T06:34:25Z", "1 second"),
        ("2018-07-04T06:34:24Z", "2018-07-04T06:35:24Z", "1 minute"),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-04T06:35:25Z",
            "1 minute and 1 second",
        ),
        ("2018-07-04T06:34:24Z", "2018-07-04T07:34:24Z", "1 hour"),
        ("2018-07-04T06:34:24Z", "2018-07-05T06:34:24Z", "1 day"),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-05T07:34:24Z",
            "1 day and 1 hour",
        ),
        ("2018-07-04T06:34:24Z", "2018-08-04T06:34:24Z", "1 month"),
        (
            "2018-07-04T06:34:24Z",
            "2018-08-05T06:34:24Z",
            "1 month and 1 day",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2018-08-05T07:34:24Z",
            "1 month, 1 day, and 1 hour",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2018-08-04T07:34:24Z",
            "1 month and 1 hour",
        ),
        ("2018-07-04T06:34:24Z", "2019-07-04T06:34:24Z", "1 year"),
        (
            "2018-07-04T06:34:24Z",
            "2019-07-04T07:34:24Z",
            "1 year and 1 hour",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-07-05T06:34:24Z",
            "1 year and 1 day",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-08-04T06:34:24Z",
            "1 year and 1 month",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-07-05T07:34:24Z",
            "1 year, 1 day, and 1 hour",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-08-05T06:34:24Z",
            "1 year, 1 month, and 1 day",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-08-04T07:34:24Z",
            "1 year, 1 month, and 1 hour",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-08-05T07:34:24Z",
            "1 year, 1 month, 1 day, and 1 hour",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-07-05T07:35:24Z",
            "1 year, 1 day, 1 hour, and 1 minute",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2019-07-04T07:35:25Z",
            "1 year, 1 hour, 1 minute, and 1 second",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-04T07:35:25Z",
            "1 hour, 1 minute, and 1 second",
        ),
        ("2018-07-04T06:34:24Z", "2018-07-04T06:34:26Z", "2 seconds"),
        ("2018-07-04T06:34:24Z", "2018-07-04T06:36:24Z", "2 minutes"),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-04T06:36:26Z",
            "2 minutes and 2 seconds",
        ),
        ("2018-07-04T06:34:24Z", "2018-07-04T08:34:24Z", "2 hours"),
        ("2018-07-04T06:34:24Z", "2018-07-06T06:34:24Z", "2 days"),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-06T08:34:24Z",
            "2 days and 2 hours",
        ),
        ("2018-07-04T06:34:24Z", "2018-09-04T06:34:24Z", "2 months"),
        (
            "2018-07-04T06:34:24Z",
            "2018-09-06T06:34:24Z",
            "2 months and 2 days",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2018-09-06T08:34:24Z",
            "2 months, 2 days, and 2 hours",
        ),
        ("2018-07-04T06:34:24Z", "2020-07-04T06:34:24Z", "2 years"),
        (
            "2018-07-04T06:34:24Z",
            "2020-09-04T06:34:24Z",
            "2 years and 2 months",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-09-06T06:34:24Z",
            "2 years, 2 months, and 2 days",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-09-06T08:34:24Z",
            "2 years, 2 months, 2 days, and 2 hours",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-07-06T08:36:24Z",
            "2 years, 2 days, 2 hours, and 2 minutes",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-07-04T08:36:26Z",
            "2 years, 2 hours, 2 minutes, and 2 seconds",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2018-07-04T08:36:26Z",
            "2 hours, 2 minutes, and 2 seconds",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-09-06T08:36:26Z",
            "2 years, 2 months, 2 days, and 2 hours",
        ),
        (
            "2018-07-04T06:34:24Z",
            "2020-07-06T08:36:26Z",
            "2 years, 2 days, 2 hours, and 2 minutes",
        ),
        (
            "2020-09-06T08:34:24Z",
            "2018-07-04T06:34:24Z",
            "2 years, 2 months, 2 days, and 2 hours",
        ),
        (
            "2018-07-04T13:34:24Z",
            "2025-08-04T10:03:50Z",
            "7 years, 30 days, 20 hours, and 29 minutes",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-07-05T00:03:00Z",
            "12 minutes and 10 seconds",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-07-05T00:00:00Z",
            "9 minutes and 10 seconds",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-07-06T00:03:00Z",
            "1 day, 12 minutes, and 10 seconds",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-07-07T00:03:00Z",
            "2 days, 12 minutes, and 10 seconds",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-08-04T00:03:00Z",
            "30 days, 12 minutes, and 10 seconds",
        ),
        (
            "2018-07-04T23:50:50Z",
            "2018-09-04T00:03:00Z",
            "1 month, 30 days, 12 minutes, and 10 seconds",
        ),
    ] {
        assert_eq!(
            format_long_friendly_duration(at(from), at(to)),
            expected,
            "from={from} to={to}"
        );
    }
}
