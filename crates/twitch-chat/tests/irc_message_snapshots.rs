// SPDX-License-Identifier: MIT
//! Port of `tests/src/IrcMessageHandler.cpp` for the snapshots of chat messages. The
//! others need parts that are not ported yet, see `NOT_PORTED`.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::Arc;

use chat_images::emoji::{EmojiPart, Emojis};
use chat_images::image::{Image, ImagePtr};
use chat_images::image_set::ImageSet;
use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::Rgba;
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, TextData, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::enums::UsernameDisplayMode;
use chat_model::link::Link;
use chat_model::message::TwitchBadge;
use chat_rules::highlights::{Highlights, SavedHighlight};
use chat_rules::ignores::{IgnorePhrase, ShowBlockedUsers};
use chat_util::aliases::{EmoteName, Url};
use serde_json::{Map, Value, json};
use twitch_chat::message_builder::{
    MessageChannel, MessageSettings, ProviderBadge, TwitchMessageHost, WordPart, make_chat_message,
};
use twitch_irc::IrcMessage;

type Message = chat_model::message::Message<ImagePtr, ImageSet>;
type Element = chat_model::element::MessageElement<ImagePtr, ImageSet>;

/// `PRIVMSG` snapshots that need something else first.
const NOT_PORTED: &[(&str, &[&str])] = &[
    ("replies", &["reply-"]),
    ("cheermotes", &["cheer"]),
    ("channel point rewards", &["reward-"]),
    ("shared chat", &["shared-chat-"]),
];

fn url(text: impl Into<String>) -> Url {
    Url(text.into())
}

fn emote(name: &str, images: ImageSet, tooltip: &str) -> Emote<ImageSet> {
    let mut emote = Emote {
        images,
        ..Emote::new(name, ImageSet::default())
    };
    emote.tooltip = tooltip.into();
    emote
}

fn single(address: &str) -> ImageSet {
    ImageSet::from_image(Image::from_url(&url(address), 1.0, None))
}

/// `base1`, `base2` and `base3`.
fn triple(base: &str, suffix: &str) -> ImageSet {
    let image = |n| url(format!("{base}{n}{suffix}"));
    ImageSet::from_urls(&image(1), &image(2), &image(3))
}

struct Host {
    emojis: Emojis,
    global_badges: Value,
    /// In lookup order.
    emotes: HashMap<String, EmotePtr<ImageSet>>,
    custom_mod_badge: bool,
    custom_vip_badge: bool,
    nicknames: Vec<(String, String)>,
    highlights: Highlights,
    ignored_phrases: Vec<IgnorePhrase>,
    account_emote: EmotePtr<ImageSet>,
}

/// The name of the anonymous user.
const USER_NAME: &str = "justinfan64537";

/// The highlights of the snapshot's settings, which are those of the first settings version.
fn highlights(settings: &Value) -> Highlights {
    let phrases = settings["highlights"].as_array().into_iter().flatten();
    let saved: Vec<SavedHighlight> = phrases
        .map(|phrase| {
            serde_json::from_value(json!({
                "type": "message",
                "pattern": phrase["pattern"],
                "regex": phrase["regex"],
                "caseSensitive": phrase["case"],
                "showInMentions": phrase["showInMentions"],
                "alert": phrase["alert"],
                "backgroundColor": phrase["color"],
            }))
            .unwrap()
        })
        .collect();
    let blacklist = settings["blacklist"].as_array().into_iter().flatten();
    let blacklist = blacklist.map(|user| serde_json::from_value(user.clone()).unwrap());
    Highlights::new(None, &saved, blacklist.collect())
}

/// An emote as the mocks of the C++ test make them.
fn mock_emote(name: &str, id: &str) -> Emote<ImageSet> {
    let image = single(&format!("https://chatterino.com/{name}.png"));
    let mut emote = emote(name, image, &format!("{name} Tooltip"));
    emote.home_page = url(format!("https://chatterino.com/{name}"));
    emote.author = "Chatterino".into();
    emote.id = id.into();
    emote
}

impl Host {
    fn new(params: &Value, settings: &Value) -> Self {
        let mut emotes = HashMap::new();
        for (name, id, base) in [
            ("FFZEmote", "", None),
            ("Keepo", "", None),
            ("BTTVEmote", "", None),
            ("Kappa", "", None),
            ("7TVEmote", "1", None),
            ("7TVEmote0w", "2", Some("ZeroWidth")),
            ("PogChamp", "3", None),
            ("FFZGlobal", "", None),
            ("BTTVGlobal", "", None),
            ("7TVGlobal", "G1", None),
        ] {
            let mut emote = mock_emote(name, id);
            emote.zero_width = base.is_some();
            emote.base_name = base.map(EmoteName::from);
            emotes.insert(name.to_owned(), Arc::new(emote));
        }
        let global_badges = include_str!("../../../resources/twitch-badges.json");
        let nicknames = settings["nicknames"].as_array().into_iter().flatten();
        Self {
            emojis: Emojis::embedded().unwrap(),
            global_badges: serde_json::from_str(global_badges).unwrap(),
            emotes,
            custom_mod_badge: params["ffzCustomModBadge"] == true,
            custom_vip_badge: params["ffzCustomVipBadge"] == true,
            nicknames: nicknames
                .map(|n| {
                    let text = |key: &str| n[key].as_str().unwrap().to_owned();
                    (text("name"), text("replace"))
                })
                .collect(),
            highlights: highlights(&settings["highlighting"]),
            ignored_phrases: match &settings["ignore"]["phrases"] {
                Value::Null => Vec::new(),
                phrases => serde_json::from_value(phrases.clone()).unwrap(),
            },
            account_emote: Arc::new(mock_emote("MyCoolTwitchEmote", "5678")),
        }
    }
}

impl TwitchMessageHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        let seconds = timestamp_ms.div_euclid(1000).rem_euclid(24 * 60 * 60);
        TimeOfDay {
            hour: (seconds / 3600) as u8,
            minute: (seconds / 60 % 60) as u8,
            second: (seconds % 60) as u8,
        }
    }

    fn nickname(&self, name: &str) -> Option<String> {
        let mut nicknames = self.nicknames.iter();
        let (_, to) = nicknames.find(|(from, _)| from.eq_ignore_ascii_case(name))?;
        Some(to.clone())
    }

    fn custom_user_color(&self, user_id: &str) -> Option<Rgba> {
        (user_id == "117691339").then_some(Rgba::new(0xDA, 0xA5, 0x21, 255))
    }

    fn twitch_badge(&self, badge: &TwitchBadge) -> Option<EmotePtr<ImageSet>> {
        if (&*badge.key, &*badge.value) == ("subscriber", "3072") {
            let images = triple("https://chatterino.com/tb-", "");
            return Some(Arc::new(emote("", images, "Subscriber")));
        }
        let versions = self.global_badges[&badge.key].as_array()?;
        let found = versions.iter().find(|v| v["id"] == *badge.value)?;
        let text = |key: &str| found[key].as_str().unwrap_or_default();
        let mut emote = emote("", triple(text("image"), ""), text("title"));
        emote.home_page = url(text("url"));
        Some(Arc::new(emote))
    }

    fn ffz_moderator_badge(&self) -> Option<EmotePtr<ImageSet>> {
        let images = single("https://chatterino.com/ffz-mod1x.png");
        self.custom_mod_badge
            .then(|| Arc::new(emote("", images, "Moderator")))
    }

    fn ffz_vip_badge(&self) -> Option<EmotePtr<ImageSet>> {
        let images = single("https://chatterino.com/ffz-vip1x.png");
        self.custom_vip_badge
            .then(|| Arc::new(emote("", images, "VIP")))
    }

    fn provider_badges(&self, user_id: &str) -> Vec<ProviderBadge<ImageSet>> {
        if user_id != "123456" {
            return Vec::new();
        }
        let ffz = |r| BadgeVariant::Ffz(Rgba::new(r, r + 1, r + 2, r + 3));
        let plain = BadgeVariant::Plain;
        let site = |name: &str| format!("https://chatterino.com/{name}.png");
        [
            (
                "chatterino:Chatterino",
                "Chatterino badge",
                site("Chatterino"),
                "",
                MessageElementFlags::BADGE_CHATTERINO,
                plain,
            ),
            (
                "frankerfacez:FFZ1",
                "FFZ1 badge",
                site("FFZ1"),
                "",
                MessageElementFlags::BADGE_FFZ,
                ffz(9),
            ),
            (
                "frankerfacez:FFZ2",
                "FFZ2 badge",
                site("FFZ2"),
                "",
                MessageElementFlags::BADGE_FFZ,
                ffz(13),
            ),
            (
                "frankerfacez:FFZ2",
                "FFZ2 badge",
                site("FFZ2"),
                "",
                MessageElementFlags::BADGE_FFZ,
                ffz(17),
            ),
            (
                "frankerfacez:FFZ2",
                "FFZ2 badge",
                site("FFZ2"),
                "",
                MessageElementFlags::BADGE_FFZ,
                ffz(21),
            ),
            (
                "betterttv:pro",
                "BTTV Pro",
                site("betterttv/test"),
                "https://chatterino.com/betterttv/test.png",
                MessageElementFlags::BADGE_BTTV,
                plain,
            ),
            (
                "7tv:7TV badge name",
                "7TV badge",
                "https://chatterino.com/7tv//1x".to_owned(),
                "1",
                MessageElementFlags::BADGE_SEVEN_TV,
                plain,
            ),
        ]
        .into_iter()
        .map(|(name, tooltip, address, id, flag, variant)| {
            let mut emote = emote(name, single(&address), tooltip);
            emote.id = id.into();
            ProviderBadge {
                emote: Arc::new(emote),
                flag,
                variant,
            }
        })
        .collect()
    }

    fn twitch_emote(&self, id: &str, name: &str) -> Option<EmotePtr<ImageSet>> {
        if id == self.account_emote.id.as_str() {
            return Some(self.account_emote.clone());
        }
        let base = format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/");
        let tooltip = format!("{name}<br>Twitch Emote");
        Some(Arc::new(emote(name, triple(&base, ".0"), &tooltip)))
    }

    fn emote(&self, name: &str, _user_id: &str) -> Option<EmotePtr<ImageSet>> {
        self.emotes.get(name).cloned()
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<ImageSet>> {
        let parts = self.emojis.parse(word).into_iter();
        parts
            .map(|part| match part {
                EmojiPart::Emote(emote) => WordPart::Emoji(emote),
                EmojiPart::Text(text) => WordPart::Text(text.to_owned()),
            })
            .collect()
    }

    fn gif(&self, id: &str) -> ImageSet {
        single(&format!("https://media4.giphy.com/media/{id}/100.webp"))
    }

    fn highlights(&self) -> &Highlights {
        &self.highlights
    }

    fn ignored_phrases(&self) -> &[IgnorePhrase] {
        &self.ignored_phrases
    }

    fn is_blocked_user(&self, user_id: &str) -> bool {
        user_id == "12345"
    }

    fn account_emote(&self, name: &str) -> Option<String> {
        let emote = &self.account_emote;
        (name == emote.name.as_str()).then(|| emote.id.as_str().to_owned())
    }

    fn reply_button(&self) -> ImagePtr {
        Image::empty()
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
            let text = inner_text_json(&[&minutes], "System", "Timestamp", "TimestampMedium");
            json.insert("element".into(), text);
            "TimestampElement"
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
    if let Some(color) = message.highlight_color {
        json["highlightColor"] = color.to_hex_argb().into();
    }
    json
}

fn message_settings(settings: &Value) -> MessageSettings {
    let messages = &settings["appearance"]["messages"];
    MessageSettings {
        username_display_mode: messages["usernameDisplayMode"]
            .as_i64()
            .and_then(|mode| UsernameDisplayMode::from_i32(mode as i32))
            .unwrap_or_default(),
        colorize_nicknames: true,
        ffz_moderator_badges: true,
        ffz_vip_badges: true,
        zero_width_emotes: true,
        find_all_usernames: messages["findAllUsernames"] == true,
        wrap_ascii_art: messages["wrapAsciiArt"] == true,
        show_twitch_gifs: messages["showTwitchGifs"] == true,
        hide_blocked_users: true,
        show_blocked_users: ShowBlockedUsers::Never,
    }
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

#[test]
fn chat_message_snapshots() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/IrcMessageHandler"
    );
    let (mut passed, mut skipped, mut failures) = (0, 0, Vec::new());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let irc = IrcMessage::parse(snapshot["input"].as_str().unwrap()).unwrap();
        if irc.command != "PRIVMSG" {
            continue;
        }
        let mut prefixes = NOT_PORTED.iter().flat_map(|(_, prefixes)| *prefixes);
        if prefixes.any(|prefix| name.starts_with(prefix)) {
            skipped += 1;
            continue;
        }

        let chatters = ChannelChatters::new();
        chatters.set_user_color("UserColor", Rgba::new(1, 2, 3, 255));
        chatters.set_user_color("UserColor2", Rgba::new(5, 6, 7, 255));
        chatters.add_recent_chatter("UserChatter");
        chatters.add_recent_chatter("UserColor");
        let channel = MessageChannel {
            name: "pajlada",
            is_broadcaster: false,
            is_mod: false,
            user_name: USER_NAME,
            is_live: false,
            is_watching: false,
            chatters: &chatters,
        };
        let host = Host::new(&snapshot["params"], &snapshot["settings"]);
        let settings = message_settings(&snapshot["settings"]);
        let message = make_chat_message(&irc, &channel, &settings, &host, 0);

        let mut expected = snapshot["output"].clone();
        for message in expected.as_array_mut().unwrap() {
            // Compared as the time of day in the timestamp element.
            message.as_object_mut().unwrap().remove("timestamp");
        }
        let got: Vec<_> = message.iter().map(|m| message_json(&m.message)).collect();
        match difference("", &expected, &got.into()) {
            None => passed += 1,
            Some(difference) => failures.push(format!("{name}: {difference}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    // Every PRIVMSG snapshot is either checked or listed above.
    assert_eq!((passed, passed + skipped), (52, 79));
}
