// SPDX-License-Identifier: MIT
//! Ported from `tests/src/FormatTime.cpp`.

//! `formatLongFriendlyDuration` and `formatCountdown` are in `format_time.rs`. The C++ defaults
//! to 4 components.

use chat_util::format_time::{
    format_countdown, format_duration_exact_with, format_time, format_time_secs, format_time_str,
};

const CASES: &[(i32, &str)] = &[
    (0, ""),
    (1337, "22m 17s"),
    (623452, "7d 5h 10m 52s"),
    (8345, "2h 19m 5s"),
    (314034, "3d 15h 13m 54s"),
    (27, "27s"),
    (34589, "9h 36m 29s"),
    (3659, "1h 59s"),
    (1045345, "12d 2h 22m 25s"),
    (86432, "1d 32s"),
];

#[test]
fn int() {
    for &(input, expected) in CASES {
        assert_eq!(format_time(input, 4), expected, "{input}");
    }
}

#[test]
fn qstring() {
    for &(input, expected) in CASES {
        assert_eq!(format_time_str(&input.to_string(), 4), expected, "{input}");
    }
    assert_eq!(format_time_str("", 4), "n/a");
    assert_eq!(format_time_str("asd", 4), "n/a");
}

#[test]
fn chrono() {
    for &(input, expected) in CASES {
        assert_eq!(format_time_secs(i64::from(input), 4), expected, "{input}");
    }
}

/// The C++ writes the number in the system locale; this groups thousands as `en_US` does.
fn grouped(value: i64) -> String {
    if value < 1000 {
        value.to_string()
    } else {
        format!("{},{:03}", value / 1000, value % 1000)
    }
}

#[test]
fn format_duration_exact() {
    for (input, expected) in [
        (0, "0s"),
        (1, "1s"),
        (10, "10s"),
        (59, "59s"),
        (60, "1m"),
        (61, "61s"),
        (64, "64s"),
        (120, "2m"),
        (600, "10m"),
        (602, "602s"),
        (3540, "59m"),
        (3600, "1h"),
        (3660, "61m"),
        (3661, "3,661s"),
        (36000, "10h"),
        (36002, "36,002s"),
        (82800, "23h"),
        (86400, "1d"),
        (90000, "25h"),
        (432000, "5d"),
        (604800, "7d"),
        (1209600, "14d"),
        (2419200, "28d"),
        (2592000, "30d"),
        (2678400, "31d"),
    ] {
        assert_eq!(
            format_duration_exact_with(input, grouped),
            expected,
            "{input}s"
        );
    }
}

/// The one case of `formatCountdown` that `format_time.rs` lacks.
#[test]
fn format_countdown_past_a_day() {
    assert_eq!(format_countdown(90_002_000), "25:00:02");
}
