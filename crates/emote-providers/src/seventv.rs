// SPDX-License-Identifier: MIT
//! 7TV's emotes and badges. Ported from `src/providers/seventv/SeventvEmotes.cpp` and
//! `SeventvBadges.cpp`.

pub mod events;
pub mod paints;
pub mod personal;

use std::sync::Arc;

use chat_model::emote::{Emote, EmoteMap, EmotePtr};
use chat_model::image_url::ImageUrl;
use chat_util::aliases::{EmoteAuthor, EmoteId, EmoteName, Tooltip, Url};
use chat_util::badge_registry::{BadgeFactory, BadgeUser};
use chat_util::helpers::html_escape;
use serde_json::Value;

use crate::badges::BadgeEmote;
use crate::images::{MakeImages, Maker, int, length, list, text};

/// The emote overlays the one before it (`SeventvActiveEmoteFlag::ZeroWidth`).
const ZERO_WIDTH: i64 = 1;
/// `SeventvEmoteFlag::ContentTwitchDisallowed`
const TWITCH_DISALLOWED: i64 = 1 << 24;
/// `SeventvEmoteSetFlag::Personal`
const PERSONAL_SET: i64 = 1 << 2;
/// `SeventvEmoteSetFlag::Commercial`
const COMMERCIAL_SET: i64 = 1 << 3;

/// Whether an emote set belongs to users, who have it in all channels: their own, or one that
/// comes with a subscription or an event.
pub(crate) fn is_personal(set: &Value) -> bool {
    int(&set["flags"]) & (PERSONAL_SET | COMMERCIAL_SET) != 0
}

/// Whose emotes they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmoteSetKind {
    /// Everybody's.
    Global,
    /// Those of a user, in all channels.
    Personal,
    /// Those of a channel.
    Channel,
}

/// The chat platform of a user or a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Platform {
    /// Twitch.
    Twitch,
    /// Kick.
    Kick,
}

impl Platform {
    /// Its name at 7TV.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Twitch => "TWITCH",
            Self::Kick => "KICK",
        }
    }
}

/// An account that belongs to a 7TV user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeventvUser {
    /// One at Twitch.
    Twitch {
        /// Its ID.
        id: String,
        /// Its login name.
        name: String,
    },
    /// One at Kick.
    Kick {
        /// Its ID.
        id: u64,
        /// Its name in lower case.
        name: String,
    },
}

impl SeventvUser {
    pub(crate) fn badge_user(&self) -> BadgeUser {
        match self {
            Self::Twitch { id, .. } => BadgeUser::Twitch(id.clone()),
            Self::Kick { id, .. } => BadgeUser::Kick(*id),
        }
    }
}

/// The settings that decide which emotes and images are used.
#[derive(Debug, Clone, Copy)]
pub(crate) struct EmoteRules {
    pub(crate) show_unlisted: bool,
    pub(crate) allow_avif: bool,
}

/// The images of an emote or a badge, or none if there are none of a known format.
fn images(data: &Value, use_static: bool, allow_avif: bool) -> Option<[ImageUrl; 3]> {
    let host = &data["host"];
    let base = text(&host["url"]);
    let files = list(&host["files"]);
    let has_avif = files.iter().any(|file| file["format"] == "AVIF");
    let format = if allow_avif && has_avif {
        "AVIF"
    } else {
        "WEBP"
    };

    let files = files.iter().filter(|file| file["format"] == format);
    let mut base_width = 0.0;
    let mut sizes = files.take(4).map(|file| {
        let width = file["width"].as_f64().unwrap_or_default();
        let scale = if base_width > 0.0 {
            base_width / width
        } else {
            base_width = width;
            1.0
        };
        let still = Some(text(&file["static_name"])).filter(|name| use_static && !name.is_empty());
        let name = still.unwrap_or_else(|| text(&file["name"]));
        ImageUrl {
            url: format!("https:{base}/{name}"),
            scale,
            expected_size: Some((length(&file["width"], 0), length(&file["height"], 16))),
        }
    });
    let first = sizes.next()?;
    let second = sizes.next().unwrap_or_default();
    // Other providers have 4x and not 3x, so 4x is better here too.
    let largest = sizes.last().unwrap_or_default();
    Some([first, second, largest])
}

fn tooltip(name: &str, base_name: Option<&str>, author: &str, kind: EmoteSetKind) -> Tooltip {
    let alias = base_name.map(|name| format!("Alias of {}<br>", html_escape(name)));
    let author = match author {
        "" => "&lt;deleted&gt;".to_owned(),
        author => html_escape(author),
    };
    Tooltip(format!(
        "{}<br>{}{kind:?} 7TV Emote<br>By: {author}",
        html_escape(name),
        alias.unwrap_or_default(),
    ))
}

fn is_visible(data: &Value, kind: EmoteSetKind, rules: EmoteRules) -> bool {
    let is_listed = data["listed"] == true || rules.show_unlisted;
    // Personal emotes need 7TV's approval.
    let is_allowed = kind != EmoteSetKind::Personal
        || list(&data["state"]).iter().any(|state| state == "PERSONAL");
    is_listed && is_allowed && int(&data["flags"]) & TWITCH_DISALLOWED == 0
}

/// Makes an emote of an entry of an emote set. None if it can't be shown.
fn make_emote<Set: PartialEq>(
    entry: &Value,
    kind: EmoteSetKind,
    rules: EmoteRules,
    maker: &Maker<Set>,
) -> Option<Emote<Set>> {
    let data = &entry["data"];
    if data.as_object().is_none_or(serde_json::Map::is_empty) || !is_visible(data, kind, rules) {
        return None;
    }
    let images = images(data, false, rules.allow_avif)?;
    let (id, name) = (text(&entry["id"]), text(&entry["name"]));
    let author = text(&data["owner"]["display_name"]);
    let base_name = Some(text(&data["name"])).filter(|base| *base != name);
    let tags = list(&data["tags"]).iter();
    Some(Emote {
        tooltip: tooltip(name, base_name, author, kind),
        home_page: Url(format!("https://7tv.app/emotes/{id}")),
        zero_width: int(&entry["flags"]) & ZERO_WIDTH != 0,
        id: EmoteId::from(id),
        author: EmoteAuthor::from(author),
        base_name: base_name.map(EmoteName::from),
        tags: tags.map(|tag| text(tag).to_owned()).collect(),
        ..Emote::new(name, maker.images(images))
    })
}

/// Reads the emotes of an emote set.
pub(crate) fn parse_emotes<Set: PartialEq>(
    set: &Value,
    kind: EmoteSetKind,
    rules: EmoteRules,
    maker: &Maker<Set>,
) -> EmoteMap<Set> {
    let emotes = list(&set["emotes"]).iter().filter_map(|entry| {
        let emote = make_emote(entry, kind, rules, maker)?;
        let (id, name) = (emote.id.0.clone(), emote.name.clone());
        Some((name, maker.shared(emote, &id)))
    });
    EmoteMap(emotes.collect())
}

/// Adds an emote that 7TV reported. None if it isn't shown.
pub(crate) fn add<Set: PartialEq + Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    entry: &Value,
    kind: EmoteSetKind,
    rules: EmoteRules,
    maker: &Maker<Set>,
) -> Option<EmotePtr<Set>> {
    let emote = Arc::new(make_emote(entry, kind, rules, maker)?);
    let map = &mut Arc::make_mut(emotes).0;
    map.insert(emote.name.clone(), emote.clone());
    Some(emote)
}

/// Gives an emote another name. None if there is no such emote.
pub(crate) fn rename<Set: Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    id: &str,
    new_name: &str,
    kind: EmoteSetKind,
) -> Option<EmotePtr<Set>> {
    let (_, old) = emotes.find_emote(new_name, id)?;
    let old = old.clone();
    let base_name = old.base_name.as_ref().unwrap_or(&old.name);
    let base_name = Some(base_name).filter(|base| {
        // Only an alias gets its first name back.
        old.base_name.is_none() || base.as_str() != new_name
    });
    let author = old.author.as_str();
    let emote = Arc::new(Emote {
        name: EmoteName::from(new_name),
        tooltip: tooltip(new_name, base_name.map(EmoteName::as_str), author, kind),
        base_name: base_name.cloned(),
        ..(*old).clone()
    });
    let map = &mut Arc::make_mut(emotes).0;
    map.remove(old.name.as_str());
    map.insert(emote.name.clone(), emote.clone());
    Some(emote)
}

/// Removes an emote, and returns it.
pub(crate) fn remove<Set: Clone>(
    emotes: &mut Arc<EmoteMap<Set>>,
    id: &str,
    name: &str,
) -> Option<EmotePtr<Set>> {
    let (name, _) = emotes.find_emote(name, id)?;
    let name = name.clone();
    Arc::make_mut(emotes).0.remove(name.as_str())
}

/// Makes 7TV's badges.
pub struct SeventvBadgeFactory<Set> {
    pub(crate) make_images: MakeImages<Set>,
    /// Whether badges are animated, and whether they may be AVIF images.
    pub(crate) rules: Box<dyn Fn() -> (bool, bool) + Send + Sync>,
}

impl<Set> BadgeFactory for SeventvBadgeFactory<Set> {
    type Badge = BadgeEmote<Set>;
    type Json = Value;

    fn id_for_badge(&self, badge: &Value) -> String {
        text(&badge["id"]).to_owned()
    }

    fn create_badge(&self, id: &str, badge: &Value) -> Option<BadgeEmote<Set>> {
        let (animated, allow_avif) = (self.rules)();
        let images = images(badge, !animated, allow_avif)?;
        // Filters know badges as `7tv:name`.
        let name = format!("7tv:{}", text(&badge["name"]));
        Some(BadgeEmote(Arc::new(Emote {
            tooltip: Tooltip::from(text(&badge["tooltip"])),
            id: EmoteId::from(id),
            ..Emote::new(name, (self.make_images)(images))
        })))
    }
}
