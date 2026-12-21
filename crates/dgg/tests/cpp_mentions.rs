// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggMentions.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::mentions::{MENTIONS_MAX_LIMIT, mentions_url, parse_mentions, parse_mentions_args};
use dgg::time::{mentions_date_text, ordinal, parse_iso_seconds};
use serde_json::json;

#[test]
fn args_default_to_own_nick_and_limit3() {
    let args = parse_mentions_args("", "cyclone");
    assert!(args.error.is_empty());
    assert_eq!((args.nick.as_str(), args.limit), ("cyclone", 3));
}

#[test]
fn args_lone_number_is_the_limit() {
    let args = parse_mentions_args("  7 ", "cyclone");
    assert!(args.error.is_empty());
    assert_eq!((args.nick.as_str(), args.limit), ("cyclone", 7));
}

#[test]
fn args_nick_and_limit() {
    let args = parse_mentions_args("Destiny 10", "cyclone");
    assert!(args.error.is_empty());
    assert_eq!((args.nick.as_str(), args.limit), ("Destiny", 10));
}

#[test]
fn args_limit_is_clamped() {
    let limit = |text| parse_mentions_args(text, "cyclone").limit;
    assert_eq!(limit("0"), 1);
    assert_eq!(limit("5000"), MENTIONS_MAX_LIMIT);
    assert_eq!(limit("99999999999999999999999"), MENTIONS_MAX_LIMIT);
}

#[test]
fn args_reject_bad_nick_and_limit() {
    assert!(!parse_mentions_args("", "").error.is_empty());
    for text in ["ab", "abcdefghijklmnopqrstu", "no-way", "Destiny many"] {
        assert!(
            !parse_mentions_args(text, "cyclone").error.is_empty(),
            "{text}"
        );
    }
}

#[test]
fn url_has_nick_and_limit() {
    let url = mentions_url("cyclone", 3);
    assert_eq!(url.path(), "/api/chat/mentions");
    assert_eq!(url.query(), Some("username=cyclone&limit=3"));
}

#[test]
fn parses_the_sites_answer() {
    let mentions = parse_mentions(
        &serde_json::from_str(
            r##"{
        "success": true,
        "message": null,
        "data": [
            {"date": 1795187569, "nick": "RiN_LuX", "text": "Cyclone it works"},
            {"date": 1795189700, "nick": "BarnDogg", "text": "Cyclone GotSnipes SALUTE"},
            {"date": 1795190000, "nick": "", "text": "no nick"}
        ],
        "error": null
    }"##,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(mentions.len(), 2);
    assert_eq!(mentions[0].nick, "RiN_LuX");
    assert_eq!(mentions[0].text, "Cyclone it works");
    assert_eq!(mentions[0].timestamp_ms, 1_795_187_569_000);
    assert_eq!(mentions[1].nick, "BarnDogg");
}

#[test]
fn no_data_and_empty_data_mean_none() {
    for root in [
        json!({"success": true, "data": null}),
        json!({"success": true, "data": []}),
    ] {
        assert!(parse_mentions(&root).unwrap().is_empty());
    }
}

#[test]
fn failure_is_nullopt() {
    for root in [
        json!({"success": false, "message": "x"}),
        json!({"data": []}),
        json!({"success": true, "data": 5}),
        json!({}),
    ] {
        assert!(parse_mentions(&root).is_none(), "{root}");
    }
}

#[test]
fn ordinals() {
    for (number, text) in [
        (1, "1st"),
        (2, "2nd"),
        (3, "3rd"),
        (4, "4th"),
        (11, "11th"),
        (12, "12th"),
        (13, "13th"),
        (21, "21st"),
        (22, "22nd"),
        (23, "23rd"),
        (30, "30th"),
    ] {
        assert_eq!(ordinal(number), text);
    }
}

#[test]
fn date_text_like_chat_gui() {
    // the Rust function formats in UTC; the caller applies the local offset
    let text = |iso| mentions_date_text(parse_iso_seconds(iso).unwrap());
    assert_eq!(
        text("2026-11-20T09:14:28Z"),
        "November 20th 2026, 9:14:28 am"
    );
    assert_eq!(text("2026-03-01T21:05:09Z"), "March 1st 2026, 9:05:09 pm");
}
