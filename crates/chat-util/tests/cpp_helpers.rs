// SPDX-License-Identifier: MIT
//! Ported from `tests/src/Helpers.cpp`.

//! `chronoToQDateTime` converts to a Qt type and has no counterpart here. The C++ cases with
//! unpaired surrogates can't be written as a Rust `str`.

use chat_util::helpers::{
    codepoint_length, codepoint_slice, detail, format_user_mention, k_format_numbers,
    parse_duration_to_seconds, split_list_into_batches, split_once, unescape_zero_width_joiner,
};

#[test]
fn k_format_numbers_cpp() {
    assert_eq!(k_format_numbers(100), "100");
    assert_eq!(k_format_numbers(1000), "1K");
}

#[test]
fn format_user_mention_cpp() {
    for (first, comma, expected) in [
        (true, true, "pajlada,"),
        (false, true, "pajlada"),
        (true, false, "pajlada"),
        (false, false, "pajlada"),
    ] {
        assert_eq!(format_user_mention("pajlada", first, comma), expected);
    }
}

/// `1..=count` in batches of `size`; the C++ default size is 100.
fn check_batches(count: i32, size: usize, lengths: &[usize]) {
    let input: Vec<String> = (1..=count).map(|n| n.to_string()).collect();
    let batches = split_list_into_batches(&input, size);
    assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), lengths);
    assert_eq!(batches.concat(), input);
}

#[test]
fn batch_two_parts() {
    check_batches(150, 100, &[100, 50]);
}

#[test]
fn not_enough_for_more_than_one_batch() {
    check_batches(90, 100, &[90]);
}

#[test]
fn batch_three_parts() {
    check_batches(250, 100, &[100, 100, 50]);
}

#[test]
fn batch_one_part_different_size() {
    check_batches(23, 10, &[10, 10, 3]);
}

#[test]
fn batch_different_input_type() {
    let input: Vec<i32> = (1..=14).collect();
    assert_eq!(
        split_list_into_batches(&input, 6),
        vec![
            vec![1, 2, 3, 4, 5, 6],
            vec![7, 8, 9, 10, 11, 12],
            vec![13, 14]
        ]
    );
}

#[test]
fn skip_space() {
    for (input, start, expected) in [
        ("foo    bar", 3, 6),
        ("foo bar", 3, 3),
        ("foo ", 3, 3),
        ("foo    ", 3, 6),
        ("   ", 0, 2),
        (" ", 0, 0),
    ] {
        let chars: Vec<char> = input.chars().collect();
        assert_eq!(detail::skip_space(&chars, start), expected, "{input:?}");
    }
}

#[test]
fn find_unit_multiplier_to_sec() {
    const SEC: u64 = 1;
    const MIN: u64 = 60;
    const HOUR: u64 = MIN * 60;
    const DAY: u64 = HOUR * 24;
    const WEEK: u64 = DAY * 7;
    const MONTH: u64 = DAY * 30;
    const BAD: u64 = 0;
    // input, start, expected end, expected multiplier
    for (input, start, end, multiplier) in [
        ("s", 0, 0, SEC),
        ("m", 0, 0, MIN),
        ("h", 0, 0, HOUR),
        ("d", 0, 0, DAY),
        ("w", 0, 0, WEEK),
        ("mo", 0, 1, MONTH),
        ("s alienpls", 0, 0, SEC),
        ("m alienpls", 0, 0, MIN),
        ("h alienpls", 0, 0, HOUR),
        ("d alienpls", 0, 0, DAY),
        ("w alienpls", 0, 0, WEEK),
        ("mo alienpls", 0, 1, MONTH),
        ("alienpls s", 9, 9, SEC),
        ("alienpls m", 9, 9, MIN),
        ("alienpls h", 9, 9, HOUR),
        ("alienpls d", 9, 9, DAY),
        ("alienpls w", 9, 9, WEEK),
        ("alienpls mo", 9, 10, MONTH),
        ("alienpls s alienpls", 9, 9, SEC),
        ("alienpls m alienpls", 9, 9, MIN),
        ("alienpls h alienpls", 9, 9, HOUR),
        ("alienpls d alienpls", 9, 9, DAY),
        ("alienpls w alienpls", 9, 9, WEEK),
        ("alienpls mo alienpls", 9, 10, MONTH),
        ("second", 0, 5, SEC),
        ("minute", 0, 5, MIN),
        ("hour", 0, 3, HOUR),
        ("day", 0, 2, DAY),
        ("week", 0, 3, WEEK),
        ("month", 0, 4, MONTH),
        ("alienpls2 second", 10, 15, SEC),
        ("alienpls2 minute", 10, 15, MIN),
        ("alienpls2 hour", 10, 13, HOUR),
        ("alienpls2 day", 10, 12, DAY),
        ("alienpls2 week", 10, 13, WEEK),
        ("alienpls2 month", 10, 14, MONTH),
        ("alienpls2 second alienpls", 10, 15, SEC),
        ("alienpls2 minute alienpls", 10, 15, MIN),
        ("alienpls2 hour alienpls", 10, 13, HOUR),
        ("alienpls2 day alienpls", 10, 12, DAY),
        ("alienpls2 week alienpls", 10, 13, WEEK),
        ("alienpls2 month alienpls", 10, 14, MONTH),
        ("seconds", 0, 6, SEC),
        ("minutes", 0, 6, MIN),
        ("hours", 0, 4, HOUR),
        ("days", 0, 3, DAY),
        ("weeks", 0, 4, WEEK),
        ("months", 0, 5, MONTH),
        ("alienpls2 seconds", 10, 16, SEC),
        ("alienpls2 minutes", 10, 16, MIN),
        ("alienpls2 hours", 10, 14, HOUR),
        ("alienpls2 days", 10, 13, DAY),
        ("alienpls2 weeks", 10, 14, WEEK),
        ("alienpls2 months", 10, 15, MONTH),
        ("alienpls2 seconds alienpls", 10, 16, SEC),
        ("alienpls2 minutes alienpls", 10, 16, MIN),
        ("alienpls2 hours alienpls", 10, 14, HOUR),
        ("alienpls2 days alienpls", 10, 13, DAY),
        ("alienpls2 weeks alienpls", 10, 14, WEEK),
        ("alienpls2 months alienpls", 10, 15, MONTH),
        ("sec", 0, 0, BAD),
        ("min", 0, 0, BAD),
        ("ho", 0, 0, BAD),
        ("da", 0, 0, BAD),
        ("we", 0, 0, BAD),
        ("mon", 0, 0, BAD),
        ("foo", 0, 0, BAD),
        ("S", 0, 0, BAD),
        ("M", 0, 0, BAD),
        ("H", 0, 0, BAD),
        ("D", 0, 0, BAD),
        ("W", 0, 0, BAD),
        ("MO", 0, 1, BAD),
        ("alienpls2 sec", 10, 0, BAD),
        ("alienpls2 min", 10, 0, BAD),
        ("alienpls2 ho", 10, 0, BAD),
        ("alienpls2 da", 10, 0, BAD),
        ("alienpls2 we", 10, 0, BAD),
        ("alienpls2 mon", 10, 0, BAD),
        ("alienpls2 foo", 10, 0, BAD),
        ("alienpls2 S", 10, 0, BAD),
        ("alienpls2 M", 10, 0, BAD),
        ("alienpls2 H", 10, 0, BAD),
        ("alienpls2 D", 10, 0, BAD),
        ("alienpls2 W", 10, 0, BAD),
        ("alienpls2 MO", 10, 0, BAD),
        ("alienpls2 sec alienpls", 10, 0, BAD),
        ("alienpls2 min alienpls", 10, 0, BAD),
        ("alienpls2 ho alienpls", 10, 0, BAD),
        ("alienpls2 da alienpls", 10, 0, BAD),
        ("alienpls2 we alienpls", 10, 0, BAD),
        ("alienpls2 mon alienpls", 10, 0, BAD),
        ("alienpls2 foo alienpls", 10, 0, BAD),
        ("alienpls2 S alienpls", 10, 0, BAD),
        ("alienpls2 M alienpls", 10, 0, BAD),
        ("alienpls2 H alienpls", 10, 0, BAD),
        ("alienpls2 D alienpls", 10, 0, BAD),
        ("alienpls2 W alienpls", 10, 0, BAD),
        ("alienpls2 MO alienpls", 10, 0, BAD),
    ] {
        let chars: Vec<char> = input.chars().collect();
        let mut pos = start;
        let (actual, ok) = detail::find_unit_multiplier_to_sec(&chars, &mut pos);
        if multiplier == BAD {
            assert!(!ok, "{input:?}");
        } else {
            assert_eq!((pos, actual, ok), (end, multiplier, true), "{input:?}");
        }
    }
}

#[test]
fn parse_duration_to_seconds_cpp() {
    // input, output, multiplier of a number with no unit
    for (input, expected, no_unit) in [
        ("1 minutes 9s", 69, 1),
        ("22 m  17 s", 1337, 1),
        ("7d 5h 10m 52s", 623452, 1),
        ("2h 19m 5s  ", 8345, 1),
        ("3d 15 h 13m 54s", 314034, 1),
        ("27s", 27, 1),
        ("9h 36 m 29s", 34589, 7),
        ("1h 59s", 3659, 1),
        ("12d2h22m25s", 1045345, 1),
        ("2h22m25s12d", 1045345, 1),
        ("1d32s", 86432, 1),
        ("0", 0, 1),
        ("0 s", 0, 1),
        ("1weeks", 604800, 1),
        ("2 day5days", 604800, 1),
        ("1 day", 86400, 1),
        ("4 hours 30m 19h 30 minute", 86400, 1),
        ("3 months", 7776000, 1),
        ("1 mo 2month", 7776000, 1),
        ("1w 2h", 612000, 1),
        ("1w 1w 0s 4d", 1555200, 1),
        ("5s3h4w", 2430005, 1),
        ("30m", 1800, 1),
        ("1 week", 604800, 1),
        ("5 days 12 hours", 475200, 1),
        ("0", 0, 60),
        ("60", 3600, 60),
        ("1", 86400, 86400),
        ("1min", -1, 1),
        ("", -1, 1),
        ("1m5w+5", -1, 1),
        ("1h30", -1, 1),
        ("12 34w", -1, 1),
        ("4W", -1, 1),
        ("1min", -1, 1),
        ("4Min", -1, 1),
        ("4sec", -1, 1),
    ] {
        assert_eq!(
            parse_duration_to_seconds(input, no_unit),
            expected,
            "{input:?}"
        );
    }
}

#[test]
fn unescape_zero_width_joiner_cpp() {
    for (input, expected) in [
        ("foo bar", "foo bar"),
        ("", ""),
        ("a", "a"),
        ("\u{E0002}", "\u{200D}"),
        ("foo\u{E0002}bar", "foo\u{200D}bar"),
        ("foo \u{E0002} bar", "foo \u{200D} bar"),
        ("\u{1F468}\u{E0002}\u{1F33E}", "\u{1F468}\u{200D}\u{1F33E}"),
        ("\u{1F468}\u{200D}\u{1F33E}", "\u{1F468}\u{200D}\u{1F33E}"),
        (
            "\u{1F468}\u{E0002}\u{E0002}\u{1F33E}",
            "\u{1F468}\u{200D}\u{E0002}\u{1F33E}",
        ),
        (
            "\u{1F468}\u{E0002}\u{E0002}\u{E0002}\u{1F33E}",
            "\u{1F468}\u{200D}\u{E0002}\u{E0002}\u{1F33E}",
        ),
    ] {
        assert_eq!(unescape_zero_width_joiner(input), expected, "{input:?}");
    }
}

#[test]
fn codepoint_length_cpp() {
    for (input, expected) in [("", 0), ("abcd", 4), ("🦁", 1), ("a🍕b", 3), ("👁🦁🍕🐔", 4)]
    {
        assert_eq!(codepoint_length(input), expected, "{input:?}");
    }
}

#[test]
fn codepoint_slice_cpp() {
    const FOOD: &str = "🍩🍟🥚🍳🌮🍞🌭🥞🍳";
    for (input, begin, end, expected) in [
        ("", 0, 0, ""),
        ("", 0, 1, ""),
        ("", 1, 1, ""),
        ("", -1, 1, ""),
        ("a", 0, 0, ""),
        ("a", 0, 1, "a"),
        ("a", 0, 2, ""),
        ("a", -1, 1, ""),
        ("abcd", 1, 3, "bc"),
        ("abcd", 0, 3, "abc"),
        ("abcd", 1, 4, "bcd"),
        ("abcd", 0, 4, "abcd"),
        ("abcd", 0, 5, ""),
        ("abcd", 5, 0, ""),
        (FOOD, 1, 3, "🍟🥚"),
        (FOOD, 0, 3, "🍩🍟🥚"),
        (FOOD, 0, 9, FOOD),
        (FOOD, 3, 9, "🍳🌮🍞🌭🥞🍳"),
        (FOOD, 3, 10, ""),
        (FOOD, 3, 8, "🍳🌮🍞🌭🥞"),
        (FOOD, 3, 7, "🍳🌮🍞🌭"),
        (FOOD, 3, 4, "🍳"),
    ] {
        assert_eq!(
            codepoint_slice(input, begin, end),
            expected,
            "{input:?} {begin}..{end}"
        );
    }
}

#[test]
fn split_once_cpp() {
    for (haystack, needle, first, second) in [
        ("foo bar", " ", "foo", "bar"),
        ("foo bar", "oo", "f", " bar"),
        ("foo bar", "foo", "", " bar"),
        ("foo bar", "bar", "foo ", ""),
        ("foo bar", "baz", "foo bar", ""),
        ("foo bar", "bars", "foo bar", ""),
        ("foo bar", "", "", "foo bar"),
        ("", "foo", "", ""),
        ("", "", "", ""),
        ("foo bar", "f", "", "oo bar"),
        ("foo bar", "r", "foo ba", ""),
        ("foo bar", "z", "foo bar", ""),
        ("", "z", "", ""),
    ] {
        assert_eq!(
            split_once(haystack, needle),
            (first, second),
            "{haystack:?} {needle:?}"
        );
    }
}
