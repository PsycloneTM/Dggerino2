// SPDX-License-Identifier: MIT
//! Compares messages with the snapshots of the C++ tests.

use std::sync::Arc;

use chat_images::image::ImagePtr;
use chat_images::image_set::ImageSet;
use chat_model::color::Rgba;
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, TextData, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::Emote;
use chat_model::flags::MessageFlags;
use chat_model::link::Link;
use chat_util::aliases::EmoteName;
use serde_json::{Map, Value, json};

pub type Message = chat_model::message::Message<ImagePtr, ImageSet>;
type Element = chat_model::element::MessageElement<ImagePtr, ImageSet>;

pub fn time_of_day(timestamp_ms: i64) -> TimeOfDay {
    let seconds = timestamp_ms.div_euclid(1000).rem_euclid(24 * 60 * 60);
    TimeOfDay {
        hour: (seconds / 3600) as u8,
        minute: (seconds / 60 % 60) as u8,
        second: (seconds % 60) as u8,
    }
}

// `Message::toJson` and `MessageElement::toJson`

/// `EMOTE_IMAGE | EMOTE_TEXT` as `EmoteImage|EmoteText`.
fn flags_json<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let camel_case = |name: &str| match name {
        "BADGE_SEVEN_TV" => "BadgeSevenTV".to_owned(),
        _ => name
            .split('_')
            .map(|part| part[..1].to_owned() + &part[1..].to_lowercase())
            .collect(),
    };
    names.map(camel_case).collect::<Vec<String>>().join("|")
}

fn element_flags_json(flags: MessageElementFlags) -> String {
    flags_json(flags.iter_names().map(|(name, _)| name))
}

fn link_json(link: &Link) -> Value {
    json!({ "type": format!("{:?}", link.kind), "value": link.value })
}

fn emote_json(emote: &Emote<ImageSet>) -> Value {
    let mut json = json!({
        "images": emote.images.to_json(),
        "name": emote.name.as_str(),
        "tooltip": emote.tooltip.as_str(),
    });
    for (key, value) in [
        ("homePage", emote.home_page.as_str()),
        ("id", emote.id.as_str()),
        ("author", emote.author.as_str()),
        (
            "baseName",
            emote.base_name.as_ref().map_or("", EmoteName::as_str),
        ),
    ] {
        if !value.is_empty() {
            json[key] = value.into();
        }
    }
    if emote.zero_width {
        json["zeroWidth"] = true.into();
    }
    json
}

fn text_json(json: &mut Map<String, Value>, text: &TextData) {
    json.insert("words".into(), json!(text.words));
    json.insert("color".into(), text.color.to_display_string().into());
    json.insert("style".into(), format!("{:?}", text.style).into());
}

/// A text element inside another element.
fn inner_text_json(words: &[&str], color: &str, flags: &str, style: &str) -> Value {
    json!({
        "type": "TextElement", "words": words, "color": color, "flags": flags, "style": style,
        "link": link_json(&Link::default()), "tooltip": "", "trailingSpace": true,
    })
}

fn element_json(element: &Element) -> Value {
    let mut json = Map::new();
    json.insert("flags".into(), element_flags_json(element.flags).into());
    json.insert("link".into(), link_json(&element.link));
    json.insert("tooltip".into(), element.tooltip.clone().into());
    json.insert("trailingSpace".into(), element.trailing_space.into());
    if element.exhaustive_flags {
        json.insert("exhaustiveFlags".into(), true.into());
    }
    let kind = match &element.kind {
        ElementKind::CircularImage {
            image,
            padding,
            background,
        } => {
            json.insert("url".into(), image.url().as_str().into());
            json.insert("padding".into(), (*padding).into());
            json.insert("background".into(), background.to_hex_argb().into());
            "CircularImageElement"
        }
        ElementKind::Text(text) => {
            text_json(&mut json, text);
            "TextElement"
        }
        ElementKind::Link {
            text,
            full_url,
            lowercase,
            original,
            ..
        } => {
            text_json(&mut json, text);
            json.insert("link".into(), full_url.clone().into());
            json.insert("lowercase".into(), json!(lowercase));
            json.insert("original".into(), json!(original));
            "LinkElement"
        }
        ElementKind::Mention {
            text,
            fallback_color,
            user_color,
            login_name,
        } => {
            text_json(&mut json, text);
            let fallback = fallback_color.to_display_string();
            json.insert("fallbackColor".into(), fallback.into());
            json.insert("userColor".into(), user_color.to_display_string().into());
            json.insert("userLoginName".into(), login_name.clone().into());
            "MentionElement"
        }
        ElementKind::Emote {
            emote, gigantified, ..
        } => {
            json.insert("emote".into(), emote_json(emote));
            if *gigantified {
                json.insert("gigantified".into(), true.into());
            }
            "EmoteElement"
        }
        ElementKind::LayeredEmote { emotes, text_color } => {
            let layers = emotes.iter().map(|layer| {
                json!({ "emote": emote_json(&layer.ptr), "flags": element_flags_json(layer.flags) })
            });
            json.insert("emotes".into(), layers.collect());
            let copy = LayeredEmote::copy_string_of(emotes);
            let words: Vec<_> = copy.split(' ').collect();
            let color = text_color.to_display_string();
            json.insert(
                "text".into(),
                inner_text_json(&words, &color, "Misc", "ChatMedium"),
            );
            json.insert("textElementColor".into(), color.into());
            // The C++ stores the names here and the tooltips elsewhere.
            json.insert("tooltip".into(), copy.clone().into());
            json.insert("tooltips".into(), json!([]));
            "LayeredEmoteElement"
        }
        ElementKind::Badge { emote, variant } => {
            json.insert("emote".into(), emote_json(emote));
            match variant {
                BadgeVariant::Plain => "BadgeElement",
                BadgeVariant::Mod => "ModBadgeElement",
                BadgeVariant::Vip => "VipBadgeElement",
                BadgeVariant::Ffz(color) => {
                    json.insert("color".into(), color.to_hex_argb().into());
                    "FfzBadgeElement"
                }
            }
        }
        ElementKind::Timestamp { time } => {
            let minutes = format!("{}:{:02}", time.hour, time.minute);
            let full = format!("{:02}:{:02}:{:02}", time.hour, time.minute, time.second);
            json.insert("time".into(), full.into());
            json.insert("format".into(), "".into());
            let flags = element_flags_json(element.flags);
            let text = inner_text_json(&[&minutes], "System", &flags, "TimestampMedium");
            json.insert("element".into(), text);
            "TimestampElement"
        }
        ElementKind::SingleLineText(text) => {
            text_json(&mut json, text);
            "SingleLineTextElement"
        }
        ElementKind::ReplyCurve => "ReplyCurveElement",
        ElementKind::ScalingImage { images, .. } => {
            json.insert("image".into(), images.image1().url().as_str().into());
            "ScalingImageElement"
        }
        ElementKind::TwitchModeration => "TwitchModerationElement",
        ElementKind::Linebreak => "LinebreakElement",
        ElementKind::TwitchGif { images, .. } => {
            json.insert("image".into(), images.image1().url().as_str().into());
            "ScalingImageElement"
        }
        other => unreachable!("no snapshot has {other:?}"),
    };
    json.insert("type".into(), kind.into());
    json.into()
}

fn message_json(message: &Message) -> Value {
    let badges: Vec<_> = message.twitch_badges.iter().map(|b| &b.key).collect();
    let color = message.username_color.unwrap_or(Rgba::new(0, 0, 0, 255));
    let mut json = json!({
        "channelName": message.channel_name,
        "count": message.count,
        "displayName": message.display_name,
        "elements": message.elements.iter().map(element_json).collect::<Vec<_>>(),
        "externalBadges": message.external_badges,
        "flags": flags_json(message.flags.get().iter_names().map(|(name, _)| name)),
        "frozen": message.is_frozen(),
        "id": message.id,
        "localizedName": message.localized_name,
        "loginName": message.login_name,
        "messageText": message.message_text,
        "searchText": message.search_text,
        "timeoutUser": message.timeout_user,
        "twitchBadgeInfos": message.twitch_badge_infos,
        "twitchBadges": badges,
        "userID": message.user_id,
        "usernameColor": color.to_hex_argb(),
    });
    if message.flags.contains(MessageFlags::ANNOUNCEMENT) {
        json["announcementColor"] = format!("{:?}", message.announcement_color).into();
    }
    if message.bits != 0 {
        json["bits"] = message.bits.into();
    }
    if let Some(reward) = &message.reward {
        json["reward"] = json!({
            "id": reward.id,
            "channelId": reward.channel_id,
            "title": reward.title,
            "cost": reward.cost,
            "image": reward.image.to_json(),
            "isBits": reward.is_bits,
            "isUserInputRequired": reward.is_user_input_required,
            "emoteId": reward.emote_id,
            "emoteName": reward.emote_name,
            "user": {
                "id": reward.user.id,
                "login": reward.user.login,
                "displayName": reward.user.display_name,
            },
        });
    }
    if let Some(thread) = &message.reply_thread {
        assert!(!thread.subscribed() && !thread.unsubscribed());
        let replies = thread.replies();
        let replies: Vec<_> = replies
            .iter()
            .map(|m| m.upgrade().unwrap().id.clone())
            .collect();
        json["replyThread"] =
            json!({ "rootId": thread.root_id(), "replies": replies, "subscription": "None" });
    }
    if let Some(parent) = &message.reply_parent {
        json["replyParent"] = parent.id.clone().into();
    }
    if let Some(color) = message.highlight_color {
        json["highlightColor"] = color.to_hex_argb().into();
    }
    json
}

/// The first difference between two values.
fn difference(path: &str, expected: &Value, got: &Value) -> Option<String> {
    match (expected, got) {
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .find_map(|(key, value)| {
                difference(
                    &format!("{path}.{key}"),
                    value,
                    b.get(key).unwrap_or(&Value::Null),
                )
            })
            .or_else(|| {
                let extra = b.keys().find(|key| !a.contains_key(*key))?;
                Some(format!("{path}.{extra}: not expected"))
            }),
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => a
            .iter()
            .zip(b)
            .enumerate()
            .find_map(|(i, (a, b))| difference(&format!("{path}[{i}]"), a, b)),
        _ => (expected != got).then(|| format!("{path}: expected {expected}, got {got}")),
    }
}

/// The first difference between the output of a snapshot and messages.
pub fn compare(expected: &Value, got: &[Arc<Message>]) -> Option<String> {
    let mut expected = expected.clone();
    for message in expected.as_array_mut().unwrap() {
        // Compared as the time of day in the timestamp element.
        message.as_object_mut().unwrap().remove("timestamp");
    }
    let got: Vec<_> = got.iter().map(|message| message_json(message)).collect();
    difference("", &expected, &got.into())
}
