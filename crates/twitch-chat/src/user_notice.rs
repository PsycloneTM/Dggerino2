// SPDX-License-Identifier: MIT
//! Subscriptions, raids, announcements and other events (`USERNOTICE`). Ported from
//! `parseUserNoticeMessageInto` in `src/providers/twitch/IrcMessageHandler.cpp`, and from
//! `makeSubgiftMessage` and `makeSystemMessageWithUser` in `src/messages/MessageBuilder.cpp`.

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message_builder::MessageBuilder;
use chat_util::irc_helpers::parse_tag_string;
use twitch_irc::{IrcMessage, Tags, parse_badge_tag};

use crate::message_builder::{
    BuiltMessage, MessageChannel, MessageSettings, TwitchMessageHost, highlight, is_ignored,
    message_time_ms, message_type, type_flags,
};
use crate::system_messages::words;
use crate::user_color::{parse_color, user_color};

const ANONYMOUS_GIFTER_ID: &str = "274598607";

/// What a `USERNOTICE` shows.
#[derive(Debug)]
pub struct UserNotice<Img, Set> {
    /// Whether the line goes through [`crate::message_builder::make_notice_message`], which
    /// comes first.
    pub has_chat_message: bool,
    /// What happened, if the chat message doesn't say it.
    pub event: Option<BuiltMessage<Img, Set>>,
    /// Whether the event is listed in mentions if a highlight wants that.
    pub event_can_be_mention: bool,
}

/// Reads a `USERNOTICE`. `None` if nothing is shown.
pub fn read_user_notice<Img, Set>(
    irc: &IrcMessage,
    channel: &MessageChannel<'_>,
    settings: &MessageSettings,
    host: &dyn TwitchMessageHost<Img, Set>,
    now_ms: i64,
) -> Option<UserNotice<Img, Set>> {
    let tags = &irc.tags;
    let (kind, is_mirrored) = message_type(tags);
    let is_mirrored = is_mirrored
        || matches!((tags.get("room-id"), tags.get("source-room-id")), (Some(a), Some(b)) if a != b);
    // Payments to other channels would confuse broadcasters.
    if is_mirrored && kind != "announcement" {
        return None;
    }
    let content = irc.param(1);
    if is_ignored(
        tags.get_or_empty("user-id"),
        content,
        channel,
        settings,
        host,
    ) {
        return None;
    }

    let event = |text: &str, names: &[Name<'_>], flags, highlighted_text: &str| {
        let line = EventLine {
            tags,
            channel,
            host,
        };
        Some(line.build(text, names, flags, highlighted_text, now_ms))
    };
    if kind == "subgift" {
        let text = gift_text(tags);
        let names = [
            Name::sender(tags, tags.get_or_empty("display-name")),
            Name::recipient(tags),
        ];
        return Some(UserNotice {
            has_chat_message: false,
            event: event(&text, &names, MessageFlags::empty(), ""),
            event_can_be_mention: true,
        });
    }

    let has_chat_message = match kind {
        "sub" | "resub" | "viewermilestone" => true,
        "bitsbadgetier" | "ritual" | "announcement" | "modiversary" | "socialsharingbadge" => {
            !content.is_empty()
        }
        _ => false,
    };
    let is_said_by_chat_message =
        matches!(kind, "sub" | "resub" | "viewermilestone" | "announcement");
    let system_text = tags.get("system-msg").filter(|_| !is_said_by_chat_message);
    let event = system_text.and_then(|text| {
        let display_name = tags.get_or_empty(if kind == "raid" {
            "msg-param-displayName"
        } else {
            "display-name"
        });
        let sender = Name::sender(tags, display_name);
        let text = parse_tag_string(&event_text(tags, kind, text, &sender));
        let flags = MessageFlags::DO_NOT_TRIGGER_NOTIFICATION;
        event(&text, &[sender], flags, &text)
    });
    Some(UserNotice {
        has_chat_message,
        event,
        event_can_be_mention: false,
    })
}

fn number(tags: &Tags, key: &str) -> i32 {
    tags.get_or_empty(key).parse().unwrap_or_default()
}

fn event_text(tags: &Tags, kind: &str, text: &str, sender: &Name<'_>) -> String {
    let name = tags.get_or_empty("display-name");
    match kind {
        "bitsbadgetier" => {
            let thousands = number(tags, "msg-param-threshold") / 1000;
            format!("{name} just earned a new {thousands}K Bits badge!")
        }
        "socialsharingbadge" => {
            let level = number(tags, "msg-param-current-badge-level");
            format!("{name} earned a Level {level} Social Media Badge!")
        }
        // Twitch leaves out the name, maybe by mistake.
        "modiversary" if !text.starts_with(sender.login) && !text.starts_with(sender.shown) => {
            format!("{} {text}", sender.shown)
        }
        _ => text.to_owned(),
    }
}

fn gift_text(tags: &Tags) -> String {
    let months = number(tags, "msg-param-gift-months");
    if months <= 1 {
        return parse_tag_string(tags.get_or_empty("system-msg"));
    }
    let tier = tags.get_or_empty("msg-param-sub-plan").chars().next();
    let tier = tier.unwrap_or('1');
    let name = if tags.get_or_empty("user-id") == ANONYMOUS_GIFTER_ID {
        "An anonymous user"
    } else {
        tags.get_or_empty("display-name")
    };
    let recipient = tags.get_or_empty("msg-param-recipient-display-name");
    let mut text = format!("{name} gifted {months} months of a Tier {tier} sub to {recipient}!");
    let total = number(tags, "msg-param-sender-count");
    if total > months {
        text += &format!(" They've gifted {total} months in the channel.");
    }
    text
}

/// A user whose name becomes a mention.
struct Name<'a> {
    /// The login name.
    login: &'a str,
    /// The name in the text.
    shown: &'a str,
    user_id: &'a str,
    color: Option<Rgba>,
    /// Whether the name is only looked for with a `!` after it.
    before_exclamation: bool,
}

impl<'a> Name<'a> {
    fn sender(tags: &'a Tags, display_name: &'a str) -> Self {
        let login = tags.get_or_empty("login");
        Self {
            login,
            shown: if display_name.is_empty() {
                login
            } else {
                display_name
            },
            user_id: tags.get_or_empty("user-id"),
            color: parse_color(tags.get_or_empty("color")),
            before_exclamation: false,
        }
    }

    fn recipient(tags: &'a Tags) -> Self {
        let first_of = |keys: [&str; 2]| {
            let mut values = keys.into_iter().map(|key| tags.get_or_empty(key));
            values.find(|value| !value.is_empty()).unwrap_or_default()
        };
        let login = first_of(["msg-param-recipient-user-name", "msg-param-recipient-name"]);
        let shown = tags.get_or_empty("msg-param-recipient-display-name");
        Self {
            login,
            shown: if shown.is_empty() { login } else { shown },
            user_id: tags.get_or_empty("msg-param-recipient-id"),
            color: None,
            before_exclamation: true,
        }
    }
}

struct EventLine<'a, Img, Set> {
    tags: &'a Tags,
    channel: &'a MessageChannel<'a>,
    host: &'a dyn TwitchMessageHost<Img, Set>,
}

impl<Img, Set> EventLine<'_, Img, Set> {
    fn build(
        &self,
        text: &str,
        names: &[Name<'_>],
        flags: MessageFlags,
        highlighted_text: &str,
        now_ms: i64,
    ) -> BuiltMessage<Img, Set> {
        let mut builder = MessageBuilder::new();
        builder.append(MessageElement::timestamp(
            self.host.time_of_day(message_time_ms(self.tags, now_ms)),
            MessageElementFlags::empty(),
        ));
        for word in words(text) {
            let bare_word = word.strip_suffix('!');
            let name = names.iter().find(|name| {
                let word = if name.before_exclamation {
                    bare_word
                } else {
                    Some(word)
                };
                word == Some(name.shown)
            });
            let Some(name) = name else {
                builder.append_or_emplace_text(
                    word,
                    MessageColor::System,
                    MessageElementFlags::TEXT,
                );
                continue;
            };
            let color = user_color(
                self.host.custom_user_color(name.user_id),
                name.color,
                self.channel.chatters,
                name.login,
            );
            builder
                .append(MessageElement::mention_with_optional_color(
                    name.shown,
                    name.login,
                    MessageColor::System,
                    color,
                ))
                .set_trailing_space(!name.before_exclamation);
            if name.before_exclamation {
                builder.append(MessageElement::text(
                    "!",
                    MessageElementFlags::TEXT,
                    MessageColor::System,
                    FontStyle::ChatMedium,
                ));
            }
        }

        let message = builder.message_mut();
        message
            .flags
            .insert(MessageFlags::SYSTEM | flags | type_flags(self.tags));
        text.clone_into(&mut message.message_text);
        text.clone_into(&mut message.search_text);
        let badges = parse_badge_tag(self.tags, "badges");
        let alert = highlight(
            message,
            &badges,
            highlighted_text,
            self.tags,
            self.channel,
            self.host.highlights(),
            false,
        );
        BuiltMessage {
            message: builder.release(),
            alert,
        }
    }
}
