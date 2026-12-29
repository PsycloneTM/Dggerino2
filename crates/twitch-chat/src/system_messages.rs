// SPDX-License-Identifier: MIT
//! Lines that Twitch or the application writes, not a user. Ported from
//! `src/messages/MessageBuilder.cpp` and `parseNoticeMessage` in
//! `src/providers/twitch/IrcMessageHandler.cpp`.
//!
//! Times are given twice, as Unix time and as the time of day that is shown.

use chat_model::channel::ChannelMessages;
use chat_model::color::MessageColor;
use chat_model::element::{MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::Message;
use chat_model::message_builder::MessageBuilder;
use chat_model::message_sink::{ModerationMessages, TimeoutStackStyle};
use chat_util::format_time::format_time;
use chat_util::helpers::now_ms;
use chat_util::link_parser;
use twitch_irc::IrcMessage;

/// The components that `formatTime` shows unless told otherwise.
const ALL_COMPONENTS: i32 = 4;

/// Splits like `SPACE_REGEX` without empty parts.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_ascii_whitespace() || c == '\x0b')
        .filter(|word| !word.is_empty())
}

pub(crate) fn start<Img, Set>(time: TimeOfDay, flags: MessageFlags) -> MessageBuilder<Img, Set> {
    let mut builder = MessageBuilder::new();
    builder.append(MessageElement::timestamp(
        time,
        MessageElementFlags::empty(),
    ));
    builder
        .message_mut()
        .flags
        .insert(MessageFlags::SYSTEM | flags);
    builder
}

pub(crate) fn finish<Img, Set>(
    mut builder: MessageBuilder<Img, Set>,
    text: String,
) -> Message<Img, Set> {
    let message = builder.message_mut();
    message.message_text.clone_from(&text);
    message.search_text = text;
    builder.release()
}

pub(crate) fn system_text<Img, Set>(text: &str) -> MessageElement<Img, Set> {
    MessageElement::text(
        text,
        MessageElementFlags::TEXT,
        MessageColor::System,
        FontStyle::ChatMedium,
    )
}

/// Adds `text` as an element of its own, and to the message's text.
pub(crate) fn add_text<'a, Img, Set>(
    builder: &'a mut MessageBuilder<Img, Set>,
    full_text: &mut String,
    text: &str,
) -> &'a mut MessageElement<Img, Set> {
    full_text.push_str(text);
    full_text.push(' ');
    builder.append(system_text(text))
}

/// A line of text, whose links can be clicked (`makeSystemMessage`).
pub fn system_message<Img, Set>(text: &str, time: TimeOfDay) -> Message<Img, Set> {
    let mut builder = start(time, MessageFlags::DO_NOT_TRIGGER_NOTIFICATION);
    for word in words(text) {
        match link_parser::parse(word) {
            Some(link) => builder.add_link(&link, word),
            None => {
                builder.append_or_emplace_text(
                    word,
                    MessageColor::System,
                    MessageElementFlags::TEXT,
                );
            }
        }
    }
    finish(builder, text.to_owned())
}

/// Text followed by something to click.
pub(crate) fn text_with_action<Img, Set>(
    text: &str,
    action: &str,
    link: Link,
    flags: MessageFlags,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let mut builder = start(time, flags);
    builder.append(system_text(text));
    builder
        .append(MessageElement::text(
            action,
            MessageElementFlags::TEXT,
            MessageColor::Link,
            FontStyle::ChatMedium,
        ))
        .set_link(link);
    finish(builder, format!("{text} {action}"))
}

/// Shown when the user is banned, or, unless `confirmed`, when the server ended the connection
/// to a channel (`generateBannedMessage`).
pub fn banned_message<Img, Set>(confirmed: bool, time: TimeOfDay) -> Message<Img, Set> {
    let (text, action) = if confirmed {
        (
            "You were banned from this channel!",
            "If you believe you have been unbanned, try reconnecting.",
        )
    } else {
        (
            "Your connection to this channel was unexpectedly dropped.",
            "Try reconnecting.",
        )
    };
    let link = Link::new(LinkType::Reconnect, "");
    text_with_action(text, action, link, MessageFlags::empty(), time)
}

/// Whether a `NOTICE` says that the login doesn't work any more.
pub fn is_login_expired(irc: &IrcMessage) -> bool {
    let start = irc.content().get(.."Login auth".len());
    start.is_some_and(|start| start.eq_ignore_ascii_case("Login auth"))
}

/// The line for a `NOTICE` (`parseNoticeMessage`). `time` is when it was sent, `now` when it
/// is shown.
pub fn notice_message<Img, Set>(
    irc: &IrcMessage,
    user_name: &str,
    time: TimeOfDay,
    now: TimeOfDay,
) -> Message<Img, Set> {
    let content = irc.content();
    if is_login_expired(irc) {
        return text_with_action(
            &format!("Login expired for user \"{user_name}\"!"),
            "Try adding your account again.",
            Link::new(LinkType::OpenAccountsPage, ""),
            MessageFlags::DO_NOT_TRIGGER_NOTIFICATION,
            now,
        );
    }
    if content.starts_with("You are permanently banned ") {
        return banned_message(true, now);
    }
    if irc.tags.get_or_empty("msg-id") == "msg_timedout" {
        let seconds = content.split(' ').nth(5).unwrap_or_default();
        let remaining = chat_util::format_time::format_time_str(seconds, ALL_COMPONENTS);
        let remaining = if remaining.is_empty() {
            "0s"
        } else {
            &remaining
        };
        return system_message(&format!("You are timed out for {remaining}."), time);
    }
    system_message(content, time)
}

/// The line for a timeout, or for a ban if there is no duration.
pub fn timeout_message<Img, Set>(
    user_name: &str,
    seconds: Option<&str>,
    time_ms: i64,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let flags = MessageFlags::TIMEOUT
        | MessageFlags::MODERATION_ACTION
        | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION;
    let mut builder = start(time, flags);
    let mut full_text = String::new();
    add_text(&mut builder, &mut full_text, user_name)
        .set_link(Link::new(LinkType::UserInfo, user_name));
    let text = match seconds.filter(|seconds| !seconds.is_empty()) {
        Some(seconds) => {
            let duration = seconds
                .parse()
                .map(|seconds| format_time(seconds, ALL_COMPONENTS));
            format!("has been timed out for {}.", duration.unwrap_or_default())
        }
        None => "has been permanently banned.".to_owned(),
    };
    add_text(&mut builder, &mut full_text, &text);
    let message = builder.message_mut();
    message.timeout_user = user_name.to_owned();
    message.timestamp_ms = time_ms;
    finish(builder, full_text)
}

/// The line for the last of `count` timeouts that are shown as one.
fn stacked_timeout_message<Img, Set>(
    original: &Message<Img, Set>,
    count: u32,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let text = &original.search_text;
    let (first, rest) = text.split_once(' ').unwrap_or((text, ""));
    let mut rest = rest.to_owned();
    let user_is_first = first == "You" || first == original.timeout_user;
    let (first_user, second_user) = if user_is_first {
        (&original.timeout_user, &original.login_name)
    } else {
        (&original.login_name, &original.timeout_user)
    };

    let mut builder = start(time, MessageFlags::empty());
    let mut full_text = String::new();
    add_text(&mut builder, &mut full_text, first)
        .set_link(Link::new(LinkType::UserInfo, first_user.clone()));
    let second_user = (!original.login_name.is_empty()).then_some(second_user);
    for name in second_user.into_iter().chain([&original.channel_name]) {
        let Some(position) = rest.find(name.as_str()).filter(|position| *position > 0) else {
            continue;
        };
        let mut before = rest[..position].to_owned();
        before.pop();
        add_text(&mut builder, &mut full_text, &before);
        let element = add_text(&mut builder, &mut full_text, name);
        element.set_link(Link::new(LinkType::UserInfo, name.clone()));
        rest.drain(..position + name.len());
        if rest.starts_with(' ') {
            rest.remove(0);
        } else {
            full_text.pop();
            element.set_trailing_space(false);
        }
    }
    let rest = format!("{} ({count} times)", rest.trim());
    add_text(&mut builder, &mut full_text, &rest);
    builder.message_mut().timestamp_ms = original.timestamp_ms;
    finish(builder, full_text)
}

/// The line for a cleared chat (`makeClearChatMessage`). `actor` is who cleared it, if known.
pub fn clear_chat_message<Img, Set>(
    actor: &str,
    channel_name: &str,
    count: u32,
    time_ms: i64,
    time: TimeOfDay,
) -> Message<Img, Set> {
    let flags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION
        | MessageFlags::CLEAR_CHAT
        | MessageFlags::MODERATION_ACTION;
    let mut builder = start(time, flags);
    let message = builder.message_mut();
    message.channel_name = channel_name.to_owned();
    message.count = count;
    message.timestamp_ms = time_ms;

    let mut full_text = String::new();
    if actor.is_empty() {
        let text = "Chat has been cleared by a moderator.";
        add_text(&mut builder, &mut full_text, text);
    } else {
        let system = MessageColor::System;
        builder.append(MessageElement::mention(
            actor,
            actor,
            system,
            system,
            MessageElementFlags::TEXT | MessageElementFlags::MENTION,
            FontStyle::ChatMedium,
        ));
        full_text = format!("{actor} ");
        add_text(&mut builder, &mut full_text, "cleared the chat.");
        let message = builder.message_mut();
        message.flags.insert(MessageFlags::PUB_SUB);
        message.timeout_user = actor.to_owned();
    }
    if count > 1 {
        let text = format!("({count} times)");
        full_text.push_str(&text);
        full_text.push(' ');
        builder.append_or_emplace_text(&text, MessageColor::System, MessageElementFlags::TEXT);
    }
    finish(builder, full_text)
}

/// The line that says that `original` was deleted (`makeDeletionMessageFromIRC`). Its text is
/// cut to `length_limit` (`deletedMessageLengthLimit`) if that is above 0.
pub fn deletion_message<Img, Set>(
    original: &Message<Img, Set>,
    length_limit: usize,
    now: TimeOfDay,
) -> Message<Img, Set> {
    let flags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION | MessageFlags::MODERATION_ACTION;
    let mut builder = start(now, flags);
    builder.append(system_text("A message from"));
    builder
        .append(MessageElement::text(
            &original.display_name,
            MessageElementFlags::USERNAME,
            MessageColor::System,
            FontStyle::ChatMediumBold,
        ))
        .set_link(Link::new(LinkType::UserInfo, original.login_name.clone()));
    builder.append(system_text("was deleted:"));
    let text = shorten(&original.message_text, length_limit);
    builder
        .append(MessageElement::text(
            &text,
            MessageElementFlags::TEXT,
            MessageColor::Text,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(LinkType::JumpToMessage, original.id.clone()));
    builder.message_mut().timeout_user = format!("msg:{}", original.id);
    let sender = &original.login_name;
    finish(
        builder,
        format!("A message from {sender} was deleted: {text}"),
    )
}

/// Cuts `text` to `limit` UTF-16 units, like Qt, but never within a character.
pub(crate) fn shorten(text: &str, limit: usize) -> String {
    if limit == 0 || text.encode_utf16().count() <= limit {
        return text.to_owned();
    }
    let mut length = 0;
    let kept = text.chars().take_while(|c| {
        length += c.len_utf16();
        length <= limit
    });
    kept.chain(['…']).collect()
}

/// Builds the lines for stacked timeouts and cleared chats.
pub struct Moderation<F> {
    /// `timeoutStackStyle`
    pub style: TimeoutStackStyle,
    /// The local time of day of a Unix time in milliseconds.
    pub time_of_day: F,
}

impl<F> std::fmt::Debug for Moderation<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Moderation")
            .field("style", &self.style)
            .finish_non_exhaustive()
    }
}

impl<F, Img, Set> ModerationMessages<Img, Set> for Moderation<F>
where
    F: Fn(i64) -> TimeOfDay + Send + Sync,
{
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        self.style
    }

    fn timeout_message(&self, original: &Message<Img, Set>, count: u32) -> Message<Img, Set> {
        let time = (self.time_of_day)(original.timestamp_ms);
        stacked_timeout_message(original, count, time)
    }

    fn clear_chat_message(&self, original: &Message<Img, Set>, count: u32) -> Message<Img, Set> {
        clear_chat_message(
            &original.timeout_user,
            &original.channel_name,
            count,
            original.timestamp_ms,
            (self.time_of_day)(original.timestamp_ms),
        )
    }
}

impl<F, Img, Set> ChannelMessages<Img, Set> for Moderation<F>
where
    F: Fn(i64) -> TimeOfDay + Send + Sync,
{
    fn system_message(&self, contents: &str) -> Message<Img, Set> {
        system_message(contents, (self.time_of_day)(now_ms()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Line = Message<(), ()>;

    fn texts(message: &Line) -> Vec<String> {
        let elements = message.elements.iter();
        elements.map(|e| e.link().value.clone()).collect()
    }

    #[test]
    fn notices() {
        let notice = |line: &str| -> Line {
            let irc = IrcMessage::parse(line).unwrap();
            notice_message(&irc, "me", TimeOfDay::default(), TimeOfDay::default())
        };
        let timed_out = |seconds| {
            let text = format!("You are timed out for {seconds} more seconds.");
            notice(&format!("@msg-id=msg_timedout :a NOTICE #c :{text}"))
                .message_text
                .clone()
        };
        assert_eq!(timed_out(3700), "You are timed out for 1h 1m 40s.");
        assert_eq!(timed_out(0), "You are timed out for 0s.");
        assert_eq!(
            notice(":a NOTICE * :Login authentication failed").message_text,
            "Login expired for user \"me\"! Try adding your account again."
        );
        assert_eq!(
            notice(":a NOTICE #c :You are permanently banned from talking in c.").message_text,
            "You were banned from this channel! \
             If you believe you have been unbanned, try reconnecting."
        );
    }

    #[test]
    fn stacking_a_timeout_keeps_the_links_to_users() {
        let mut original = Line::new();
        original.search_text = "mod timed out user for 1m in channel.".to_owned();
        original.login_name = "mod".to_owned();
        original.timeout_user = "user".to_owned();
        original.channel_name = "channel".to_owned();
        let stacked = stacked_timeout_message(&original, 2, TimeOfDay::default());
        assert_eq!(
            stacked.message_text,
            "mod timed out user for 1m in channel. (2 times) "
        );
        assert_eq!(texts(&stacked), ["", "mod", "", "user", "", "channel", ""]);
    }

    #[test]
    fn deleted_text_is_cut_at_a_character() {
        assert_eq!(shorten("ab😀c", 0), "ab😀c");
        assert_eq!(shorten("ab😀c", 5), "ab😀c");
        assert_eq!(shorten("ab😀c", 4), "ab😀…");
        assert_eq!(shorten("ab😀c", 3), "ab…");
    }
}
