// SPDX-License-Identifier: MIT
//! Ported from `tests/src/NetworkCommon.cpp`.

use chat_net::parse_header_list;

#[track_caller]
fn parses(input: &str, expected: &[(&str, &str)]) {
    let actual = parse_header_list(input);
    let actual: Vec<(&str, &str)> = actual
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(actual, expected, "{input:?}");
}

#[test]
fn parse_header_list1() {
    parses(
        "Authorization:secretKey;NextHeader:boo",
        &[("Authorization", "secretKey"), ("NextHeader", "boo")],
    );
}

#[test]
fn parse_header_list_trimmed() {
    parses(
        "Authorization:  secretKey; NextHeader   :boo",
        &[("Authorization", "secretKey"), ("NextHeader", "boo")],
    );
}

#[test]
fn parse_header_list_colon_in_value() {
    parses(
        "Authorization:  secretKey:hehe; NextHeader   :boo",
        &[("Authorization", "secretKey:hehe"), ("NextHeader", "boo")],
    );
}

#[test]
fn parse_header_list_bad_pair() {
    parses(
        "Authorization  secretKeybad; NextHeader   :boo",
        &[("NextHeader", "boo")],
    );
}
