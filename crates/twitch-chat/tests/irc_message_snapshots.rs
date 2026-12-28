// SPDX-License-Identifier: MIT
//! Port of `tests/src/IrcMessageHandler.cpp`.
#![allow(clippy::unwrap_used)]

mod common;

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use chat_images::emoji::{EmojiPart, Emojis};
use chat_images::image::{Image, ImagePtr};
use chat_images::image_set::ImageSet;
use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::Rgba;
use chat_model::element::{BadgeVariant, TimeOfDay};
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::enums::UsernameDisplayMode;
use chat_model::flags::MessageFlags;
use chat_model::message::{ChannelPointReward, TwitchBadge};
use chat_model::message_sink::{MessageSinkTraits, TimeoutStackStyle};
use chat_model::vector_message_sink::VectorMessageSink;
use chat_rules::highlights::{Highlights, SavedHighlight};
use chat_rules::ignores::IgnorePhrase;
use chat_util::aliases::{EmoteName, Url};
use common::{compare, time_of_day};
use serde_json::{Value, json};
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

fn handler_settings(settings: &Value) -> HandlerSettings {
    HandlerSettings {
        message: message_settings(settings),
        ..HandlerSettings::default()
    }
}

fn message_settings(settings: &Value) -> MessageSettings {
    let messages = &settings["appearance"]["messages"];
    MessageSettings {
        username_display_mode: messages["usernameDisplayMode"]
            .as_i64()
            .and_then(|mode| UsernameDisplayMode::from_i32(mode as i32))
            .unwrap_or_default(),
        find_all_usernames: messages["findAllUsernames"] == true,
        wrap_ascii_art: messages["wrapAsciiArt"] == true,
        show_twitch_gifs: messages["showTwitchGifs"] == true,
        stack_bits: settings["emotes"]["stackBits"] == true,
        ..MessageSettings::default()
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

        match compare(&snapshot["output"], &sink.messages()[first..]) {
            None => passed += 1,
            Some(difference) => failures.push(format!("{name}: {difference}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(passed, 120);
}
