// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `DisplayBadge` and `FontStyle` have no C++ tests.

use chat_model::display_badge::DisplayBadge;
use chat_model::font_style::FontStyle;

#[test]
fn display_badge_new_and_default() {
    let badge = DisplayBadge::new("Subscriber", "subscriber");
    assert_eq!(badge.display_name, "Subscriber");
    assert_eq!(badge.badge_name, "subscriber");
    assert_eq!(DisplayBadge::default(), DisplayBadge::new("", ""));
    assert_ne!(badge, DisplayBadge::new("Subscriber", "vip"));
}

#[test]
fn font_style_default_is_chat_medium() {
    assert_eq!(FontStyle::default(), FontStyle::ChatMedium);
}

#[test]
fn font_style_is_chat_covers_exactly_the_chat_range() {
    let chat = [
        FontStyle::ChatSmall,
        FontStyle::ChatMediumSmall,
        FontStyle::ChatMedium,
        FontStyle::ChatMediumBold,
        FontStyle::ChatMediumItalic,
        FontStyle::ChatLarge,
        FontStyle::ChatVeryLarge,
    ];
    let other = [
        FontStyle::Tiny,
        FontStyle::TimestampMedium,
        FontStyle::UiMedium,
        FontStyle::UiMediumBold,
        FontStyle::UiTabs,
    ];
    for style in chat {
        assert!(style.is_chat(), "{style:?}");
    }
    for style in other {
        assert!(!style.is_chat(), "{style:?}");
    }
}
