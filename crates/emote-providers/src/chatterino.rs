// SPDX-License-Identifier: MIT
//! Badges of people who helped Chatterino. Ported from
//! `src/providers/chatterino/ChatterinoBadges.cpp`.

use std::collections::HashMap;
use std::sync::Arc;

use chat_model::emote::{Emote, EmotePtr};
use chat_model::image_url::image_urls;
use chat_util::aliases::Tooltip;
use serde_json::Value;

use crate::images::{Maker, list, text};

/// The badges, and who has them.
#[derive(Debug, Clone)]
pub(crate) struct ChatterinoBadges<Set> {
    badges: Vec<EmotePtr<Set>>,
    /// The badge of a Twitch user, by its place in `badges`.
    twitch: HashMap<String, usize>,
    kick: HashMap<u64, usize>,
}

impl<Set> Default for ChatterinoBadges<Set> {
    fn default() -> Self {
        Self {
            badges: Vec::new(),
            twitch: HashMap::new(),
            kick: HashMap::new(),
        }
    }
}

impl<Set: PartialEq> ChatterinoBadges<Set> {
    pub(crate) fn parse(answer: &Value, maker: &Maker<Set>) -> Self {
        let mut all = Self::default();
        for (index, badge) in list(&answer["badges"]).iter().enumerate() {
            let urls = ["image1", "image2", "image3"].map(|key| text(&badge[key]));
            let tooltip = text(&badge["tooltip"]);
            all.badges.push(Arc::new(Emote {
                tooltip: Tooltip::from(tooltip),
                // The size is only a guess.
                ..Emote::new(
                    format!("chatterino:{tooltip}"),
                    maker.images(image_urls(urls, (18, 18))),
                )
            }));
            for user in list(&badge["users"]) {
                all.twitch.insert(text(user).to_owned(), index);
            }
        }
        all
    }

    pub(crate) fn of_twitch_user(&self, user_id: &str) -> Option<EmotePtr<Set>> {
        self.badges.get(*self.twitch.get(user_id)?).cloned()
    }

    pub(crate) fn of_kick_user(&self, user_id: u64) -> Option<EmotePtr<Set>> {
        self.badges.get(*self.kick.get(&user_id)?).cloned()
    }

    /// Gives a Kick account the badge that the same user has at Twitch.
    pub(crate) fn link_accounts(&mut self, twitch_id: &str, kick_id: u64) {
        if let Some(badge) = self.twitch.get(twitch_id) {
            self.kick.entry(kick_id).or_insert(*badge);
        }
    }
}
