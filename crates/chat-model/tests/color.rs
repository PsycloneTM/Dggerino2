// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/MessageColor` has no C++ tests.

use chat_model::color::{MessageColor, MessageColors, Rgba};

fn theme() -> MessageColors {
    MessageColors {
        regular_text: Rgba::new(1, 2, 3, 255),
        system_text: Rgba::new(4, 5, 6, 255),
        link_text: Rgba::new(7, 8, 9, 255),
    }
}

#[test]
fn rgba_hex_is_argb_like_qcolor() {
    assert_eq!(Rgba::new(0x12, 0x34, 0x56, 0x78).to_hex_argb(), "#78123456");
    assert_eq!(Rgba::new(255, 255, 255, 255).to_hex_argb(), "#ffffffff");
    assert_eq!(Rgba::new(0, 0, 0, 0).to_hex_argb(), "#00000000");
    assert_eq!(Rgba::new(0xab, 0xcd, 0xef, 0x01).to_hex_argb(), "#01abcdef");
}

#[test]
fn rgba_default_is_transparent_black() {
    assert_eq!(Rgba::default(), Rgba::new(0, 0, 0, 0));
}

#[test]
fn message_color_default_is_text() {
    assert_eq!(MessageColor::default(), MessageColor::Text);
}

#[test]
fn message_color_resolves_against_theme() {
    let theme = theme();
    assert_eq!(MessageColor::Text.resolve(&theme), theme.regular_text);
    assert_eq!(MessageColor::System.resolve(&theme), theme.system_text);
    assert_eq!(MessageColor::Link.resolve(&theme), theme.link_text);
    let custom = Rgba::new(10, 20, 30, 40);
    assert_eq!(MessageColor::Custom(custom).resolve(&theme), custom);
}

#[test]
fn message_color_display_strings() {
    assert_eq!(MessageColor::Text.to_display_string(), "Text");
    assert_eq!(MessageColor::System.to_display_string(), "System");
    assert_eq!(MessageColor::Link.to_display_string(), "Link");
    assert_eq!(
        MessageColor::Custom(Rgba::new(0x12, 0x34, 0x56, 0x78)).to_display_string(),
        "#78123456"
    );
}

#[test]
fn message_color_from_rgba_is_custom() {
    let c = Rgba::new(1, 1, 1, 1);
    assert_eq!(MessageColor::from(c), MessageColor::Custom(c));
}
