// SPDX-License-Identifier: MIT
//! System, reconnect and moderation lines. The C++ has no tests of its own for them.

use chat_model::element::ElementKind;
use chat_model::flags::MessageFlags;
use chat_model::link::LinkType;
use chat_model::message::Message;
use dgg::builder::system::{LineTime, make_moderation_line, make_reconnect_line, make_system_line};

/// (text, trailing space) of every text element.
fn texts(message: &Message<(), ()>) -> Vec<(String, bool)> {
    message
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Text(data) => Some((data.words.join(" "), element.trailing_space)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_system_line() {
    let message: Message<(), ()> = make_system_line(LineTime::default(), "hi there", true, true);
    assert_eq!(texts(&message), [("hi there".to_owned(), true)]);
    assert!(message.flags.contains(
        MessageFlags::SYSTEM | MessageFlags::MODERATION_ACTION | MessageFlags::RECENT_MESSAGE
    ));
}

#[test]
fn a_reconnect_prompt_is_clickable() {
    let message: Message<(), ()> = make_reconnect_line(
        LineTime::default(),
        "Banned.  See destiny.gg/profile",
        "Reconnect",
        None,
    );
    let prompt = message.elements.last().map(|e| e.link().kind);
    assert_eq!(prompt, Some(LinkType::Reconnect));
    assert_eq!(
        message.message_text,
        "Banned.  See destiny.gg/profile Reconnect"
    );
}

#[test]
fn moderation_names_are_split_out() {
    let text = "Bob banned by Alice.";
    let message: Message<(), ()> =
        make_moderation_line(LineTime::default(), text, "Bob", "Alice", false);
    assert_eq!(
        texts(&message),
        [
            ("Bob".to_owned(), true),
            ("banned by".to_owned(), true),
            ("Alice".to_owned(), false),
            (".".to_owned(), true),
        ]
    );
}

#[test]
fn moderation_without_the_target_in_front_is_one_text() {
    let message: Message<(), ()> =
        make_moderation_line(LineTime::default(), "gone", "Bob", "", false);
    assert_eq!(texts(&message), [("gone".to_owned(), true)]);
}
