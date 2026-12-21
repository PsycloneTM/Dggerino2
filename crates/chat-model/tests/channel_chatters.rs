// SPDX-License-Identifier: MIT
//! from tests/src/ChannelChatters.cpp
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::Rgba;

fn rgb(r: u8, g: u8, b: u8) -> Rgba {
    Rgba::new(r, g, b, 255)
}

const WHITE: Rgba = Rgba::new(255, 255, 255, 255); // #fff
const MAGENTA: Rgba = Rgba::new(255, 0, 255, 255); // #f0f

// TEST(ChannelChatters, insertSameUser)
#[test]
fn channel_chatters_insert_same_user() {
    let chatters = ChannelChatters::new();
    assert_eq!(chatters.colors_size(), 0);
    chatters.set_user_color("pajlada", WHITE);
    assert_eq!(chatters.colors_size(), 1);
    chatters.set_user_color("pajlada", WHITE);
    assert_eq!(chatters.colors_size(), 1);
}

// TEST(ChannelChatters, insertSameUserUpdatesColor)
#[test]
fn channel_chatters_insert_same_user_updates_color() {
    let chatters = ChannelChatters::new();
    chatters.set_user_color("pajlada", WHITE);
    assert_eq!(chatters.user_color("pajlada"), Some(WHITE));
    chatters.set_user_color("pajlada", MAGENTA);
    assert_eq!(chatters.user_color("pajlada"), Some(MAGENTA));
}

// TEST(ChannelChatters, getNonExistantUser)
#[test]
fn channel_chatters_get_non_existant_user() {
    let chatters = ChannelChatters::new();
    // the C++ returns an invalid `QColor()`
    assert_eq!(chatters.user_color("nonexistantuser"), None);
}

// TEST(ChannelChatters, getDoesNotCreate)
#[test]
fn channel_chatters_get_does_not_create() {
    let chatters = ChannelChatters::new();
    assert_eq!(chatters.colors_size(), 0);
    chatters.user_color("nonexistantuser");
    assert_eq!(chatters.colors_size(), 0);
}

// TEST(ChannelChatters, insertMaxSize)
#[test]
fn channel_chatters_insert_max_size() {
    let chatters = ChannelChatters::new();
    let (red, blue, dark_blue) = (rgb(255, 0, 0), rgb(0, 0, 255), rgb(0, 0, 238));

    // Prime chatters with 2 control entries
    chatters.set_user_color("pajlada", red);
    chatters.set_user_color("zneix", MAGENTA);
    assert_eq!(chatters.user_color("pajlada"), Some(red));
    assert_eq!(chatters.user_color("zneix"), Some(MAGENTA));
    assert_eq!(chatters.user_color("nonexistantuser"), None);
    assert_eq!(chatters.colors_size(), 2);

    for i in 0..ChannelChatters::MAX_CHATTER_COLOR_COUNT - 1 {
        chatters.set_user_color(&format!("user{i}"), blue);
    }

    // Should have bumped ONE entry out (pajlada)
    assert_eq!(chatters.user_color("pajlada"), None);
    assert_eq!(chatters.user_color("zneix"), Some(MAGENTA));
    assert_eq!(chatters.user_color("user1"), Some(blue));

    chatters.set_user_color("newuser", dark_blue);
    for i in 0..ChannelChatters::MAX_CHATTER_COLOR_COUNT {
        chatters.set_user_color(&format!("user{i}"), blue);
    }

    // One more entry should be bumped out (zneix)
    assert_eq!(chatters.user_color("pajlada"), None);
    assert_eq!(chatters.user_color("zneix"), None);
    assert_eq!(chatters.user_color("user1"), Some(blue));
}
