// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `util/VectorMessageSink` has no C++ tests.

use std::sync::Arc;

use chat_model::flags::MessageFlags as F;
use chat_model::message::Message;
use chat_model::message_similarity::SimilarityConfig;
use chat_model::message_sink::{
    MessageContext, MessageSink, MessageSinkTraits, ModerationMessages, TimeoutStackStyle,
};
use chat_model::vector_message_sink::VectorMessageSink;

type Msg = Message<(), ()>;

const T: i64 = 451_258_620_000; // 1984-04-20T21:37:00Z

struct Moderation(TimeoutStackStyle);

impl ModerationMessages<(), ()> for Moderation {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        self.0
    }
    fn timeout_message(&self, original: &Msg, count: u32) -> Msg {
        let mut m = Msg::new();
        m.message_text = format!("timeout {} x{count}", original.timeout_user);
        m
    }
    fn clear_chat_message(&self, _original: &Msg, count: u32) -> Msg {
        let mut m = Msg::new();
        m.message_text = format!("clear x{count}");
        m
    }
}

fn sink(style: TimeoutStackStyle, extra: F) -> VectorMessageSink<(), ()> {
    VectorMessageSink::new(
        MessageSinkTraits::empty(),
        extra,
        Arc::new(Moderation(style)),
    )
}

fn plain() -> VectorMessageSink<(), ()> {
    sink(TimeoutStackStyle::DontStackBeyondUserMessage, F::empty())
}

fn chat(id: &str, login: &str, text: &str, ts: i64) -> Arc<Msg> {
    let mut m = Msg::new();
    m.id = id.into();
    m.login_name = login.into();
    m.message_text = text.into();
    m.timestamp_ms = ts;
    Arc::new(m)
}

fn timeout(user: &str, ts: i64) -> Arc<Msg> {
    let mut m = Msg::new();
    m.timeout_user = user.into();
    m.timestamp_ms = ts;
    m.flags.insert(F::TIMEOUT | F::MODERATION_ACTION);
    Arc::new(m)
}

fn clear(ts: i64) -> Arc<Msg> {
    let mut m = Msg::new();
    m.timestamp_ms = ts;
    m.flags.insert(F::CLEAR_CHAT | F::MODERATION_ACTION);
    Arc::new(m)
}

fn add(s: &VectorMessageSink<(), ()>, m: &Arc<Msg>) {
    s.add_message(Arc::clone(m), MessageContext::Original, None);
}

#[test]
fn add_message_keeps_order_and_snapshots_are_copies() {
    let s = plain();
    let (a, b) = (chat("a", "u", "1", T), chat("b", "u", "2", T));
    add(&s, &a);
    let snapshot = s.messages();
    add(&s, &b);

    assert_eq!(snapshot.len(), 1);
    let all = s.messages();
    assert!(Arc::ptr_eq(&all[0], &a) && Arc::ptr_eq(&all[1], &b));
}

#[test]
fn additional_flags_are_applied_to_added_messages() {
    let s = sink(TimeoutStackStyle::DontStack, F::RECENT_MESSAGE);
    let m = chat("a", "u", "1", T);
    m.flags.insert(F::ACTION);
    add(&s, &m);
    assert_eq!(m.flags.get(), F::ACTION | F::RECENT_MESSAGE);
}

#[test]
fn take_messages_returns_everything() {
    let s = plain();
    add(&s, &chat("a", "u", "1", T));
    add(&s, &chat("b", "u", "2", T));
    assert_eq!(s.take_messages().len(), 2);
}

#[test]
fn sink_traits_are_returned_as_given() {
    let traits = MessageSinkTraits::ADD_MENTIONS_TO_GLOBAL_CHANNEL
        | MessageSinkTraits::UPDATE_CURRENT_USER_STATE;
    let s = VectorMessageSink::<(), ()>::new(
        traits,
        F::empty(),
        Arc::new(Moderation(TimeoutStackStyle::DontStack)),
    );
    assert_eq!(s.sink_traits(), traits);
}

#[test]
fn find_message_by_id_returns_the_newest_match() {
    let s = plain();
    let old = chat("same", "u", "old", T);
    let other = chat("other", "u", "x", T);
    let new = chat("same", "u", "new", T);
    for m in [&old, &other, &new] {
        add(&s, m);
    }
    assert!(Arc::ptr_eq(&s.find_message_by_id("same").unwrap(), &new));
    assert!(Arc::ptr_eq(&s.find_message_by_id("other").unwrap(), &other));
    assert!(s.find_message_by_id("missing").is_none());
}

#[test]
fn disable_all_messages_flags_every_message() {
    let s = plain();
    let (a, b) = (chat("a", "u", "1", T), chat("b", "u", "2", T));
    add(&s, &a);
    add(&s, &b);
    s.disable_all_messages();
    assert!(a.flags.contains(F::DISABLED) && b.flags.contains(F::DISABLED));
}

#[test]
fn disable_all_messages_leaves_recent_messages_alone() {
    let s = sink(TimeoutStackStyle::DontStack, F::RECENT_MESSAGE);
    let a = chat("a", "u", "1", T);
    add(&s, &a);
    s.disable_all_messages();
    assert!(!a.flags.contains(F::DISABLED));
}

fn similarity_cfg() -> SimilarityConfig {
    SimilarityConfig {
        enabled: true,
        hide_myself: true,
        by_same_user: true,
        max_delay_secs: 5,
        max_messages_to_check: 10,
        percentage: 0.9,
        color_disabled: false,
    }
}

#[test]
fn similarity_filter_flags_a_repeat_of_a_stored_message() {
    let s = plain();
    add(&s, &chat("a", "forsen", "i'm chicken", T));

    let repeat = chat("b", "forsen", "i'm chicken", T + 1_000);
    s.apply_similarity_filters(&repeat, &similarity_cfg(), "");
    assert!(repeat.flags.contains(F::SIMILAR));

    let different = chat("c", "forsen", "something else entirely", T + 1_000);
    s.apply_similarity_filters(&different, &similarity_cfg(), "");
    assert!(!different.flags.contains(F::SIMILAR));
}

#[test]
fn similarity_filter_keeps_the_messages_existing_flags() {
    let s = plain();
    add(&s, &chat("a", "forsen", "i'm chicken", T));
    let repeat = chat("b", "forsen", "i'm chicken", T + 1_000);
    repeat.flags.insert(F::HIGHLIGHTED);
    s.apply_similarity_filters(&repeat, &similarity_cfg(), "");
    assert!(repeat.flags.contains(F::HIGHLIGHTED | F::SIMILAR));
}

#[test]
fn a_repeated_timeout_replaces_the_earlier_one_and_counts_it() {
    let s = sink(TimeoutStackStyle::DontStackBeyondUserMessage, F::DO_NOT_LOG);
    add(&s, &timeout("user", T));
    s.add_or_replace_timeout(timeout("user", T + 1_000), T + 1_000);

    let all = s.messages();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].count, 2);
    assert_eq!(all[0].message_text, "timeout user x2");
    assert_eq!(all[0].timeout_user, "user");
    assert!(all[0].flags.contains(F::TIMEOUT | F::MODERATION_ACTION));
    assert!(
        all[0].flags.contains(F::DO_NOT_LOG),
        "the sink's flags are applied to the merge"
    );
}

#[test]
fn timeouts_of_different_users_are_not_merged() {
    let s = plain();
    add(&s, &timeout("a", T));
    s.add_or_replace_timeout(timeout("b", T + 1_000), T + 1_000);
    assert_eq!(s.messages().len(), 2);
}

#[test]
fn a_timeout_after_the_merge_window_is_added() {
    let s = plain();
    add(&s, &timeout("a", T));
    s.add_or_replace_timeout(timeout("a", T + 6_000), T + 6_000);
    assert_eq!(s.messages().len(), 2);
}

#[test]
fn timeout_does_not_stack_beyond_a_message_of_the_user() {
    let s = plain();
    add(&s, &timeout("a", T));
    add(&s, &chat("m", "a", "hi", T + 500));
    s.add_or_replace_timeout(timeout("a", T + 1_000), T + 1_000);
    assert_eq!(s.messages().len(), 3);
}

#[test]
fn hard_stacking_merges_across_user_messages() {
    let s = sink(TimeoutStackStyle::StackHard, F::empty());
    add(&s, &timeout("a", T));
    add(&s, &chat("m", "a", "hi", T + 500));
    s.add_or_replace_timeout(timeout("a", T + 1_000), T + 1_000);
    let all = s.messages();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].count, 2);
}

#[test]
fn the_sink_does_not_disable_the_timed_out_users_messages() {
    // `VectorMessageSink` passes `disable_user_messages = false`
    let s = plain();
    let m = chat("m", "a", "hi", T);
    add(&s, &m);
    s.add_or_replace_timeout(timeout("a", T + 1_000), T + 1_000);
    assert!(!m.flags.contains(F::DISABLED));
    assert_eq!(s.messages().len(), 2);
}

#[test]
fn no_stacking_adds_every_timeout() {
    let s = sink(TimeoutStackStyle::DontStack, F::empty());
    add(&s, &timeout("a", T));
    s.add_or_replace_timeout(timeout("a", T + 1_000), T + 1_000);
    assert_eq!(s.messages().len(), 2);
}

#[test]
fn consecutive_clear_chats_merge() {
    let s = sink(TimeoutStackStyle::DontStackBeyondUserMessage, F::DO_NOT_LOG);
    add(&s, &clear(T));
    s.add_or_replace_clear_chat(clear(T + 1_000), T + 1_000);

    let all = s.messages();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].message_text, "clear x2");
    assert!(all[0].flags.contains(F::CLEAR_CHAT | F::DO_NOT_LOG));
}

#[test]
fn clear_chat_is_added_after_a_normal_message_or_when_stale_or_unstacked() {
    let s = plain();
    add(&s, &clear(T));
    add(&s, &chat("m", "u", "hi", T + 500));
    s.add_or_replace_clear_chat(clear(T + 1_000), T + 1_000);
    assert_eq!(s.messages().len(), 3, "a chat message ends the stack");

    let s = plain();
    add(&s, &clear(T));
    s.add_or_replace_clear_chat(clear(T + 6_000), T + 6_000);
    assert_eq!(s.messages().len(), 2, "outside the 5s window");

    let s = sink(TimeoutStackStyle::DontStack, F::empty());
    add(&s, &clear(T));
    s.add_or_replace_clear_chat(clear(T + 1_000), T + 1_000);
    assert_eq!(s.messages().len(), 2, "stacking disabled");
}
