// SPDX-License-Identifier: MIT
//! Cheermotes: words such as `Cheer100` that spend bits. Ported from `setCheerEmoteSets` and
//! `cheerEmote` in `src/providers/twitch/TwitchChannel.cpp`.

use std::sync::Arc;

use chat_model::color::Rgba;
use chat_model::emote::{Emote, EmotePtr};
use pcre2::bytes::{Regex, RegexBuilder};
use serde::Deserialize;

use crate::images::{ImageUrl, image_urls};
use crate::user_color::parse_color;

/// `BASE_BADGE_SIZE`
const IMAGE_SIZE: u32 = 18;

/// A cheermote as Twitch's API gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheermoteSet {
    /// What comes before the number, such as `Cheer`.
    pub prefix: String,
    /// The looks for different amounts.
    pub tiers: Vec<CheermoteTier>,
}

/// How a cheermote looks from some amount on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheermoteTier {
    /// The smallest amount.
    pub min_bits: i32,
    /// The amount as text.
    pub id: String,
    /// `#RRGGBB`
    pub color: String,
    /// The images.
    pub images: CheermoteThemes,
}

/// The images by theme. Only those for dark themes are used, as in C++.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheermoteThemes {
    /// For dark themes.
    pub dark: CheermoteImages,
}

/// The images of a cheermote.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheermoteImages {
    /// Moving.
    pub animated: CheermoteUrls,
    /// Still.
    #[serde(rename = "static")]
    pub still: CheermoteUrls,
}

/// The addresses of an image in three sizes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct CheermoteUrls {
    /// 1x
    #[serde(rename = "1")]
    pub x1: String,
    /// 2x
    #[serde(rename = "2")]
    pub x2: String,
    /// 4x
    #[serde(rename = "4")]
    pub x4: String,
}

/// One look of a cheermote.
#[derive(Debug)]
pub struct CheerEmote<Set> {
    /// The colour of the amount.
    pub color: Option<Rgba>,
    /// The smallest amount.
    pub min_bits: i32,
    /// The moving emote.
    pub animated: EmotePtr<Set>,
    /// The still emote.
    pub still: EmotePtr<Set>,
}

/// The cheermotes of a channel.
#[derive(Debug)]
pub struct CheerEmotes<Set> {
    /// The pattern of each cheermote and its looks, the most expensive first.
    sets: Vec<(Regex, Vec<CheerEmote<Set>>)>,
}

impl<Set> Default for CheerEmotes<Set> {
    fn default() -> Self {
        Self { sets: Vec::new() }
    }
}

impl<Set> CheerEmotes<Set> {
    /// `make_images` makes an image set.
    pub fn new(sets: &[CheermoteSet], make_images: &dyn Fn([ImageUrl; 3]) -> Set) -> Self {
        let make_emote = |tooltip: &str, urls: &CheermoteUrls| {
            let urls = image_urls([&urls.x1, &urls.x2, &urls.x4], IMAGE_SIZE);
            let mut emote = Emote::new("cheer emote", make_images(urls));
            emote.tooltip = tooltip.into();
            Arc::new(emote)
        };
        let sets = sets.iter().filter_map(|set| {
            // As in C++, the prefix is not escaped.
            let regex = RegexBuilder::new()
                .utf(true)
                .caseless(true)
                .build(&format!("^{}([1-9][0-9]*)$", set.prefix))
                .ok()?;
            let mut emotes: Vec<_> = set
                .tiers
                .iter()
                .map(|tier| {
                    let tooltip = format!("{}{}<br>Twitch Cheer Emote", set.prefix, tier.id);
                    CheerEmote {
                        color: parse_color(&tier.color),
                        min_bits: tier.min_bits,
                        animated: make_emote(&tooltip, &tier.images.dark.animated),
                        still: make_emote(&tooltip, &tier.images.dark.still),
                    }
                })
                .collect();
            emotes.sort_by_key(|emote| std::cmp::Reverse(emote.min_bits));
            Some((regex, emotes))
        });
        Self {
            sets: sets.collect(),
        }
    }

    /// The cheermote that `word` is, and its amount.
    pub fn find(&self, word: &str) -> Option<(&CheerEmote<Set>, i32)> {
        self.sets.iter().find_map(|(regex, emotes)| {
            let captures = regex.captures(word.as_bytes()).ok()??;
            let amount = std::str::from_utf8(captures.get(1)?.as_bytes()).ok()?;
            let amount = amount.parse().unwrap_or_default();
            let emote = emotes.iter().find(|emote| amount >= emote.min_bits)?;
            Some((emote, amount))
        })
    }

    /// Like [`Self::find`] for a message with only `bits_left` to spend. The C++ takes that off a
    /// larger amount again and again until the rest fits.
    pub fn find_within(&self, word: &str, bits_left: i32) -> Option<(&CheerEmote<Set>, i32)> {
        let (emote, amount) = self.find(word)?;
        if bits_left <= 0 {
            return None;
        }
        if amount <= bits_left {
            return Some((emote, amount));
        }
        let rest = match amount % bits_left {
            0 => bits_left,
            rest => rest,
        };
        let prefix = word.trim_end().strip_suffix(&amount.to_string())?;
        self.find(&format!("{prefix}{rest}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cheermotes() -> CheerEmotes<()> {
        let tier = |min_bits| CheermoteTier {
            min_bits,
            ..CheermoteTier::default()
        };
        let set = CheermoteSet {
            prefix: "Cheer".to_owned(),
            tiers: vec![tier(1), tier(1000), tier(100)],
        };
        CheerEmotes::new(&[set], &|_| ())
    }

    #[test]
    fn finds_the_look_for_the_amount() {
        let cheermotes = cheermotes();
        let find = |word| {
            cheermotes
                .find(word)
                .map(|(e, amount)| (e.min_bits, amount))
        };
        assert_eq!(find("cheer99"), Some((1, 99)));
        assert_eq!(find("Cheer100"), Some((100, 100)));
        assert_eq!(find("CHEER5000"), Some((1000, 5000)));
        for word in [
            "Cheer",
            "Cheer0",
            "Cheer01",
            "aCheer1",
            "Cheer1a",
            "Cheer99999999999",
        ] {
            assert_eq!(find(word), None, "{word}");
        }
    }

    #[test]
    fn amounts_are_cut_to_the_bits_left() {
        let cheermotes = cheermotes();
        let find = |word, left| {
            cheermotes
                .find_within(word, left)
                .map(|(e, amount)| (e.min_bits, amount))
        };
        assert_eq!(find("Cheer100", 100), Some((100, 100)));
        assert_eq!(find("Cheer100", 5), Some((1, 5)));
        assert_eq!(find("Cheer7", 5), Some((1, 2)));
        // Would take the C++ two billion steps.
        assert_eq!(find("Cheer2000000000", 1), Some((1, 1)));
        assert_eq!(find("Cheer1", 0), None);
    }
}
