// SPDX-License-Identifier: MIT
//! Regression tests for WP-101 helpers that were previously present without committed tests.

use std::collections::HashMap;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use chat_util::aliases::{EmoteName, UserName};
use chat_util::ascii_art::is_ascii_art;
use chat_util::backoff::ExponentialBackoff;
use chat_util::cancellation::{CancellationToken, ScopedCancellationToken};
use chat_util::fuzzy::{fuzzy_to_float, fuzzy_to_int};
use chat_util::helpers::{
    codepoint_length, codepoint_slice, compare_emote_strings, format_rich_named_link,
    format_user_mention, is_neutral, k_format_numbers, parse_duration_to_seconds, shorten_string,
    split_list_into_batches, split_once,
};
use chat_util::irc_helpers::{parse_tag_string, slash_key_value};
use chat_util::once_flag::OnceFlag;
use chat_util::paths::{PathStyle, clean_path_with, combine_path_with};
use chat_util::ratelimit::RatelimitBucket;
use chat_util::tab_history::{MAX_TAB_HISTORY_SIZE, TabHistory};

#[test]
fn string_aliases_borrow_and_display_without_changing_the_value() {
    let mut names = HashMap::new();
    names.insert(UserName::from("cyclone"), 7);
    assert_eq!(names.get("cyclone"), Some(&7));
    assert_eq!(EmoteName::from("OMEGALUL").to_string(), "OMEGALUL");
}

#[test]
fn ascii_art_uses_symbol_grapheme_threshold() {
    assert!(!is_ascii_art(&"😀".repeat(39)));
    assert!(is_ascii_art(&"😀".repeat(40)));
    assert!(!is_ascii_art(&"x".repeat(200)));
}

#[test]
fn exponential_backoff_doubles_then_stays_capped_and_resets() {
    let mut backoff = ExponentialBackoff::<3>::new(Duration::from_millis(10));
    assert_eq!(backoff.next_delay(), Duration::from_millis(10));
    assert_eq!(backoff.next_delay(), Duration::from_millis(20));
    assert_eq!(backoff.next_delay(), Duration::from_millis(40));
    assert_eq!(backoff.next_delay(), Duration::from_millis(40));
    backoff.reset();
    assert_eq!(backoff.next_delay(), Duration::from_millis(10));
}

#[test]
fn cancellation_tokens_share_state_and_scoped_tokens_cancel_on_drop() {
    let default = CancellationToken::default();
    assert!(default.is_cancelled());

    let token = CancellationToken::new(false);
    let clone = token.clone();
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(clone.is_cancelled());

    let scoped = CancellationToken::new(false);
    {
        let _scope = ScopedCancellationToken::new(scoped.clone());
        assert!(!scoped.is_cancelled());
    }
    assert!(scoped.is_cancelled());
}

#[test]
fn scoped_cancellation_replacement_cancels_the_previous_token() {
    let old = CancellationToken::new(false);
    let new = CancellationToken::new(false);
    let mut scope = ScopedCancellationToken::new(old.clone());
    scope.set(new.clone());
    assert!(old.is_cancelled());
    assert!(!new.is_cancelled());
    drop(scope);
    assert!(new.is_cancelled());
}

#[test]
fn irc_tag_values_unescape_all_ircv3_sequences() {
    assert_eq!(
        parse_tag_string(r"hello\sworld\nnext\rline\:x\\"),
        "hello world\nnext\rline;x\\"
    );
    assert_eq!(parse_tag_string(r"a\qb"), "aqb");
    assert_eq!(parse_tag_string("tail\\"), "tail\\");
    assert_eq!(slash_key_value("badge/1").0, "badge");
    assert_eq!(slash_key_value("badge/1/2").1, "1/2");
    assert_eq!(slash_key_value("badge").1, "");
}

#[test]
fn once_flag_waits_and_notifies_multiple_waiters() {
    let flag = Arc::new(OnceFlag::new());
    assert!(!flag.is_set());
    assert!(!flag.wait_for(Duration::from_millis(1)));

    let waiter_flag = Arc::clone(&flag);
    let waiter = thread::spawn(move || waiter_flag.wait());
    flag.set();
    waiter.join().expect("waiter thread should finish");
    assert!(flag.is_set());
    assert!(flag.wait_for(Duration::ZERO));
}

#[test]
fn rate_limit_bucket_dispatches_immediately_until_budget_is_exhausted() {
    let cooldown = Duration::from_millis(250);
    let mut bucket = RatelimitBucket::new(2, cooldown);
    assert_eq!(
        bucket.send("a").map(|d| (d.item, d.cooldown)),
        Some(("a", cooldown))
    );
    assert_eq!(bucket.send("b").map(|d| d.item), Some("b"));
    assert!(bucket.send("c").is_none());
    assert!(bucket.send("d").is_none());
    assert_eq!(bucket.cooldown_elapsed().map(|d| d.item), Some("c"));
    assert_eq!(bucket.cooldown_elapsed().map(|d| d.item), Some("d"));
    assert!(bucket.cooldown_elapsed().is_none());
}

#[test]
fn path_helpers_match_qdir_clean_path_for_unix_and_windows() {
    assert_eq!(clean_path_with("a//b/../c/", PathStyle::Unix), "a/c");
    assert_eq!(clean_path_with("../../a/../b", PathStyle::Unix), "../../b");
    assert_eq!(clean_path_with("/../../a", PathStyle::Unix), "/a");
    assert_eq!(combine_path_with("", "x", PathStyle::Unix), "/x");
    assert_eq!(clean_path_with(r"C:\a\..\b\", PathStyle::Windows), "C:/b");
    assert_eq!(
        clean_path_with(r"\\server\share\a\..", PathStyle::Windows),
        "//server/share"
    );
}

#[test]
fn tab_history_clears_forward_entries_and_caps_size() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("a"), Some("b"));
    history.record_navigation(Some("b"), Some("c"));
    assert_eq!(history.go_back(), Some("b"));
    assert_eq!(history.go_back(), Some("a"));
    assert_eq!(history.go_forward(), Some("b"));
    history.record_navigation(Some("b"), Some("d"));
    assert_eq!(history.go_forward(), None);
    assert_eq!(history.go_back(), Some("b"));

    let mut large = TabHistory::new();
    for i in 0..(MAX_TAB_HISTORY_SIZE + 10) {
        large.record_navigation(None, Some(i));
    }
    assert_eq!(
        large.back_stack_most_recent_first().len(),
        MAX_TAB_HISTORY_SIZE - 1
    );
}

#[test]
fn fuzzy_conversion_reads_the_first_number() {
    assert_eq!(fuzzy_to_int("abc 123xyz", -1), 123);
    assert_eq!(fuzzy_to_int("no number", -1), -1);
    assert_eq!(fuzzy_to_int("999999999999999999", -1), 0);
    assert!((fuzzy_to_float("width 12.75px", -1.0) - 12.75).abs() < f32::EPSILON);
}

#[test]
fn helper_string_functions_preserve_unicode_boundaries() {
    assert_eq!(shorten_string("ab😀cd", 4), "ab😀...");
    assert_eq!(codepoint_length("a😀b"), 3);
    assert_eq!(codepoint_slice("a😀b", 1, 2), "😀");
    assert_eq!(split_once("left:right:tail", ":"), ("left", "right:tail"));
    assert_eq!(format_user_mention("Cyclone", true, true), "Cyclone,");
    assert_eq!(format_user_mention("Cyclone", false, true), "Cyclone");
    assert_eq!(
        format_rich_named_link("https://example.com", "example", false),
        "<a href=\"https://example.com\">example</a>"
    );
    assert_eq!(k_format_numbers(1500), "1K");
}

#[test]
fn helper_duration_and_neutrality_cases() {
    assert_eq!(parse_duration_to_seconds("2h 30m", 1), 9000);
    assert_eq!(parse_duration_to_seconds("45", 60), 2700);
    assert_eq!(parse_duration_to_seconds("1w 3s 70", 1), -1);
    assert!(is_neutral("123 !!! 😀"));
    assert!(!is_neutral("123 abc"));
}

#[test]
fn batch_split_and_emote_ordering_are_stable() {
    assert_eq!(
        split_list_into_batches(&[1, 2, 3, 4, 5], 2),
        vec![vec![1, 2], vec![3, 4], vec![5]]
    );
    assert!(split_list_into_batches::<i32>(&[1, 2], 0).is_empty());
    // C++ compareEmoteStrings() breaks case-insensitive ties with `a > b`
    assert!(compare_emote_strings("abc", "ABC"));
    assert!(!compare_emote_strings("ABC", "abc"));
}

#[test]
fn separates_thousands() {
    let texts = [0, 999, 1000, -1_234_567].map(chat_util::helpers::localize_number);
    assert_eq!(texts, ["0", "999", "1,000", "-1,234,567"]);
}
