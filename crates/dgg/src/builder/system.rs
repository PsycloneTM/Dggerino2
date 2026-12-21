// SPDX-License-Identifier: MIT
//! System, reconnect and moderation lines: `makeSystemLine`, `makeReconnectLine` and
//! `makeModerationLine` of `DggMessageBuilder.cpp`.

use chat_model::color::MessageColor;
use chat_model::element::{MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::{LinkResolver, MessageBuilder};
use chat_util::link_parser;

/// When a line happened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineTime {
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
    /// The local time of day at `timestamp_ms`.
    pub time_of_day: TimeOfDay,
}

/// A builder that starts like a system line: timestamp, system flag and platform.
pub(super) fn system_builder<Img, Set>(time: LineTime) -> MessageBuilder<Img, Set> {
    let mut builder = MessageBuilder::new();
    builder.append(MessageElement::timestamp(
        time.time_of_day,
        MessageElementFlags::empty(),
    ));
    let message = builder.message_mut();
    message.flags.insert(MessageFlags::SYSTEM);
    message.platform = MessagePlatform::Dgg;
    message.timestamp_ms = time.timestamp_ms;
    builder
}

/// Replayed from the history: shown as a recent message and not logged again.
pub(super) fn mark_backlog<Img, Set>(builder: &MessageBuilder<Img, Set>) {
    builder
        .message()
        .flags
        .insert(MessageFlags::RECENT_MESSAGE | MessageFlags::DO_NOT_LOG);
}

fn system_text<Img, Set>(text: &str) -> MessageElement<Img, Set> {
    MessageElement::text(
        text,
        MessageElementFlags::TEXT,
        MessageColor::System,
        FontStyle::ChatMedium,
    )
}

/// Sets what is searched and copied, and hands out the message.
fn finish<Img, Set>(mut builder: MessageBuilder<Img, Set>, text: String) -> Message<Img, Set> {
    let message = builder.message_mut();
    message.message_text.clone_from(&text);
    message.search_text = text;
    builder.release()
}

/// A system line. `moderation` marks it as a moderation action (mutes, bans, sub-only mode).
#[must_use]
pub fn make_system_line<Img, Set>(
    time: LineTime,
    text: &str,
    backlog: bool,
    moderation: bool,
) -> Message<Img, Set> {
    let mut builder = system_builder(time);
    if backlog {
        mark_backlog(&builder);
    }
    if moderation {
        builder
            .message()
            .flags
            .insert(MessageFlags::MODERATION_ACTION);
    }
    builder.append(system_text(text));
    finish(builder, text.to_owned())
}

/// A system line that ends in a clickable `prompt` which reconnects the chat. Links inside `text`
/// stay clickable.
#[must_use]
pub fn make_reconnect_line<Img, Set>(
    time: LineTime,
    text: &str,
    prompt: &str,
    link_resolver: Option<LinkResolver>,
) -> Message<Img, Set> {
    let mut builder = system_builder(time);
    if let Some(resolver) = link_resolver {
        builder = builder.with_link_resolver(resolver);
    }
    for word in text.split(' ').filter(|word| !word.is_empty()) {
        if let Some(parsed) = link_parser::parse(word) {
            builder.add_link(&parsed, word);
        } else {
            builder.append(system_text(word));
        }
    }
    builder
        .append(MessageElement::text(
            prompt,
            MessageElementFlags::TEXT,
            MessageColor::Link,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(LinkType::Reconnect, ""));
    finish(builder, format!("{text} {prompt}"))
}

/// A name in a moderation line: looks like the rest of it, but a click opens the user card.
fn name<'a, Img, Set>(
    builder: &'a mut MessageBuilder<Img, Set>,
    nick: &str,
) -> &'a mut MessageElement<Img, Set> {
    let element = builder.append(system_text(nick));
    element.set_link(Link::new(LinkType::UserInfo, nick));
    element
}

fn words<Img, Set>(builder: &mut MessageBuilder<Img, Set>, text: &str) {
    let trimmed = text.trim();
    if !trimmed.is_empty() {
        builder.append(system_text(trimmed));
    }
}

/// A `MUTE`, `UNMUTE`, `BAN` or `UNBAN` line. `text` is what
/// [`crate::message::moderation_text`] made of the event, "`<target> <words>[ by <moderator>]
/// [<words>]`"; the target and the moderator (empty for none) are clickable.
#[must_use]
pub fn make_moderation_line<Img, Set>(
    time: LineTime,
    text: &str,
    target: &str,
    moderator: &str,
    backlog: bool,
) -> Message<Img, Set> {
    let mut builder = system_builder(time);
    if backlog {
        mark_backlog(&builder);
    }
    builder
        .message()
        .flags
        .insert(MessageFlags::MODERATION_ACTION);

    match text.strip_prefix(target) {
        Some(rest) if !target.is_empty() => {
            name(&mut builder, target);
            let by = (!moderator.is_empty())
                .then(|| format!(" by {moderator}"))
                .and_then(|marker| rest.split_once(&marker));
            if let Some((before, after)) = by {
                words(&mut builder, &format!("{before} by"));
                let element = name(&mut builder, moderator);
                // punctuation sits right behind the name
                if !after.is_empty() && !after.starts_with(' ') {
                    element.trailing_space = false;
                }
                words(&mut builder, after);
            } else {
                words(&mut builder, rest);
            }
        }
        _ => words(&mut builder, text),
    }
    finish(builder, text.to_owned())
}
