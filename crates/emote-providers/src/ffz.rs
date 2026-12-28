// SPDX-License-Identifier: MIT
//! FrankerFaceZ's emotes and badges. Ported from `src/providers/ffz/`.

use std::collections::HashMap;
use std::sync::Arc;

use chat_model::color::Rgba;
use chat_model::emote::{Emote, EmoteMap, EmotePtr};
use chat_model::image_url::{ImageUrl, image_urls};
use chat_util::aliases::{EmoteName, Tooltip, Url};
use serde_json::Value;

use crate::images::{Maker, int, length, list, text};

/// FrankerFaceZ leaves out the scheme of addresses.
fn secure_url(url: &str) -> String {
    let rest = url.split_once("//").map_or(url, |(_, rest)| rest);
    match rest {
        "" => String::new(),
        rest => format!("https://{rest}"),
    }
}

fn images(urls: &Value, size: (u32, u32)) -> [ImageUrl; 3] {
    let [x1, x2, x4] = ["1", "2", "4"].map(|scale| secure_url(text(&urls[scale])));
    image_urls([&x1, &x2, &x4], size)
}

fn parse_set<Set: PartialEq>(
    set: &Value,
    kind: &str,
    maker: &Maker<Set>,
    emotes: &mut EmoteMap<Set>,
) {
    for emote in list(&set["emoticons"]) {
        let id = int(&emote["id"]).to_string();
        let name = text(&emote["name"]);
        let author = text(&emote["owner"]["display_name"]);
        let animated = Some(&emote["animated"]).filter(|urls| urls.is_object());
        let urls = animated.unwrap_or(&emote["urls"]);
        let size = (length(&emote["width"], 28), length(&emote["height"], 28));
        let made = Emote {
            tooltip: Tooltip(format!("{name}<br>{kind} FFZ Emote<br>By: {author}")),
            home_page: Url(format!("https://www.frankerfacez.com/emoticon/{id}-{name}")),
            ..Emote::new(name, maker.images(images(urls, size)))
        };
        let made = maker.shared(made, &id);
        emotes.0.insert(EmoteName::from(name), made);
    }
}

fn sets(answer: &Value) -> impl Iterator<Item = &Value> {
    answer["sets"]
        .as_object()
        .into_iter()
        .flat_map(|sets| sets.values())
}

/// Reads the emotes that every channel has.
pub(crate) fn parse_global<Set: PartialEq>(answer: &Value, maker: &Maker<Set>) -> EmoteMap<Set> {
    // The other sets are only for some users.
    let default_sets: Vec<i64> = list(&answer["default_sets"]).iter().map(int).collect();
    let mut emotes = EmoteMap::default();
    for set in sets(answer).filter(|set| default_sets.contains(&int(&set["id"]))) {
        parse_set(set, "Global", maker, &mut emotes);
    }
    emotes
}

/// Reads a channel's emotes.
pub(crate) fn parse_channel<Set: PartialEq>(answer: &Value, maker: &Maker<Set>) -> EmoteMap<Set> {
    let mut emotes = EmoteMap::default();
    for set in sets(answer) {
        parse_set(set, "Channel", maker, &mut emotes);
    }
    emotes
}

/// The badges that a channel has at FrankerFaceZ.
#[derive(Debug, Clone)]
pub struct FfzChannelBadges<Set> {
    /// Its own badge for moderators.
    pub moderator: Option<EmotePtr<Set>>,
    /// Its own badge for VIPs.
    pub vip: Option<EmotePtr<Set>>,
    /// The IDs of the badges that users only have in this channel, by user ID.
    pub users: HashMap<String, Vec<i64>>,
}

fn parse_role_badge<Set: PartialEq>(
    urls: &Value,
    tooltip: &str,
    maker: &Maker<Set>,
) -> Option<EmotePtr<Set>> {
    urls.as_object().filter(|urls| !urls.is_empty())?;
    Some(Arc::new(Emote {
        tooltip: Tooltip::from(tooltip),
        home_page: Url(secure_url(text(&urls["1"]))),
        ..Emote::new("", maker.images(images(urls, (18, 18))))
    }))
}

/// Reads a channel's badges.
pub(crate) fn parse_channel_badges<Set: PartialEq>(
    answer: &Value,
    maker: &Maker<Set>,
) -> FfzChannelBadges<Set> {
    let room = &answer["room"];
    let mut users: HashMap<String, Vec<i64>> = HashMap::new();
    for (badge, ids) in room["user_badge_ids"].as_object().into_iter().flatten() {
        let badge = badge.parse().unwrap_or_default();
        for user in list(ids) {
            let user = match user {
                Value::String(user) => user.clone(),
                user => user.as_i64().unwrap_or_default().to_string(),
            };
            users.entry(user).or_default().push(badge);
        }
    }
    FfzChannelBadges {
        moderator: parse_role_badge(&room["mod_urls"], "Moderator", maker),
        vip: parse_role_badge(&room["vip_badge"], "VIP", maker),
        users,
    }
}

/// A badge, and the colour behind it.
#[derive(Debug, Clone)]
pub struct FfzBadge<Set> {
    /// The badge.
    pub emote: EmotePtr<Set>,
    /// The colour behind it.
    pub color: Rgba,
}

/// All badges, and the users who have them everywhere.
#[derive(Debug, Clone)]
pub struct FfzBadges<Set> {
    badges: HashMap<i64, FfzBadge<Set>>,
    users: HashMap<String, Vec<i64>>,
}

impl<Set> Default for FfzBadges<Set> {
    fn default() -> Self {
        Self {
            badges: HashMap::new(),
            users: HashMap::new(),
        }
    }
}

fn parse_color(color: &str) -> Rgba {
    let channel = |at: usize| {
        let digits = color.strip_prefix('#')?.get(at..at + 2)?;
        u8::from_str_radix(digits, 16).ok()
    };
    let color = match (channel(0), channel(2), channel(4)) {
        (Some(r), Some(g), Some(b)) => (r, g, b),
        _ => (0, 0, 0),
    };
    Rgba::new(color.0, color.1, color.2, 255)
}

impl<Set: PartialEq + Clone> FfzBadges<Set> {
    pub(crate) fn parse(answer: &Value, maker: &Maker<Set>) -> Self {
        let mut all = Self::default();
        for badge in list(&answer["badges"]) {
            let id = int(&badge["id"]);
            let size = (length(&badge["width"], 18), length(&badge["height"], 18));
            let name = format!("frankerfacez:{}", text(&badge["name"]));
            let emote = Emote {
                tooltip: Tooltip::from(text(&badge["title"])),
                ..Emote::new(name, maker.images(images(&badge["urls"], size)))
            };
            let color = parse_color(text(&badge["color"]));
            let emote = Arc::new(emote);
            all.badges.insert(id, FfzBadge { emote, color });
            for user in list(&answer["users"][id.to_string()]) {
                let user = user.as_i64().unwrap_or_default().to_string();
                let badges = all.users.entry(user).or_default();
                if !badges.contains(&id) {
                    badges.push(id);
                }
            }
        }
        all
    }

    /// The badges of a user, then those with the IDs in `of_channel`.
    pub fn of_user(&self, user_id: &str, of_channel: &[i64]) -> Vec<FfzBadge<Set>> {
        let everywhere = self.users.get(user_id).into_iter().flatten();
        let ids = everywhere.chain(of_channel);
        ids.filter_map(|id| self.badges.get(id).cloned()).collect()
    }
}
