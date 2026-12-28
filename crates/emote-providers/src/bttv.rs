// SPDX-License-Identifier: MIT
//! BetterTTV's emotes and badges. Ported from `src/providers/bttv/BttvEmotes.cpp` and
//! `BttvBadges.cpp`.

use std::sync::Arc;

use chat_model::emote::{Emote, EmoteMap, EmotePtr, cached_or_make_emote};
use chat_model::image_url::{ImageUrl, image_urls};
use chat_util::aliases::{EmoteAuthor, EmoteId, EmoteName, Tooltip, Url};
use chat_util::badge_registry::BadgeFactory;
use serde_json::Value;

use crate::badges::BadgeEmote;
use crate::images::{MakeImages, Maker, list, text};

const ZERO_WIDTH_EMOTES: [&str; 8] = [
    "SoSnowy",
    "IceCold",
    "SantaHat",
    "TopHat",
    "ReinDeer",
    "CandyCane",
    "cvMask",
    "cvHazmat",
];

fn emote_images(id: &str) -> [ImageUrl; 3] {
    let [x1, x2, x3] =
        ["1x", "2x", "3x"].map(|size| format!("https://cdn.betterttv.net/emote/{id}/{size}.webp"));
    image_urls([&x1, &x2, &x3], (28, 28))
}

fn home_page(id: &str) -> Url {
    Url(format!("https://betterttv.com/emotes/{id}"))
}

/// Reads the emotes that every channel has.
pub(crate) fn parse_global<Set: PartialEq>(
    emotes: &Value,
    maker: &Maker<Set>,
    current: &EmoteMap<Set>,
) -> EmoteMap<Set> {
    let emotes = list(emotes).iter().map(|emote| {
        let (id, name) = (text(&emote["id"]), text(&emote["code"]));
        let emote = Emote {
            tooltip: Tooltip(format!("{name}<br>Global BetterTTV Emote")),
            home_page: home_page(id),
            zero_width: ZERO_WIDTH_EMOTES.contains(&name),
            ..Emote::new(name, maker.images(emote_images(id)))
        };
        (EmoteName::from(name), cached_or_make_emote(emote, current))
    });
    EmoteMap(emotes.collect())
}

/// `author` is empty for emotes that the channel's owner made.
fn tooltip(name: &str, author: &str, channel_name: &str) -> Tooltip {
    let (kind, author) = match author {
        "" => ("Channel", channel_name),
        author => ("Shared", author),
    };
    Tooltip(format!("{name}<br>{kind} BetterTTV Emote<br>By: {author}"))
}

fn channel_emote<Set: PartialEq>(
    emote: &Value,
    channel_name: &str,
    maker: &Maker<Set>,
) -> Emote<Set> {
    let (id, name) = (text(&emote["id"]), text(&emote["code"]));
    let author = match text(&emote["user"]["displayName"]) {
        "" => text(&emote["channel"]),
        author => author,
    };
    Emote {
        tooltip: tooltip(name, author, channel_name),
        home_page: home_page(id),
        id: EmoteId::from(id),
        ..Emote::new(name, maker.images(emote_images(id)))
    }
}

/// Reads a channel's own and shared emotes.
pub(crate) fn parse_channel<Set: PartialEq>(
    channel: &Value,
    channel_name: &str,
    maker: &Maker<Set>,
) -> EmoteMap<Set> {
    let mut emotes = EmoteMap::default();
    for key in ["channelEmotes", "sharedEmotes"] {
        for emote in list(&channel[key]) {
            let emote = channel_emote(emote, channel_name, maker);
            let id = emote.id.0.clone();
            let name = emote.name.clone();
            emotes.0.insert(name, maker.shared(emote, &id));
        }
    }
    emotes
}

/// Adds an emote that BetterTTV reported, and returns it.
pub(crate) fn add<Set: PartialEq + Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    emote: &Value,
    channel_name: &str,
    maker: &Maker<Set>,
) -> EmotePtr<Set> {
    let emote = Arc::new(channel_emote(emote, channel_name, maker));
    let map = &mut Arc::make_mut(emotes).0;
    map.insert(emote.name.clone(), emote.clone());
    emote
}

/// Changes an emote that BetterTTV reported. Returns the old and the new one.
pub(crate) fn update<Set: Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    change: &Value,
    channel_name: &str,
) -> Option<(EmotePtr<Set>, EmotePtr<Set>)> {
    let (old_name, old) = emotes.find_emote("", text(&change["id"]))?;
    let (old_name, old) = (old_name.clone(), old.clone());
    let (code, user) = (change.get("code"), change.get("user"));
    if code.is_none() && user.is_none() {
        return None;
    }
    let mut emote = (*old).clone();
    if let Some(code) = code {
        emote.name = text(code).into();
    }
    if let Some(user) = user {
        emote.author = EmoteAuthor::from(text(&user["displayName"]));
    }
    emote.tooltip = tooltip(emote.name.as_str(), emote.author.as_str(), channel_name);

    let emote = Arc::new(emote);
    let map = &mut Arc::make_mut(emotes).0;
    map.remove(old_name.as_str());
    map.insert(emote.name.clone(), emote.clone());
    Some((old, emote))
}

/// Removes an emote by its ID, and returns it.
pub(crate) fn remove<Set: Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    id: &str,
) -> Option<EmotePtr<Set>> {
    let (name, _) = emotes.find_emote("", id)?;
    let name = name.clone();
    Arc::make_mut(emotes).0.remove(name.as_str())
}

/// Makes BetterTTV's badges, which are known by the address of their image.
pub struct BttvBadgeFactory<Set>(pub(crate) MakeImages<Set>);

impl<Set> BadgeFactory for BttvBadgeFactory<Set> {
    type Badge = BadgeEmote<Set>;
    type Json = Value;

    fn id_for_badge(&self, badge: &Value) -> String {
        text(&badge["url"]).to_owned()
    }

    fn create_badge(&self, id: &str, _badge: &Value) -> Option<BadgeEmote<Set>> {
        let image = ImageUrl {
            url: id.to_owned(),
            scale: 18.0 / 72.0,
            expected_size: None,
        };
        let images = (self.0)([image, ImageUrl::default(), ImageUrl::default()]);
        Some(BadgeEmote(Arc::new(Emote {
            tooltip: Tooltip::from("BTTV Pro"),
            id: EmoteId::from(id),
            ..Emote::new("betterttv:pro", images)
        })))
    }
}
