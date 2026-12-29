// SPDX-License-Identifier: MIT
//! Twitch's badges. Ported from `src/providers/twitch/TwitchBadges.cpp` and `addTwitchBadgeSets` in
//! `TwitchChannel.cpp`.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use chat_model::emote::{Emote, EmotePtr};
use chat_util::aliases::Url;
use serde_json::Value;
use twitch_helix::BadgeSet;

use crate::images::{ImageUrl, image_urls};

/// The width and height at 1x.
const SIZE: u32 = 18;

/// Badges that all channels have, for when Twitch can't be asked.
const LOCAL_BADGES: &str = include_str!("../../../resources/twitch-badges.json");

/// Badges by their ID and version, of one channel or of all.
#[derive(Debug, Clone)]
pub struct TwitchBadges<Set> {
    sets: HashMap<String, BTreeMap<String, EmotePtr<Set>>>,
}

impl<Set> Default for TwitchBadges<Set> {
    fn default() -> Self {
        Self {
            sets: HashMap::new(),
        }
    }
}

impl<Set> TwitchBadges<Set> {
    /// The badges that Twitch gave. `make_images` makes an image set.
    pub fn new(sets: &[BadgeSet], make_images: &dyn Fn([ImageUrl; 3]) -> Set) -> Self {
        let mut badges = Self::default();
        for set in sets {
            for version in &set.versions {
                let urls = [
                    &*version.image_url_1x,
                    &*version.image_url_2x,
                    &*version.image_url_4x,
                ];
                let images = make_images(image_urls(urls, SIZE));
                let (title, url) = (&version.title, &version.click_url);
                badges.add(&set.set_id, &version.id, images, title, url);
            }
        }
        badges
    }

    /// The badges that come with the application (`loadLocalBadges`).
    pub fn local(make_images: &dyn Fn([ImageUrl; 3]) -> Set) -> Self {
        let mut badges = Self::default();
        let sets: Value = serde_json::from_str(LOCAL_BADGES).unwrap_or_default();
        for (set_id, versions) in sets.as_object().into_iter().flatten() {
            for version in versions.as_array().into_iter().flatten() {
                let text = |key: &str| version[key].as_str().unwrap_or_default();
                let urls = [1, 2, 3].map(|size| format!("{}{size}", text("image")));
                let images = make_images(image_urls([&urls[0], &urls[1], &urls[2]], SIZE));
                badges.add(set_id, text("id"), images, text("title"), text("url"));
            }
        }
        badges
    }

    fn add(&mut self, set_id: &str, version: &str, images: Set, title: &str, url: &str) {
        let mut badge = Emote::new("", images);
        badge.tooltip = title.into();
        badge.home_page = Url(url.to_owned());
        let set = self.sets.entry(set_id.to_owned()).or_default();
        set.insert(version.to_owned(), Arc::new(badge));
    }

    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.sets.is_empty()
    }

    /// The badge with this ID and version.
    pub fn get(&self, set_id: &str, version: &str) -> Option<&EmotePtr<Set>> {
        self.sets.get(set_id)?.get(version)
    }

    /// The badge for a name such as `subscriber/12` or `moderator`, of which the first version is
    /// taken (`getBadgeIcon`).
    pub fn by_name(&self, name: &str) -> Option<&EmotePtr<Set>> {
        let name = name.split(',').next().unwrap_or_default();
        let mut parts = name.split('/');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(set_id), Some(version), None) => self.get(set_id, version),
            (Some(set_id), ..) => self.sets.get(set_id)?.values().next(),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use twitch_helix::BadgeVersion;

    use super::*;

    #[test]
    fn local_badges() {
        let badges = TwitchBadges::local(&|urls| urls.map(|url| url.url));
        let moderator = badges.get("moderator", "1").unwrap();
        assert_eq!(moderator.tooltip.as_str(), "Moderator");
        assert!(moderator.images[2].ends_with('3'));
        assert!(Arc::ptr_eq(moderator, badges.by_name("moderator").unwrap()));
    }

    #[test]
    fn badges_by_name() {
        let version = |id: &str| BadgeVersion {
            id: id.into(),
            title: format!("version {id}"),
            ..BadgeVersion::default()
        };
        let set = BadgeSet {
            set_id: "subscriber".into(),
            versions: vec![version("12"), version("0")],
        };
        let badges = TwitchBadges::new(&[set], &|_| ());
        let title = |name| badges.by_name(name).map(|badge| badge.tooltip.as_str());
        assert_eq!(title("subscriber/12,vip/1"), Some("version 12"));
        assert_eq!(title("subscriber"), Some("version 0"));
        assert_eq!(title("subscriber/3"), None);
        assert_eq!(title("vip"), None);
    }
}
