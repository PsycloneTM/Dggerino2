// SPDX-License-Identifier: MIT
//! Ported from `tests/src/{Aliases,AsciiArt,ExponentialBackoff,IrcHelpers,RatelimitBucket}.cpp`.
//!
//! There are no alias view types here: a `&str` looks an alias up, where the C++ needs the view
//! type. `ExponentialBackoff.BadMaxSteps` checks that a bad step count doesn't compile.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use chat_util::aliases::{EmoteId, EmoteName, Tooltip, UserId, UserName};
use chat_util::ascii_art::is_ascii_art;
use chat_util::backoff::ExponentialBackoff;
use chat_util::irc_helpers::parse_tag_string;
use chat_util::ratelimit::RatelimitBucket;

#[test]
fn spaceship() {
    let (user, same, x) = (
        UserName::from("user"),
        UserName::from("user"),
        UserName::from("x"),
    );
    assert!(user == same && user <= same && user >= same);
    assert!(x != user && x > user && user < x);
}

#[test]
fn container_map() {
    let mut map = BTreeMap::new();
    map.insert(EmoteId::from("foo"), EmoteName::from("bar"));
    map.insert(EmoteId::from("baz"), EmoteName::from("qox"));
    assert!(map.contains_key("baz"));
    assert!(map.contains_key(&EmoteId::from("foo")));
    assert!(!map.contains_key("no in here"));
}

#[test]
fn container_unordered_map() {
    let mut map = HashMap::new();
    map.insert(EmoteId::from("foo"), EmoteName::from("bar"));
    map.insert(EmoteId::from("baz"), EmoteName::from("qox"));
    assert!(map.contains_key("baz"));
    assert!(map.contains_key(&EmoteId::from("foo")));
    assert!(!map.contains_key("no in here"));
}

#[test]
fn container_boost_unordered_flat_map() {
    let mut map = HashMap::new();
    map.insert(UserId::from("foo"), Tooltip::from("bar"));
    map.insert(UserId::from("baz"), Tooltip::from("qox"));
    assert!(map.contains_key("baz"));
    assert!(map.contains_key(&UserId::from("foo")));
    assert!(!map.contains_key("no in here"));
}

#[test]
fn rejects_ambiguous_messages() {
    assert!(!is_ascii_art("ordinary prose ⣿⣿⣿"));
    let hands = "👉🏿".repeat(10);
    assert!(!is_ascii_art(&format!("{hands} {hands}")));
}

#[test]
fn detects_mixed_unicode_art() {
    let braille = "\u{28FF}".repeat(20);
    let blocks = "\u{25AC}".repeat(20);
    let text = "x".repeat(200);
    assert!(is_ascii_art(&format!("{braille}{braille}")));
    assert!(is_ascii_art(&format!("{blocks} {text} {blocks}")));
    let row_with_blank = format!("{braille}\u{2800}{braille}");
    assert!(is_ascii_art(&format!(
        "{braille} mixed text {row_with_blank}"
    )));
}

#[test]
fn detects_emoji_art_by_grapheme() {
    let hands = "👉🏿".repeat(20);
    assert!(is_ascii_art(&format!("{hands} {hands}")));
}

fn steps(backoff: &mut ExponentialBackoff<3>) {
    for expected in [10, 20, 40, 40, 40, 40] {
        assert_eq!(backoff.next_delay(), Duration::from_millis(expected));
    }
}

#[test]
fn max_steps() {
    steps(&mut ExponentialBackoff::new(Duration::from_millis(10)));
}

#[test]
fn reset() {
    let mut backoff = ExponentialBackoff::new(Duration::from_millis(10));
    steps(&mut backoff);
    backoff.reset();
    steps(&mut backoff);
}

#[test]
fn parse_tag_string_cpp() {
    for (input, expected) in [
        (
            r"DefectiveCloak gifted a Tier 1 sub to aliiscrying!",
            "DefectiveCloak gifted a Tier 1 sub to aliiscrying!",
        ),
        (
            r"DefectiveCloak\s\sgifted\sa\sTier\s1\ssub\sto\s",
            "DefectiveCloak  gifted a Tier 1 sub to ",
        ),
        (
            r"DefectiveCloak\s\sgifted\sa\sTier\s1\ssub\sto\saliiscrying!",
            "DefectiveCloak  gifted a Tier 1 sub to aliiscrying!",
        ),
        (
            r"DefectiveCloak\sgifted\sa\sTier\s1\ssub\sto\saliiscrying!",
            "DefectiveCloak gifted a Tier 1 sub to aliiscrying!",
        ),
        (r"foo\:bar", "foo;bar"),
        (r"foo\\bar", r"foo\bar"),
    ] {
        assert_eq!(parse_tag_string(input), expected, "{input:?}");
    }
}

/// The C++ test waits for its timer; here the caller says when the cooldown is over.
#[test]
fn rate_limit_batch_two_parts() {
    let mut bucket = RatelimitBucket::new(5, Duration::from_millis(100));
    for message in 1..=5 {
        assert_eq!(bucket.send(message).map(|sent| sent.item), Some(message));
    }
    assert!(bucket.send(6).is_none());
    assert_eq!(bucket.cooldown_elapsed().map(|sent| sent.item), Some(6));
}
