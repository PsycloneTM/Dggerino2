// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/Message` has no C++ tests.

use std::sync::Arc;

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags as EF;
use chat_model::flags::MessageFlags as F;
use chat_model::font_style::FontStyle;
use chat_model::message::{
    AnnouncementColor, AtomicMessageFlags, Message, MessagePlatform, ReplyStatus, TwitchBadge,
};
use chat_model::message_similarity::SimilarityMessage;
use chat_model::message_thread::MessageThread;

type Msg = Message<(), ()>;

const NOW: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn msg(login: &str, timestamp_ms: i64) -> Msg {
    let mut m = Msg::new();
    m.login_name = login.into();
    m.timestamp_ms = timestamp_ms;
    m
}

#[test]
fn new_message_has_the_c_plus_plus_defaults() {
    let m = Msg::new();
    assert_eq!(m.count, 1);
    assert!(!m.is_frozen());
    assert!(m.flags.get().is_empty());
    assert_eq!(m.platform, MessagePlatform::AnyOrTwitch);
    assert_eq!(m.announcement_color, AnnouncementColor::Primary);
    assert_eq!(m.bits, 0);
    assert!(m.username_color.is_none());
    assert!(m.highlight_color.is_none());
    assert!(m.reply_thread.is_none() && m.reply_parent.is_none() && m.reward.is_none());
    assert!(m.elements.is_empty());
    assert_eq!(Message::<(), ()>::default().count, 1);
}

#[test]
fn atomic_flags_set_insert_remove() {
    let flags = AtomicMessageFlags::new(F::SYSTEM);
    assert_eq!(flags.get(), F::SYSTEM);

    flags.insert(F::HIGHLIGHTED | F::DISABLED);
    assert_eq!(flags.get(), F::SYSTEM | F::HIGHLIGHTED | F::DISABLED);

    flags.remove(F::HIGHLIGHTED);
    assert_eq!(flags.get(), F::SYSTEM | F::DISABLED);
    flags.remove(F::TIMEOUT); // not set: no effect
    assert_eq!(flags.get(), F::SYSTEM | F::DISABLED);

    flags.set(F::WHISPER);
    assert_eq!(flags.get(), F::WHISPER);
}

#[test]
fn atomic_flags_contains_is_all_and_intersects_is_any() {
    let flags = AtomicMessageFlags::new(F::SYSTEM | F::TIMEOUT);
    assert!(flags.contains(F::SYSTEM));
    assert!(flags.contains(F::SYSTEM | F::TIMEOUT));
    assert!(!flags.contains(F::SYSTEM | F::WHISPER));
    assert!(flags.intersects(F::SYSTEM | F::WHISPER));
    assert!(!flags.intersects(F::WHISPER | F::DEBUG));
    assert!(!flags.intersects(F::empty()));
}

#[test]
fn flags_of_a_shared_message_can_change() {
    let m = Arc::new(Msg::new());
    let other = Arc::clone(&m);
    other.flags.insert(F::DISABLED);
    assert!(m.flags.contains(F::DISABLED));
}

#[test]
fn freeze_is_one_way() {
    let m = Msg::new();
    assert!(!m.is_frozen());
    m.freeze();
    assert!(m.is_frozen());
    m.freeze();
    assert!(m.is_frozen());
}

#[test]
fn scroll_bar_highlight_needs_the_flag_and_a_colour() {
    let colour = Rgba::new(1, 2, 3, 255);
    let mut m = Msg::new();
    m.highlight_color = Some(colour);
    assert_eq!(m.scroll_bar_highlight(), None, "not flagged");

    m.flags.insert(F::HIGHLIGHTED);
    assert_eq!(m.scroll_bar_highlight(), Some(colour));

    m.highlight_color = None;
    assert_eq!(m.scroll_bar_highlight(), None, "flagged, no colour");
}

#[test]
fn twitch_badge_defaults_to_the_vanity_slot() {
    let badge = TwitchBadge::new("subscriber", "18");
    assert_eq!(badge.key, "subscriber");
    assert_eq!(badge.value, "18");
    assert_eq!(badge.flag, EF::BADGE_VANITY);
}

#[test]
fn clone_message_copies_every_field() {
    let root = Arc::new(msg("root", NOW));
    let thread = Arc::new(MessageThread::new(Arc::clone(&root)));
    let parent = Arc::new(msg("parent", NOW));

    let mut m = msg("login", NOW - 5);
    m.flags.set(F::HIGHLIGHTED | F::ACTION);
    m.id = "id".into();
    m.search_text = "search".into();
    m.message_text = "text".into();
    m.display_name = "Display".into();
    m.localized_name = "Local".into();
    m.user_id = "uid".into();
    m.timeout_user = "tu".into();
    m.channel_name = "chan".into();
    m.username_color = Some(Rgba::new(1, 2, 3, 4));
    m.highlight_color = Some(Rgba::new(5, 6, 7, 8));
    m.twitch_badges.push(TwitchBadge::new("vip", "1"));
    m.twitch_badge_infos.insert("subscriber".into(), "3".into());
    m.external_badges.push("betterttv:pro".into());
    m.reply_thread = Some(Arc::clone(&thread));
    m.reply_parent = Some(Arc::clone(&parent));
    m.count = 4;
    m.bits = 100;
    m.platform = MessagePlatform::Dgg;
    m.announcement_color = AnnouncementColor::Purple;
    m.elements.push(MessageElement::text(
        "a b",
        EF::TEXT,
        MessageColor::Text,
        FontStyle::ChatMedium,
    ));

    let c = m.clone_message();
    assert_eq!(c.flags.get(), m.flags.get());
    assert_eq!(c.id, "id");
    assert_eq!(c.search_text, "search");
    assert_eq!(c.message_text, "text");
    assert_eq!(c.login_name, "login");
    assert_eq!(c.display_name, "Display");
    assert_eq!(c.localized_name, "Local");
    assert_eq!(c.user_id, "uid");
    assert_eq!(c.timeout_user, "tu");
    assert_eq!(c.channel_name, "chan");
    assert_eq!(c.username_color, m.username_color);
    assert_eq!(c.highlight_color, m.highlight_color);
    assert_eq!(c.timestamp_ms, NOW - 5);
    assert_eq!(c.twitch_badges, m.twitch_badges);
    assert_eq!(c.twitch_badge_infos, m.twitch_badge_infos);
    assert_eq!(c.external_badges, m.external_badges);
    assert!(Arc::ptr_eq(c.reply_thread.as_ref().unwrap(), &thread));
    assert!(Arc::ptr_eq(c.reply_parent.as_ref().unwrap(), &parent));
    assert_eq!(c.count, 4);
    assert_eq!(c.bits, 100);
    assert_eq!(c.platform, MessagePlatform::Dgg);
    assert_eq!(c.announcement_color, AnnouncementColor::Purple);
    assert_eq!(c.elements, m.elements);
}

#[test]
fn clone_message_is_independent_and_not_frozen() {
    let m = msg("login", NOW);
    m.freeze();
    m.flags.insert(F::SYSTEM);

    let c = m.clone_message();
    assert!(!c.is_frozen(), "the C++ clone is not frozen");

    c.flags.insert(F::DISABLED);
    assert!(!m.flags.contains(F::DISABLED), "flags are not shared");
}

#[test]
fn replyable_needs_a_login_name() {
    assert_eq!(msg("", NOW).is_replyable(NOW), ReplyStatus::NotReplyable);
    assert_eq!(msg("a", NOW).is_replyable(NOW), ReplyStatus::Replyable);
}

#[test]
fn each_blocking_flag_makes_a_message_not_replyable() {
    for flag in [
        F::SYSTEM,
        F::SUBSCRIPTION,
        F::TIMEOUT,
        F::WHISPER,
        F::MODERATION_ACTION,
        F::INVALID_REPLY_TARGET,
    ] {
        let m = msg("a", NOW);
        m.flags.insert(flag);
        assert_eq!(m.is_replyable(NOW), ReplyStatus::NotReplyable, "{flag:?}");
    }
    // other flags do not matter
    let m = msg("a", NOW);
    m.flags.insert(F::HIGHLIGHTED | F::ACTION | F::DISABLED);
    assert_eq!(m.is_replyable(NOW), ReplyStatus::Replyable);
}

#[test]
fn messages_older_than_a_day_are_not_replyable() {
    // exactly 24h is still replyable (the C++ compares `> oneDayInSeconds`)
    assert_eq!(
        msg("a", NOW - DAY_MS).is_replyable(NOW),
        ReplyStatus::Replyable
    );
    // `QDateTime::secsTo` truncates, so up to 999ms past the day still counts as a day
    assert_eq!(
        msg("a", NOW - DAY_MS - 999).is_replyable(NOW),
        ReplyStatus::Replyable
    );
    assert_eq!(
        msg("a", NOW - DAY_MS - 1000).is_replyable(NOW),
        ReplyStatus::NotReplyable
    );
    // a message from the future is fine
    assert_eq!(
        msg("a", NOW + 5_000).is_replyable(NOW),
        ReplyStatus::Replyable
    );
}

fn reply_in(root: Msg, reply: Msg) -> Msg {
    let thread = Arc::new(MessageThread::new(Arc::new(root)));
    let mut reply = reply;
    reply.reply_thread = Some(thread);
    reply
}

#[test]
fn replies_in_a_replyable_thread() {
    let reply = reply_in(msg("root-user", NOW), msg("a", NOW));
    assert_eq!(reply.is_replyable(NOW), ReplyStatus::ReplyableWithThread);
}

#[test]
fn a_not_replyable_reply_in_a_replyable_thread() {
    let blocked = msg("a", NOW);
    blocked.flags.insert(F::WHISPER);
    let reply = reply_in(msg("root-user", NOW), blocked);
    assert_eq!(reply.is_replyable(NOW), ReplyStatus::NotReplyableWithThread);

    let old = reply_in(msg("root-user", NOW), msg("a", NOW - 2 * DAY_MS));
    assert_eq!(old.is_replyable(NOW), ReplyStatus::NotReplyableWithThread);
}

#[test]
fn a_not_replyable_root_blocks_every_reply() {
    let root = msg("root-user", NOW);
    root.flags.insert(F::INVALID_REPLY_TARGET);
    let reply = reply_in(root, msg("a", NOW));
    assert_eq!(
        reply.is_replyable(NOW),
        ReplyStatus::NotReplyableDueToThread
    );

    // also when the reply itself is not replyable: the root decides first
    let blocked = msg("a", NOW);
    blocked.flags.insert(F::SYSTEM);
    let root = msg("", NOW);
    let reply = reply_in(root, blocked);
    assert_eq!(
        reply.is_replyable(NOW),
        ReplyStatus::NotReplyableDueToThread
    );
}

#[test]
fn an_old_root_blocks_replies() {
    let reply = reply_in(msg("root-user", NOW - 2 * DAY_MS), msg("a", NOW));
    assert_eq!(
        reply.is_replyable(NOW),
        ReplyStatus::NotReplyableDueToThread
    );
}

#[test]
fn similarity_view_of_an_arc_message() {
    let mut m = msg("forsen", 42);
    m.message_text = "chicken".into();
    let m = Arc::new(m);
    assert_eq!(SimilarityMessage::login_name(&m), "forsen");
    assert_eq!(SimilarityMessage::message_text(&m), "chicken");
    assert_eq!(SimilarityMessage::timestamp_ms(&m), 42);
}
