// SPDX-License-Identifier: MIT
//! Chat and ban lines: `KickMessageBuilder.cpp`.

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::EmotePtr;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};
use chat_model::message::{Message, MessagePlatform};
use chat_model::message_builder::MessageBuilder;
use chat_util::format_time::format_time_secs;
use serde::Deserialize;
use serde_json::Value;

use crate::api::ChannelInfo;
use crate::time::parse_iso8601_ms;

/// What the link to a Kick channel begins with, to tell it from one of Twitch.
pub const LINK_PREFIX: &str = ":kick:";

/// A message that was shown before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    /// Who wrote it.
    pub name: String,
    /// Its text.
    pub text: String,
}

/// A piece of a word without Kick's own emotes.
#[derive(Debug, Clone)]
pub enum Piece<'a, Set> {
    /// Plain text.
    Text(&'a str),
    /// An emoji with an image.
    Emoji(EmotePtr<Set>),
}

/// What the builder needs from the application.
pub trait KickHost<Img, Set> {
    /// The local time of day at `timestamp_ms`.
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay;

    /// The emote with this id (`KickEmotes::emoteForID`).
    fn emote(&self, id: &str, name: &str) -> EmotePtr<Set>;

    /// The emote of FrankerFaceZ, BetterTTV or 7TV that `word` stands for (`lookupEmote`).
    fn other_emote(&self, _word: &str) -> Option<EmotePtr<Set>> {
        None
    }

    /// Whether emotes without a width go on top of the one before them.
    fn layers_emotes(&self) -> bool {
        true
    }

    /// Takes the emoji out of `text` (`Emojis::parse`).
    fn split_emoji<'a>(&self, text: &'a str) -> Vec<Piece<'a, Set>> {
        vec![Piece::Text(text)]
    }

    /// The badge with this image and name.
    fn badge(&self, url: &str, title: &str) -> EmotePtr<Set>;
    /// The badge bundled as `kick/badges/{file}-18.webp` and `-36.webp`.
    fn site_badge(&self, file: &str, title: &str) -> EmotePtr<Set>;

    /// The colour of this user, if they have written something.
    fn user_color(&self, _name: &str) -> Option<Rgba> {
        None
    }

    /// The message with this id, if it is still there.
    fn said(&self, _id: &str) -> Option<Said> {
        None
    }
}

#[derive(Deserialize)]
struct ChatEvent {
    id: String,
    #[serde(default)]
    content: String,
    created_at: String,
    #[serde(rename = "type", default)]
    kind: String,
    sender: Sender,
    #[serde(default)]
    metadata: Value,
}

#[derive(Deserialize)]
struct Sender {
    id: u64,
    username: String,
    #[serde(default)]
    identity: Identity,
}

#[derive(Deserialize, Default)]
struct Identity {
    #[serde(default)]
    color: String,
    #[serde(default)]
    badges: Vec<Badge>,
    #[serde(default)]
    badges_v2: Vec<BadgeV2>,
}

#[derive(Deserialize)]
struct Badge {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    count: Option<u64>,
    #[serde(default)]
    sort_order: u64,
}

#[derive(Deserialize)]
struct BadgeV2 {
    #[serde(default)]
    name: String,
    #[serde(default)]
    image_url: String,
    #[serde(default)]
    selected: bool,
}

/// `#RRGGBB`.
fn parse_color(text: &str) -> Option<Rgba> {
    let hex = text.strip_prefix('#').filter(|hex| hex.len() == 6)?;
    let value = u32::from_str_radix(hex, 16).ok()?;
    let [_, r, g, b] = value.to_be_bytes();
    Some(Rgba::new(r, g, b, 0xff))
}

/// One piece of a word: text, or an emote written `[emote:{id}:{name}]`.
#[derive(Debug, PartialEq, Eq)]
enum Part<'a> {
    Text(&'a str),
    Emote { id: &'a str, name: &'a str },
}

/// Splits a word, as emotes may touch each other and the text around them.
fn parts(mut word: &str) -> Vec<Part<'_>> {
    const PREFIX: &str = "[emote:";
    let mut parts = Vec::new();
    while !word.is_empty() {
        let found = word.find(PREFIX).and_then(|start| {
            let after = &word[start + PREFIX.len()..];
            let (id, after) = after.split_once(':')?;
            let (name, rest) = after.split_once(']')?;
            let numeric = !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit());
            numeric.then_some((start, id, name, rest))
        });
        let Some((start, id, name, rest)) = found else {
            parts.push(Part::Text(word));
            break;
        };
        if start > 0 {
            parts.push(Part::Text(&word[..start]));
        }
        parts.push(Part::Emote { id, name });
        word = rest;
    }
    parts
}

/// The words of `content`, emotes as images. Returns the text with emotes as their names.
pub(crate) fn append_content<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    content: &str,
    host: &dyn KickHost<Img, Set>,
) -> String {
    let mut text: Vec<&str> = Vec::new();
    for word in content.split_whitespace() {
        for part in parts(word) {
            match part {
                Part::Text(piece) => {
                    for piece in host.split_emoji(piece) {
                        match piece {
                            Piece::Text(word) => match host.other_emote(word) {
                                Some(emote) => builder.append_emote(emote, host.layers_emotes()),
                                None => builder.add_word_from_user_message(word),
                            },
                            Piece::Emoji(emoji) => {
                                let color = builder.text_color();
                                builder.append(MessageElement::emote(
                                    emoji,
                                    MessageElementFlags::EMOJI_ALL,
                                    color,
                                ));
                            }
                        }
                    }
                    text.push(piece);
                }
                Part::Emote { id, name } => {
                    let color = builder.text_color();
                    builder.append(MessageElement::emote(
                        host.emote(id, name),
                        MessageElementFlags::EMOTE,
                        color,
                    ));
                    text.push(name);
                }
            }
        }
    }
    text.join(" ")
}

/// The badges the user chose to show, then the older kind the site lists by type.
fn append_badges<Img, Set>(
    builder: &mut MessageBuilder<Img, Set>,
    identity: &Identity,
    channel: &ChannelInfo,
    host: &dyn KickHost<Img, Set>,
) {
    let chosen = identity
        .badges_v2
        .iter()
        .filter(|badge| badge.selected && !badge.image_url.is_empty());
    for badge in chosen {
        builder.append(MessageElement::badge(
            host.badge(&badge.image_url, &badge.name),
            MessageElementFlags::BADGE_VANITY,
            BadgeVariant::Plain,
        ));
    }
    let mut listed: Vec<&Badge> = identity.badges.iter().collect();
    listed.sort_by_key(|badge| badge.sort_order);
    for badge in listed {
        let count = badge.count.unwrap_or(1);
        // the channel's own image for a subscriber, if it has one
        let own = (badge.kind == "subscriber")
            .then(|| channel.subscriber_badge(count))
            .flatten();
        let (emote, flags) = if let Some(image) = own {
            let emote = host.badge(&image.url, &badge.text);
            (emote, MessageElementFlags::BADGE_SUBSCRIPTION)
        } else if let Some(step) = gift_step(&badge.kind, count) {
            let plural = if count == 1 { "" } else { "s" };
            let title = format!("Gifted {count} sub{plural}");
            let emote = host.site_badge(&format!("gift-{step}"), &title);
            (emote, MessageElementFlags::BADGE_VANITY)
        } else if let Some((title, flags)) = site_badge(&badge.kind) {
            (host.site_badge(&badge.kind, title), flags)
        } else {
            continue;
        };
        builder.append(MessageElement::badge(emote, flags, BadgeVariant::Plain));
    }
}

/// The numbers of gifted subscriptions that have a badge of their own.
const GIFT_STEPS: [u64; 28] = [
    1, 5, 10, 25, 50, 100, 150, 200, 250, 300, 350, 400, 450, 500, 550, 600, 650, 700, 750, 800,
    850, 900, 950, 1000, 2000, 3000, 4000, 5000,
];

/// The badge for `count` gifted subscriptions, if `kind` is about them.
fn gift_step(kind: &str, count: u64) -> Option<u64> {
    (kind == "sub_gifter")
        .then(|| GIFT_STEPS.iter().rev().find(|&&step| step <= count))
        .flatten()
        .copied()
}

/// The site's own badges (`KickBadges::lookup`).
fn site_badge(kind: &str) -> Option<(&'static str, MessageElementFlags)> {
    use MessageElementFlags as Flags;
    Some(match kind {
        "bot" => ("Bot", Flags::BADGE_VANITY),
        "broadcaster" => ("Broadcaster", Flags::BADGE_CHANNEL_AUTHORITY),
        "founder" => ("Founder", Flags::BADGE_SUBSCRIPTION),
        "moderator" => ("Moderator", Flags::BADGE_CHANNEL_AUTHORITY),
        "og" => ("OG", Flags::BADGE_VANITY),
        "sidekick" => ("Sidekick", Flags::BADGE_VANITY),
        "staff" => ("Staff", Flags::BADGE_GLOBAL_AUTHORITY),
        "sub_gifter" => ("Sub Gifter", Flags::BADGE_VANITY),
        "subscriber" => ("Subscriber", Flags::BADGE_SUBSCRIPTION),
        "trainwreckstv" => ("TrainwrecksTV", Flags::BADGE_VANITY),
        "verified" => ("Verified", Flags::BADGE_VANITY),
        "vip" => ("VIP", Flags::BADGE_CHANNEL_AUTHORITY),
        _ => return None,
    })
}

/// The line above a reply that says what it answers.
fn append_reply<Img, Set>(builder: &mut MessageBuilder<Img, Set>, metadata: &Value) {
    let sender = metadata["original_sender"]["username"].as_str();
    let Some(sender) = sender else { return };
    let content = metadata["original_message"]["content"]
        .as_str()
        .unwrap_or_default();
    // the quote is one line of text, so emotes are written out
    let quote: Vec<&str> = content
        .split_whitespace()
        .flat_map(parts)
        .map(|part| match part {
            Part::Text(text) => text,
            Part::Emote { name, .. } => name,
        })
        .collect();
    builder
        .message_mut()
        .flags
        .insert(MessageFlags::REPLY_MESSAGE);
    builder.append(MessageElement::reply_curve());
    builder.append(MessageElement::text(
        "Replying to",
        MessageElementFlags::REPLIED_MESSAGE,
        MessageColor::System,
        FontStyle::ChatMediumSmall,
    ));
    builder
        .append(MessageElement::text(
            &format!("@{sender}:"),
            MessageElementFlags::REPLIED_MESSAGE,
            MessageColor::Text,
            FontStyle::ChatMediumSmall,
        ))
        .set_link(Link::new(LinkType::UserInfo, sender));
    builder.append(MessageElement::single_line_text(
        &quote.join(" "),
        MessageElementFlags::REPLIED_MESSAGE | MessageElementFlags::TEXT,
        MessageColor::Text,
        FontStyle::ChatMediumSmall,
    ));
}

/// The line of a `ChatMessageEvent`, or `None` if `data` is not one.
#[must_use]
pub fn chat_message<Img, Set>(
    data: &Value,
    channel: &ChannelInfo,
    host: &dyn KickHost<Img, Set>,
) -> Option<Message<Img, Set>> {
    let event = ChatEvent::deserialize(data).ok()?;
    let timestamp_ms = parse_iso8601_ms(&event.created_at)?;
    let name = event.sender.username.as_str();
    let color = parse_color(&event.sender.identity.color);

    let mut builder = MessageBuilder::new();
    let message = builder.message_mut();
    message.platform = MessagePlatform::Kick;
    message.channel_name.clone_from(&channel.slug);
    message.id.clone_from(&event.id);
    message.timestamp_ms = timestamp_ms;
    name.clone_into(&mut message.display_name);
    message.login_name = name.to_lowercase();
    message.user_id = event.sender.id.to_string();
    message.username_color = color;

    if event.kind == "reply" {
        append_reply(&mut builder, &event.metadata);
    }
    builder
        .append(MessageElement::text(
            &format!("#{}", channel.slug),
            MessageElementFlags::CHANNEL_NAME,
            MessageColor::System,
            FontStyle::ChatMedium,
        ))
        .set_link(Link::new(
            LinkType::JumpToChannel,
            format!("{LINK_PREFIX}{}", channel.slug),
        ));
    builder.append(MessageElement::timestamp(
        host.time_of_day(timestamp_ms),
        MessageElementFlags::empty(),
    ));
    builder.append(MessageElement::twitch_moderation());
    append_badges(&mut builder, &event.sender.identity, channel, host);
    builder
        .append(MessageElement::text(
            &format!("{name}:"),
            MessageElementFlags::USERNAME,
            color.map_or(MessageColor::Text, MessageColor::Custom),
            FontStyle::ChatMediumBold,
        ))
        .set_link(Link::new(LinkType::UserInfo, name));
    let text = append_content(&mut builder, &event.content, host);

    let message = builder.message_mut();
    message.search_text = format!("{} {name}: {text}", message.login_name);
    message.message_text = text;
    Some(builder.release())
}

/// The line that says somebody was banned or timed out (`UserBannedEvent`). `now_ms` measures
/// a timeout that only says when it ends.
#[must_use]
pub fn ban_message<Img, Set>(
    data: &Value,
    now_ms: i64,
    host: &dyn KickHost<Img, Set>,
) -> Option<Message<Img, Set>> {
    let user = data["user"]["username"].as_str()?;
    let moderator = data["banned_by"]["username"]
        .as_str()
        .filter(|name| !name.is_empty());
    let permanent = data["permanent"].as_bool().unwrap_or(false);
    // `duration` is in minutes
    let seconds = data["duration"]
        .as_i64()
        .filter(|&minutes| minutes != 0)
        .map(|minutes| minutes.saturating_mul(60))
        .or_else(|| {
            let ends = parse_iso8601_ms(data["expires_at"].as_str()?)?;
            Some((ends - now_ms + 500) / 1000)
        })
        .unwrap_or(0);

    let mut words: Vec<(String, bool)> = Vec::new();
    let mut say = |text: &str| words.push((text.to_owned(), false));
    match moderator {
        Some(_) => say(if permanent {
            "permanently banned"
        } else {
            "timed out"
        }),
        None => say(if permanent {
            "has been permanently banned"
        } else {
            "has been timed out"
        }),
    }
    // the names are links
    if let Some(moderator) = moderator {
        words.insert(0, (moderator.to_owned(), true));
        words.push((user.to_owned(), true));
    } else {
        words.insert(0, (user.to_owned(), true));
    }
    if !permanent {
        words.push(("for".to_owned(), false));
        words.push((format_time_secs(seconds, 4), false));
    }

    let mut builder = MessageBuilder::new();
    builder.append(MessageElement::timestamp(
        host.time_of_day(now_ms),
        MessageElementFlags::empty(),
    ));
    let count = words.len();
    for (index, (word, is_name)) in words.iter().enumerate() {
        let text = if index + 1 == count {
            format!("{word}.")
        } else {
            word.clone()
        };
        let element = builder.append(MessageElement::text(
            &text,
            MessageElementFlags::TEXT,
            MessageColor::System,
            FontStyle::ChatMedium,
        ));
        if *is_name {
            element.set_link(Link::new(LinkType::UserInfo, word.as_str()));
        }
    }
    let text = words
        .iter()
        .map(|(word, _)| word.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        + ".";

    let message = builder.message_mut();
    message.platform = MessagePlatform::Kick;
    message.timestamp_ms = now_ms;
    message.flags.insert(
        MessageFlags::SYSTEM
            | MessageFlags::PUB_SUB
            | MessageFlags::TIMEOUT
            | MessageFlags::MODERATION_ACTION,
    );
    message.login_name = moderator.unwrap_or_default().to_owned();
    message.timeout_user = user.to_lowercase();
    message.search_text.clone_from(&text);
    message.message_text = text;
    Some(builder.release())
}

#[cfg(test)]
mod tests {
    use super::{Part, parts};

    #[test]
    fn emotes_touch_text_and_each_other() {
        assert_eq!(
            parts("foo[emote:12:KEKW][emote:3:x]!"),
            [
                Part::Text("foo"),
                Part::Emote {
                    id: "12",
                    name: "KEKW"
                },
                Part::Emote { id: "3", name: "x" },
                Part::Text("!"),
            ]
        );
        for plain in ["[emote:abc:x]", "[emote:1:x", "[emote:]", "hello"] {
            assert_eq!(parts(plain), [Part::Text(plain)]);
        }
    }
}
