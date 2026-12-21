// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Bit positions of `MessageFlags` and `MessageElementFlags`. The C++ enums
//! (`messages/MessageFlag.hpp`, `MessageElementFlag` in `messages/MessageElement.hpp`) have no
//! tests; the values below were checked against them, and the flags are persisted and compared
//! across crates, so a changed bit must fail here.

use chat_model::element_flags::MessageElementFlags as E;
use chat_model::flags::MessageFlags as F;

#[test]
fn message_flag_bits_match_cpp() {
    let table: &[(F, u32)] = &[
        (F::SYSTEM, 0),
        (F::TIMEOUT, 1),
        (F::HIGHLIGHTED, 2),
        (F::DO_NOT_TRIGGER_NOTIFICATION, 3),
        (F::CENTERED, 4),
        (F::DISABLED, 5),
        (F::DISABLE_COMPACT_EMOTES, 6),
        (F::COLLAPSED, 7),
        (F::CONNECTED_MESSAGE, 8),
        (F::DISCONNECTED_MESSAGE, 9),
        (F::UNTIMEOUT, 10),
        (F::PUB_SUB, 11),
        (F::SUBSCRIPTION, 12),
        (F::DO_NOT_LOG, 13),
        (F::AUTO_MOD, 14),
        (F::RECENT_MESSAGE, 15),
        (F::WHISPER, 16),
        (F::DEBUG, 18),
        (F::SIMILAR, 19),
        (F::REDEEMED_HIGHLIGHT, 20),
        (F::REDEEMED_CHANNEL_POINT_REWARD, 21),
        (F::SHOW_IN_MENTIONS, 22),
        (F::FIRST_MESSAGE, 23),
        (F::REPLY_MESSAGE, 24),
        (F::SUBSCRIBED_THREAD, 26),
        (F::CHEER_MESSAGE, 27),
        (F::LIVE_UPDATES_ADD, 28),
        (F::LIVE_UPDATES_REMOVE, 29),
        (F::LIVE_UPDATES_UPDATE, 30),
        (F::AUTO_MOD_OFFENDING_MESSAGE_HEADER, 31),
        (F::AUTO_MOD_OFFENDING_MESSAGE, 32),
        (F::LOW_TRUST_USERS, 33),
        (F::RESTRICTED_MESSAGE, 34),
        (F::MONITORED_MESSAGE, 35),
        (F::ACTION, 36),
        (F::SHARED_MESSAGE, 37),
        (F::AUTO_MOD_BLOCKED_TERM, 38),
        (F::CLEAR_CHAT, 39),
        (F::EVENT_SUB, 40),
        (F::MODERATION_ACTION, 41),
        (F::INVALID_REPLY_TARGET, 42),
        (F::WATCH_STREAK, 43),
        (F::ANNOUNCEMENT, 44),
        (F::UNCATEGORIZED_NOTIFICATION, 45),
        (F::ASCII_ART, 46),
        (F::DGG_SUBSCRIPTION, 47),
        (F::DGG_GIFT, 48),
        (F::DGG_DONATION, 49),
        (F::DGG_SPOTLIGHT, 50),
        (F::DGG_BROADCAST, 51),
        (F::DGG_X_POST, 52),
        (F::DGG_VESTABOARD, 53),
    ];
    for (flag, shift) in table {
        assert_eq!(flag.bits(), 1u64 << shift, "{flag:?}");
    }
    let all = table.iter().fold(F::empty(), |acc, (flag, _)| acc | *flag);
    assert_eq!(
        all.bits().count_ones() as usize,
        table.len(),
        "bits overlap"
    );
}

#[test]
fn message_flags_default_is_empty() {
    assert_eq!(F::default(), F::empty());
    assert_eq!(F::default().bits(), 0);
}

#[test]
fn message_flags_unused_bits_are_unassigned() {
    // bits 17 and 25 are unused in the C++ enum
    for shift in [17u32, 25] {
        assert_eq!(F::all().bits() & (1u64 << shift), 0, "bit {shift}");
    }
}

#[test]
fn element_flag_bits_match_cpp() {
    let table: &[(E, u32)] = &[
        (E::MISC, 0),
        (E::TEXT, 1),
        (E::USERNAME, 2),
        (E::TIMESTAMP, 3),
        (E::EMOTE_IMAGE, 4),
        (E::EMOTE_TEXT, 5),
        (E::BADGE_BTTV, 6),
        (E::TWITCH_GIF, 7),
        (E::CHANNEL_POINT_REWARD, 8),
        (E::BITS_STATIC, 11),
        (E::BITS_ANIMATED, 12),
        (E::BADGE_GLOBAL_AUTHORITY, 13),
        (E::BADGE_PREDICTIONS, 14),
        (E::BADGE_CHANNEL_AUTHORITY, 15),
        (E::BADGE_SUBSCRIPTION, 16),
        (E::BADGE_VANITY, 17),
        (E::BADGE_CHATTERINO, 18),
        (E::BADGE_FFZ, 19),
        (E::CHANNEL_NAME, 20),
        (E::BITS_AMOUNT, 21),
        (E::MODERATOR_TOOLS, 22),
        (E::EMOJI_IMAGE, 23),
        (E::EMOJI_TEXT, 24),
        (E::ALWAYS_SHOW, 25),
        (E::COLLAPSED, 26),
        (E::MENTION, 27),
        (E::LOWERCASE_LINKS, 29),
        (E::REPLIED_MESSAGE, 32),
        (E::REPLY_BUTTON, 33),
        (E::BADGE_SEVEN_TV, 36),
        (E::BADGE_SHARED_CHANNEL, 37),
        (E::HEADER_TIMESTAMP, 38),
        (E::ANNOUNCEMENT_HEADER, 39),
        (E::SUBSCRIPTION_HEADER, 40),
        (E::WATCH_STREAK_HEADER, 41),
        (E::KICK_USERNAME, 50),
        (E::PLATFORM_BADGE_ALWAYS, 51),
        (E::PLATFORM_BADGE_IF_UNSELECTED, 52),
        (E::DGG_RAINBOW_USERNAME, 53),
        (E::DGG_COMBO_TEXT, 54),
        (E::DGG_COMBO_SPLAT, 55),
        (E::DGG_COMBO_BODY, 56),
    ];
    for (flag, shift) in table {
        assert_eq!(flag.bits(), 1u64 << shift, "{flag:?}");
    }
    let all = table.iter().fold(E::empty(), |acc, (flag, _)| acc | *flag);
    assert_eq!(
        all.bits().count_ones() as usize,
        table.len(),
        "bits overlap"
    );
}

#[test]
fn element_flag_composites_match_cpp() {
    assert_eq!(E::EMOTE, E::EMOTE_IMAGE | E::EMOTE_TEXT);
    assert_eq!(E::EMOJI_ALL, E::EMOJI_IMAGE | E::EMOJI_TEXT);
    assert_eq!(
        E::CHANNEL_POINT_REWARD_IMAGE,
        E::CHANNEL_POINT_REWARD | E::EMOTE_IMAGE
    );
    assert_eq!(
        E::BADGES,
        E::BADGE_GLOBAL_AUTHORITY
            | E::BADGE_PREDICTIONS
            | E::BADGE_CHANNEL_AUTHORITY
            | E::BADGE_SUBSCRIPTION
            | E::BADGE_VANITY
            | E::BADGE_CHATTERINO
            | E::BADGE_SEVEN_TV
            | E::BADGE_FFZ
            | E::BADGE_SHARED_CHANNEL
            | E::BADGE_BTTV
    );
    assert_eq!(
        E::DEFAULT,
        E::TIMESTAMP
            | E::BADGES
            | E::USERNAME
            | E::BITS_STATIC
            | E::EMOTE_IMAGE
            | E::BITS_AMOUNT
            | E::TEXT
            | E::ALWAYS_SHOW
    );
}

#[test]
fn element_flags_default_is_empty_and_default_set_excludes_text_emotes() {
    assert_eq!(E::default(), E::empty());
    assert!(E::DEFAULT.contains(E::EMOTE_IMAGE));
    assert!(!E::DEFAULT.contains(E::EMOTE_TEXT));
    assert!(!E::DEFAULT.contains(E::MODERATOR_TOOLS));
}
