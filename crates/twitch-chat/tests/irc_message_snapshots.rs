// SPDX-License-Identifier: MIT
//! Port of `tests/src/IrcMessageHandler.cpp`.
#![allow(clippy::unwrap_used)]

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use chat_images::emoji::{EmojiPart, Emojis};
use chat_images::image::{Image, ImagePtr};
use chat_images::image_set::ImageSet;
use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::Rgba;
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, TextData, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::link::Link;
use chat_model::message::{ChannelPointReward, TwitchBadge};
use chat_model::message_similarity::SimilarityConfig;
use chat_model::message_sink::{MessageSinkTraits, TimeoutStackStyle};
use chat_model::vector_message_sink::VectorMessageSink;
use chat_rules::highlights::{Highlights, SavedHighlight};
use chat_rules::ignores::{IgnorePhrase, ShowBlockedUsers};
use chat_util::aliases::{EmoteName, Url};
use serde_json::{Map, Value, json};
use twitch_chat::cheermotes::CheerEmotes;
use twitch_chat::handler::{HandlerSettings, LineHandler};
use twitch_chat::images::ImageUrl;
use twitch_chat::message_builder::{
    MessageChannel, MessageSettings, ProviderBadge, Room, TwitchMessageHost, TwitchUser, WordPart,
};
use twitch_chat::replies::ReplyThreads;
use twitch_chat::rewards::parse_redemption;
use twitch_chat::system_messages::Moderation;
use twitch_helix::{CheermoteSet, FromJson};
use twitch_irc::IrcMessage;

type Message = chat_model::message::Message<ImagePtr, ImageSet>;
type Element = chat_model::element::MessageElement<ImagePtr, ImageSet>;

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

fn image_set(images: [ImageUrl; 3]) -> ImageSet {
    let [x1, x2, x3] =
        images.map(|image| Image::from_url(&url(image.url), image.scale, image.expected_size));
    ImageSet::new(x1, x2, x3)
}

struct Host {
    chatters: ChannelChatters,
    cheer_emotes: CheerEmotes<ImageSet>,
    rewards: Vec<Value>,
    user_colors: HashMap<String, Rgba>,
    /// The other open channel, `twitchdev`.
    other: Option<Box<Host>>,
    emojis: &'static Emojis,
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

static EMOJIS: LazyLock<Emojis> = LazyLock::new(|| Emojis::embedded().unwrap());

/// The name of the anonymous user.
const USER_NAME: &str = "justinfan64537";

fn cheermote() -> CheermoteSet {
    let images = |kind| {
        let url = |n| format!("https://chatterino.com/bits/{n}.{kind}");
        json!({ "1": url(1), "2": url(2), "4": url(4) })
    };
    let images = json!({ "dark": { "animated": images("gif"), "static": images("png") } });
    CheermoteSet::from_json(&json!({
        "prefix": "Cheer",
        "tiers": [
            { "min_bits": 1, "id": "1", "color": "#979797", "images": images },
            { "min_bits": 100, "id": "100", "color": "#9c3ee8", "images": images },
        ],
    }))
}

fn rewards() -> Vec<Value> {
    let image = json!({
        "url_1x": "https://chatterino.com/reward1x.png",
        "url_2x": "https://chatterino.com/reward2x.png",
        "url_4x": "https://chatterino.com/reward4x.png",
    });
    vec![
        json!({ "reward": {
            "id": "31a2344e-0fce-4229-9453-fb2e8b6dd02c", "channel_id": "11148817",
            "title": "my reward", "cost": 1, "is_user_input_required": true, "image": image,
        }}),
        json!({ "reward": {
            "id": "dc8d1dac-256e-42b9-b7ba-40b32e5294e2", "channel_id": "11148817",
            "title": "test", "cost": 1, "is_user_input_required": false, "image": image,
        }}),
        json!({
            "reward": {
                "reward_type": "CELEBRATION", "channel_id": "11148817", "title": "BitReward",
                "cost": 1, "default_bits_cost": 2, "bits_cost": 0, "pricing_type": "BITS",
                "is_user_input_required": false, "image": image,
            },
            "redemption_metadata": { "celebration_emote_metadata": {
                "emote": { "id": "42", "token": "MyBitsEmote" },
            }},
        }),
    ]
}

fn user_colors(user_data: &Value) -> HashMap<String, Rgba> {
    let mut colors = HashMap::from([("117691339".into(), Rgba::new(0xDA, 0xA5, 0x21, 255))]);
    for (id, user) in user_data.as_object().into_iter().flatten() {
        assert_eq!(user["color"], "#FF00FF");
        colors.insert(id.clone(), Rgba::new(255, 0, 255, 255));
    }
    colors
}

/// The highlights of the snapshot's settings, which are those of the first settings version.
fn highlights(settings: &Value) -> Highlights {
    let badges = settings["badges"].as_array().into_iter().flatten();
    let badges = badges.map(|badge| {
        serde_json::from_value(json!({
            "type": "badge",
            "badgeName": badge["name"],
            "name": badge["displayName"],
            "showInMentions": badge["showInMentions"],
            "alert": badge["alert"],
            "backgroundColor": badge["color"],
        }))
        .unwrap()
    });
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
        .chain(badges)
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
        let mut host = Self::with_emotes(
            params,
            settings,
            &[
                ("FFZEmote", "", None),
                ("Keepo", "", None),
                ("BTTVEmote", "", None),
                ("Kappa", "", None),
                ("7TVEmote", "1", None),
                ("7TVEmote0w", "2", Some("ZeroWidth")),
                ("PogChamp", "3", None),
            ],
        );
        host.chatters
            .set_user_color("UserColor", Rgba::new(1, 2, 3, 255));
        host.chatters
            .set_user_color("UserColor2", Rgba::new(5, 6, 7, 255));
        host.chatters.add_recent_chatter("UserChatter");
        host.chatters.add_recent_chatter("UserColor");
        host.cheer_emotes = CheerEmotes::new(&[cheermote()], &image_set);
        host.rewards = rewards();
        host.other = Some(Box::new(Self::with_emotes(
            &Value::Null,
            &Value::Null,
            &[
                ("FFZTwitchDev", "", None),
                ("BTTVTwitchDev", "", None),
                ("7TVTwitchDev", "t5", None),
            ],
        )));
        host
    }

    fn with_emotes(
        params: &Value,
        settings: &Value,
        channel_emotes: &[(&str, &str, Option<&str>)],
    ) -> Self {
        let global_emotes = [
            ("FFZGlobal", "", None),
            ("BTTVGlobal", "", None),
            ("7TVGlobal", "G1", None),
        ];
        let mut emotes = HashMap::new();
        for &(name, id, base) in channel_emotes.iter().chain(&global_emotes) {
            let mut emote = mock_emote(name, id);
            emote.zero_width = base.is_some();
            emote.base_name = base.map(EmoteName::from);
            emotes.insert(name.to_owned(), Arc::new(emote));
        }
        let global_badges = include_str!("../../../resources/twitch-badges.json");
        let nicknames = settings["nicknames"].as_array().into_iter().flatten();
        Self {
            chatters: ChannelChatters::new(),
            cheer_emotes: CheerEmotes::default(),
            rewards: Vec::new(),
            user_colors: user_colors(&params["userData"]),
            other: None,
            emojis: &EMOJIS,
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

fn time_of_day(timestamp_ms: i64) -> TimeOfDay {
    let seconds = timestamp_ms.div_euclid(1000).rem_euclid(24 * 60 * 60);
    TimeOfDay {
        hour: (seconds / 3600) as u8,
        minute: (seconds / 60 % 60) as u8,
        second: (seconds % 60) as u8,
    }
}

impl TwitchMessageHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        time_of_day(timestamp_ms)
    }

    fn nickname(&self, name: &str) -> Option<String> {
        let mut nicknames = self.nicknames.iter();
        let (_, to) = nicknames.find(|(from, _)| from.eq_ignore_ascii_case(name))?;
        Some(to.clone())
    }

    fn custom_user_color(&self, user_id: &str) -> Option<Rgba> {
        self.user_colors.get(user_id).copied()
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

    fn reply_thread_button(&self) -> ImagePtr {
        Image::empty()
    }

    fn cheer_emotes(&self) -> &CheerEmotes<ImageSet> {
        &self.cheer_emotes
    }

    fn channel_point_reward(&self, id: &str) -> Option<ChannelPointReward<ImageSet>> {
        let mut rewards = self.rewards.iter();
        rewards.find_map(|r| Some(parse_redemption(r, &image_set)).filter(|r| r.id == id))
    }

    fn open_channel(&self, room_id: &str) -> Option<Room<'_, ImagePtr, ImageSet>> {
        let (name, host) = match room_id {
            "11148817" => ("pajlada", self),
            "141981764" => ("twitchdev", &**self.other.as_ref()?),
            _ => return None,
        };
        Some(Room {
            name,
            host,
            chatters: &host.chatters,
        })
    }

    fn twitch_user(&self, _id: &str) -> TwitchUser {
        let picture = "forsen-profile_image-48b43e1e4f54b5c8-300x300.png";
        TwitchUser {
            name: "forsen".to_owned(),
            display_name: "forsen".to_owned(),
            profile_picture_url: format!(
                "https://static-cdn.jtvnw.net/jtv_user_pictures/{picture}"
            ),
        }
    }

    fn image_set(&self, images: [ImageUrl; 3]) -> ImageSet {
        image_set(images)
    }

    fn shared_chat_icon(&self) -> ImageSet {
        ImageSet::default()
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

fn handler_settings(settings: &Value) -> HandlerSettings {
    HandlerSettings {
        message: message_settings(settings),
        subscribe_to_own_threads: true,
        hide_deletion_actions: false,
        deleted_message_length_limit: 50,
        similarity: SimilarityConfig {
            enabled: false,
            hide_myself: false,
            by_same_user: true,
            max_messages_to_check: 3,
            max_delay_secs: 5,
            percentage: 0.9,
            color_disabled: true,
        },
        hide_similar: false,
        shown_similar_trigger_highlights: false,
    }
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
        strip_reply_mention: true,
        hide_reply_context: false,
        stack_bits: settings["emotes"]["stackBits"] == true,
        shared_chat_always_show_badge: true,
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
fn snapshots() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/IrcMessageHandler"
    );
    let (mut passed, mut failures) = (0, Vec::new());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let irc = IrcMessage::parse(snapshot["input"].as_str().unwrap()).unwrap();

        let host = Host::new(&snapshot["params"], &snapshot["settings"]);
        let settings = handler_settings(&snapshot["settings"]);
        let channel = MessageChannel {
            name: "pajlada",
            room_id: "11148817",
            in_shared_chat: false,
            is_broadcaster: false,
            is_mod: false,
            user_name: USER_NAME,
            is_live: false,
            is_watching: false,
            chatters: &host.chatters,
        };
        let style = &snapshot["settings"]["moderation"]["timeoutStackStyle"];
        let sink = VectorMessageSink::new(
            MessageSinkTraits::empty(),
            MessageFlags::empty(),
            Arc::new(Moderation {
                style: match style.as_i64() {
                    Some(0) => TimeoutStackStyle::StackHard,
                    Some(2) => TimeoutStackStyle::DontStack,
                    _ => TimeoutStackStyle::DontStackBeyondUserMessage,
                },
                time_of_day,
            }),
        );
        let mut threads = ReplyThreads::default();
        let mut handler = LineHandler {
            channel: &channel,
            settings: &settings,
            host: &host,
            on_effect: &mut |_| {},
        };
        let previous = snapshot["params"]["prevMessages"].as_array();
        for line in previous.into_iter().flatten() {
            let line = IrcMessage::parse(line.as_str().unwrap()).unwrap();
            handler.handle(&line, &sink, &mut threads, 0);
        }
        let additional = snapshot["params"]["nAdditional"].as_u64().unwrap_or(0) as usize;
        let first = sink.messages().len() - additional;
        handler.handle(&irc, &sink, &mut threads, 0);

        let mut expected = snapshot["output"].clone();
        for message in expected.as_array_mut().unwrap() {
            // Compared as the time of day in the timestamp element.
            message.as_object_mut().unwrap().remove("timestamp");
        }
        let got: Vec<_> = sink.messages()[first..]
            .iter()
            .map(|m| message_json(m))
            .collect();
        match difference("", &expected, &got.into()) {
            None => passed += 1,
            Some(difference) => failures.push(format!("{name}: {difference}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(passed, 120);
}
