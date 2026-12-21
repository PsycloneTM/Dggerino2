// SPDX-License-Identifier: MIT
//! A chat message as one line of text.

use chat_model::element::{ElementKind, MessageElement};
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::message::Message;

/// Server text must not be able to drive the terminal.
pub(crate) fn clean(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

/// What an element says. `None` for what only a picture shows (badges, images).
fn element_text(element: &MessageElement<(), ()>) -> Option<String> {
    match &element.kind {
        ElementKind::Text(data) | ElementKind::SingleLineText(data) => Some(data.words.join(" ")),
        ElementKind::Mention { text, .. } => Some(text.words.join(" ")),
        ElementKind::Link { original, .. } => Some(original.join(" ")),
        ElementKind::Emote { emote, .. } => Some(emote.name.to_string()),
        ElementKind::LayeredEmote { emotes, .. } => Some(
            emotes
                .iter()
                .map(|layer| layer.ptr.name.to_string())
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// `HH:MM` and the message, like the chat shows it. History has a `|` after the time.
#[must_use]
pub fn render(message: &Message<(), ()>) -> String {
    let mut time = String::from("     ");
    let mut text = String::new();
    let mut space = false;
    for element in &message.elements {
        if let ElementKind::Timestamp { time: at } = &element.kind {
            time = format!("{:02}:{:02}", at.hour, at.minute);
            continue;
        }
        // only shown where several channels are mixed
        if element.flags.contains(MessageElementFlags::CHANNEL_NAME) {
            continue;
        }
        let Some(words) = element_text(element) else {
            continue;
        };
        if space {
            text.push(' ');
        }
        text.push_str(&words);
        space = element.trailing_space;
    }
    let mark = if message.flags.contains(MessageFlags::RECENT_MESSAGE) {
        '|'
    } else {
        ' '
    };
    format!("{time}{mark}{}", clean(&text))
}
