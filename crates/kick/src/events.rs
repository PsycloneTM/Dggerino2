// SPDX-License-Identifier: MIT
//! The lines of everything but chat and bans: subscriptions, gifts, rewards, hosts, pins, deleted
//! messages and the chat's modes (`KickMessageBuilder.cpp`, `KickChatServer.cpp`).

use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::MessageBuilder;
use chat_util::format_time::format_time_secs;
use chat_util::helpers::grouped;
use serde_json::Value;

use crate::api::{ChannelInfo, RoomModes};
use crate::builder::{KickHost, append_content};

/// How much of a deleted or pinned message is repeated (`deletedMessageLengthLimit`).
const QUOTE_LENGTH: usize = 50;

/// `one`, with an s unless `count` is 1.
fn plural(count: u64, one: &str) -> String {
    let end = if count == 1 { "" } else { "s" };
    format!("{one}{end}")
}

fn shortened(text: &str) -> String {
    match text.char_indices().nth(QUOTE_LENGTH) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// The text of `value` on one line.
fn simplified(value: &Value) -> String {
    let text = value.as_str().unwrap_or_default();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A line as it is put together.
struct Writer<'a, Img, Set> {
    builder: MessageBuilder<Img, Set>,
    host: &'a dyn KickHost<Img, Set>,
    text: String,
    color: MessageColor,
}

impl<'a, Img, Set> Writer<'a, Img, Set> {
    fn new(
        flags: MessageFlags,
        channel: &ChannelInfo,
        now_ms: i64,
        host: &'a dyn KickHost<Img, Set>,
    ) -> Self {
        let mut builder = MessageBuilder::new();
        builder.append(MessageElement::timestamp(
            host.time_of_day(now_ms),
            MessageElementFlags::empty(),
        ));
        let message = builder.message_mut();
        message.platform = MessagePlatform::Kick;
        message.channel_name.clone_from(&channel.slug);
        message.timestamp_ms = now_ms;
        message.flags.insert(flags);
        let system = flags.contains(MessageFlags::SYSTEM);
        Self {
            builder,
            host,
            text: String::new(),
            color: if system {
                MessageColor::System
            } else {
                MessageColor::Text
            },
        }
    }

    fn noted(&mut self, text: &str) {
        if !self.text.is_empty() {
            self.text.push(' ');
        }
        self.text.push_str(text);
    }

    fn say(&mut self, text: &str) -> &mut Self {
        self.noted(text);
        self.builder.append(MessageElement::text(
            text,
            MessageElementFlags::TEXT,
            self.color,
            FontStyle::ChatMedium,
        ));
        self
    }

    fn bold(&mut self, text: &str) -> &mut Self {
        self.noted(text);
        self.builder.append(MessageElement::text(
            text,
            MessageElementFlags::TEXT,
            MessageColor::Text,
            FontStyle::ChatMediumBold,
        ));
        self
    }

    fn user(&mut self, name: &str) -> &mut Self {
        self.noted(name);
        let color = self.host.user_color(name);
        self.builder
            .append(MessageElement::mention_with_optional_color(
                name,
                name,
                MessageColor::System,
                color,
            ));
        self
    }

    /// Closes up to what was said last.
    fn mark(&mut self, mark: &str) -> &mut Self {
        if let Some(last) = self.builder.message_mut().elements.last_mut() {
            last.set_trailing_space(false);
        }
        self.text.push_str(mark);
        self.builder.append(MessageElement::text(
            mark,
            MessageElementFlags::TEXT,
            self.color,
            FontStyle::ChatMedium,
        ));
        self
    }

    /// What `name` wrote along with it. Returns the text.
    fn quote(&mut self, name: &str, content: &str) -> String {
        let color = self.host.user_color(name);
        self.builder
            .append(MessageElement::text(
                &format!("{name}:"),
                MessageElementFlags::USERNAME,
                color.map_or(MessageColor::Text, MessageColor::Custom),
                FontStyle::ChatMediumBold,
            ))
            .set_link(Link::new(LinkType::UserInfo, name));
        append_content(&mut self.builder, content, self.host)
    }

    fn done(mut self, login: &str) -> Message<Img, Set> {
        let message = self.builder.message_mut();
        message.login_name = login.to_lowercase();
        if message.search_text.is_empty() {
            message.search_text.clone_from(&self.text);
        }
        message.message_text = self.text;
        self.builder.release()
    }
}

/// `Somebody redeemed Hydrate`, or `Redeemed Hydrate` above what they wrote.
fn bought<Img, Set>(
    mut line: Writer<'_, Img, Set>,
    verb: [&str; 2],
    name: &str,
    what: &str,
    amount: Option<&str>,
    input: &str,
) -> Message<Img, Set> {
    if input.is_empty() {
        line.user(name).say(verb[0]).bold(what);
    } else {
        line.say(verb[1]).bold(what);
    }
    if let Some(amount) = amount {
        line.say(amount);
    }
    if !input.is_empty() {
        line.builder.append(MessageElement::linebreak(
            MessageElementFlags::CHANNEL_POINT_REWARD,
        ));
        let written = line.quote(name, input);
        line.builder.message_mut().search_text = format!("{} {name}: {written}", line.text);
    }
    line.done(name)
}

/// The lines that the event `name` puts into the chat. `None` if it is not one of this module's.
#[must_use]
pub fn event_lines<Img, Set>(
    name: &str,
    data: &Value,
    channel: &ChannelInfo,
    now_ms: i64,
    host: &dyn KickHost<Img, Set>,
) -> Option<Vec<Message<Img, Set>>> {
    let line = |flags| Writer::new(flags, channel, now_ms, host);
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let system = MessageFlags::SYSTEM;
    Some(match name {
        "UserUnbannedEvent" => {
            let user = text(&data["user"]["username"]);
            let moderator = text(&data["unbanned_by"]["username"]);
            let banned = data["permanent"].as_bool().unwrap_or(false);
            let what = if banned { "unbanned" } else { "untimed out" };
            let mut line = line(
                system
                    | MessageFlags::PUB_SUB
                    | MessageFlags::UNTIMEOUT
                    | MessageFlags::MODERATION_ACTION,
            );
            if moderator.is_empty() {
                line.user(&user).say(&format!("was {what}"));
            } else {
                line.user(&moderator).say(what).user(&user);
            }
            line.mark(".");
            line.builder.message_mut().timeout_user = user.to_lowercase();
            vec![line.done(&moderator)]
        }
        "SubscriptionEvent" => {
            let user = text(&data["username"]);
            let months = data["months"].as_u64().unwrap_or_default();
            let mut lines = Vec::new();
            let message = simplified(&data["custom_message"]);
            if !message.is_empty() {
                let mut line = line(MessageFlags::SUBSCRIPTION);
                line.text = line.quote(&user, &message);
                line.builder.message_mut().search_text = format!("{user}: {}", line.text);
                lines.push(line.done(&user));
            }
            let mut line = line(system | MessageFlags::SUBSCRIPTION);
            let what = format!("subscribed for {months} {}.", plural(months, "month"));
            line.user(&user).say(&what);
            lines.push(line.done(&user));
            lines
        }
        "GiftedSubscriptionsEvent" => {
            let gifter = text(&data["gifter_username"]);
            let total = data["gifter_total"].as_u64().unwrap_or_default();
            let gifted = data["gifted_usernames"].as_array();
            let gifted: Vec<&str> = gifted
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let count = gifted.len();
            if count == 0 {
                return Some(Vec::new());
            }
            let mut line = line(system | MessageFlags::SUBSCRIPTION);
            let subscriptions = plural(count as u64, "subscription");
            line.user(&gifter)
                .say(&format!("gifted {count} {subscriptions} to"));
            for (index, user) in gifted.iter().enumerate() {
                match index {
                    0 => {}
                    1 if count == 2 => {
                        line.say("and");
                    }
                    _ if index + 1 == count => {
                        line.mark(", and");
                    }
                    _ => {
                        line.mark(",");
                    }
                }
                line.user(user);
            }
            let subs = plural(total, "sub");
            line.mark(&format!(". They gifted {total} {subs} in total."));
            vec![line.done(&gifter)]
        }
        "RewardRedeemedEvent" => {
            let user = text(&data["username"]);
            let reward = text(&data["reward_title"]);
            let input = simplified(&data["user_input"]);
            let line = line(MessageFlags::REDEEMED_CHANNEL_POINT_REWARD);
            let verb = ["redeemed", "Redeemed"];
            vec![bought(line, verb, &user, &reward, None, &input)]
        }
        "KicksGifted" => {
            let user = text(&data["sender"]["username"]);
            let gift = text(&data["gift"]["name"]);
            let amount = data["gift"]["amount"].as_u64().unwrap_or_default();
            let amount = format!("({} {})", grouped(amount), plural(amount, "Kick"));
            let input = simplified(&data["message"]);
            let line = line(MessageFlags::REDEEMED_CHANNEL_POINT_REWARD);
            let verb = ["gifted", "Gifted"];
            vec![bought(line, verb, &user, &gift, Some(&amount), &input)]
        }
        "StreamHostEvent" => {
            let user = text(&data["host_username"]);
            let viewers = data["number_viewers"].as_u64().unwrap_or_default();
            let mut line = line(system);
            let what = format!(
                "hosted the stream with {viewers} {}.",
                plural(viewers, "viewer")
            );
            line.user(&user).say(&what);
            vec![line.done(&user)]
        }
        "PinnedMessageCreatedEvent" => {
            let by = text(&data["pinnedBy"]["username"]);
            let pinned = &data["message"];
            let known = pinned["id"].as_str().and_then(|id| host.said(id));
            let quote = match known {
                Some(said) => said.text,
                None => {
                    let content = [&pinned["text"], &pinned["content"]];
                    let content = content.into_iter().find(|value| value.is_string());
                    simplified(content.unwrap_or(&Value::Null))
                }
            };
            let mut line = line(system);
            line.user(&by).say("pinned");
            line.color = MessageColor::Text;
            line.say(&shortened(&quote));
            vec![line.done(&by)]
        }
        "PinnedMessageDeletedEvent" => {
            let mut line = line(system);
            line.say("The pinned message was unpinned.");
            vec![line.done("")]
        }
        "MessageDeletedEvent" => {
            // one from before the chat was opened says nothing
            let id = data["message"]["id"].as_str().unwrap_or_default();
            let Some(said) = host.said(id) else {
                return Some(Vec::new());
            };
            let mut line = line(
                system
                    | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION
                    | MessageFlags::MODERATION_ACTION,
            );
            line.say("A message from")
                .user(&said.name)
                .say("was deleted:");
            line.color = MessageColor::Text;
            line.say(&shortened(&said.text));
            line.builder.message_mut().timeout_user = format!("msg:{id}");
            vec![line.done("")]
        }
        // looked at by those who keep the modes
        "ChatroomUpdatedEvent" => {
            let (old, new) = (&channel.modes, RoomModes::from_event(data));
            let changes = [
                ("Subscribers", old.subscribers, new.subscribers, None),
                ("Emote-only", old.emotes, new.emotes, None),
                ("Slow", old.slow_secs.is_some(), new.slow_secs.is_some(), {
                    (old.slow_secs != new.slow_secs).then_some(new.slow_secs)
                }),
                (
                    "Followers-only",
                    old.followers_secs.is_some(),
                    new.followers_secs.is_some(),
                    (old.followers_secs != new.followers_secs).then_some(new.followers_secs),
                ),
            ];
            changes
                .into_iter()
                // a mode with a length may stay on with another length
                .filter(|(_, was, is, length)| was != is || length.is_some())
                .map(|(mode, _, is, length)| {
                    let mut line = line(system | MessageFlags::MODERATION_ACTION);
                    line.say(mode).say("mode");
                    if let Some(secs) = length.flatten().filter(|&secs| secs > 0) {
                        line.say(&format!("({})", format_time_secs(secs, 4)));
                    }
                    line.say("has been")
                        .say(if is { "enabled." } else { "disabled." });
                    line.done("")
                })
                .collect()
        }
        _ => return None,
    })
}
