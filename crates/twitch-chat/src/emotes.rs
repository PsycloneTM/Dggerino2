// SPDX-License-Identifier: MIT
//! Twitch's emotes and those that the user can send. Ported from
//! `src/providers/twitch/TwitchEmotes.cpp` and `reloadEmotes` in `TwitchAccount.cpp`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use chat_model::emote::{Emote, EmoteMap, EmotePtr};
use chat_util::helpers::html_escape;
use twitch_helix::ChannelEmote;

use crate::images::ImageUrl;

/// The size of most emotes at 1x.
const DEFAULT_SIZE: (u32, u32) = (28, 28);

/// The sizes at 1x of the emotes that differ. Their 3x images are three times as large, not four.
const SIZES: &[((u32, u32), &[u32])] = &[
    ((18, 27), &[50]),
    ((19, 27), &[22, 41]),
    (
        (20, 18),
        &[
            483,
            489,
            490,
            491,
            492,
            493,
            494,
            495,
            496,
            497,
            498,
            499,
            500,
            501,
            555_555_660,
            555_555_662,
            555_555_663,
            555_555_664,
            555_555_666,
            555_555_667,
            555_555_668,
            555_555_670,
            555_555_671,
            555_555_672,
            555_555_674,
            555_555_675,
            555_555_676,
            555_555_678,
            555_555_679,
            555_555_680,
            555_555_681,
            555_555_682,
            555_555_688,
            555_555_701,
        ],
    ),
    ((20, 22), &[484]),
    ((20, 27), &[17, 18, 26, 66]),
    ((20, 30), &[354, 1896]),
    ((20, 42), &[487]),
    (
        (21, 18),
        &[
            433,
            434,
            436,
            439,
            441,
            443,
            444,
            445,
            555_555_601,
            555_555_603,
            555_555_604,
            555_555_605,
            555_555_607,
            555_555_608,
            555_555_611,
            555_555_612,
            555_555_613,
            555_555_614,
            555_555_622,
            555_555_623,
            555_555_624,
            555_555_625,
            555_555_627,
            555_555_628,
            555_555_629,
            555_555_632,
            555_555_633,
            555_555_634,
            555_555_635,
            555_555_636,
            555_555_638,
            555_555_640,
            555_555_641,
            555_555_642,
            555_555_643,
            555_555_644,
        ],
    ),
    ((21, 27), &[15, 32, 40]),
    ((21, 28), &[34]),
    ((21, 30), &[73]),
    ((22, 27), &[16]),
    ((22, 30), &[360, 1899]),
    ((23, 30), &[92]),
    (
        (24, 18),
        &[
            1,
            2,
            3,
            4,
            5,
            6,
            7,
            8,
            9,
            10,
            11,
            12,
            13,
            14,
            555_555_557,
            555_555_558,
            555_555_559,
            555_555_560,
            555_555_561,
            555_555_562,
            555_555_563,
            555_555_564,
            555_555_565,
            555_555_566,
            555_555_567,
            555_555_568,
            555_555_569,
            555_555_570,
            555_555_571,
            555_555_572,
            555_555_573,
            555_555_574,
            555_555_575,
            555_555_576,
            555_555_577,
            555_555_578,
            555_555_579,
            555_555_580,
            555_555_581,
            555_555_582,
            555_555_583,
            555_555_584,
            555_555_585,
            555_555_586,
            555_555_587,
            555_555_588,
            555_555_589,
            555_555_590,
            555_555_591,
            555_555_592,
            555_555_593,
            555_555_594,
            555_555_595,
            555_555_596,
            555_555_597,
            555_555_598,
            555_555_599,
            555_555_600,
        ],
    ),
    ((24, 24), &[46, 47]),
    ((24, 28), &[1901]),
    ((24, 30), &[74, 87, 244, 1904, 1906]),
    ((25, 28), &[25]),
    ((25, 32), &[33]),
    ((26, 28), &[1898]),
    ((27, 18), &[485]),
    ((27, 28), &[49106]),
    ((27, 29), &[1902]),
    ((27, 42), &[486]),
    ((28, 30), &[357]),
    ((29, 24), &[488]),
    ((29, 27), &[30]),
    ((32, 32), &[52]),
    ((33, 30), &[1900]),
    ((36, 30), &[36, 86]),
    ((39, 27), &[28]),
    ((40, 30), &[65]),
    ((41, 28), &[69]),
];

/// Emotes of the usual size whose 3x images are three times as large.
const THREE_TIMES: &[u32] = &[245, 973, 22639];

/// Emotes whose 3x images are 14/3 times as large.
const HEARTS: &[u32] = &[9, 555_555_584];

/// The size at 1x, and how much larger the 3x image is.
fn size(id: &str) -> ((u32, u32), f64) {
    let Ok(id) = id.parse::<u32>() else {
        return (DEFAULT_SIZE, 4.0);
    };
    let known = SIZES.iter().find(|(_, ids)| ids.contains(&id));
    let factor = if HEARTS.contains(&id) {
        14.0 / 3.0
    } else if known.is_some() || THREE_TIMES.contains(&id) {
        3.0
    } else {
        4.0
    };
    (known.map_or(DEFAULT_SIZE, |(size, _)| *size), factor)
}

fn image_urls(id: &str) -> [ImageUrl; 3] {
    let ((width, height), factor) = size(id);
    [("1.0", 1.0), ("2.0", 2.0), ("3.0", factor)].map(|(name, factor)| {
        let scaled = |length: u32| (f64::from(length) * factor).round() as u32;
        ImageUrl {
            url: format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/{name}"),
            scale: 1.0 / factor,
            expected_size: Some((scaled(width), scaled(height))),
        }
    })
}

/// The name to type for an emote that Twitch names by a pattern (`cleanUpEmoteCode`).
pub fn clean_up_emote_code(code: &str) -> &str {
    match code {
        r"[oO](_|\.)[oO]" => "O_o",
        r"\&gt\;\(" => ">(",
        r"\&lt\;3" => "<3",
        r"\:-?(o|O)" => ":O",
        r"\:-?(p|P)" => ":P",
        r"\:-?[\\/]" => ":/",
        r"\:-?[z|Z|\|]" => ":Z",
        r"\:-?\(" => ":(",
        r"\:-?\)" => ":)",
        r"\:-?D" => ":D",
        r"\;-?(p|P)" => ";P",
        r"\;-?\)" => ";)",
        r"R-?\)" => "R)",
        r"B-?\)" => "B)",
        _ => code,
    }
}

/// Twitch's emotes, each made once while it is in use.
#[derive(Debug)]
pub struct TwitchEmotes<Set> {
    cache: Mutex<HashMap<String, Weak<Emote<Set>>>>,
}

impl<Set> Default for TwitchEmotes<Set> {
    fn default() -> Self {
        Self {
            cache: Mutex::default(),
        }
    }
}

impl<Set> TwitchEmotes<Set> {
    /// The emote with this ID (`getOrCreateEmote`). `make_images` makes an image set.
    pub fn get(
        &self,
        id: &str,
        name: &str,
        make_images: &dyn Fn([ImageUrl; 3]) -> Set,
    ) -> EmotePtr<Set> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(emote) = cache.get(id).and_then(Weak::upgrade) {
            return emote;
        }
        let name = clean_up_emote_code(name);
        let mut emote = Emote::new(name, make_images(image_urls(id)));
        emote.tooltip = format!("{}<br>Twitch Emote", html_escape(name)).into();
        emote.id = id.into();
        let emote = Arc::new(emote);
        cache.insert(id.to_owned(), Arc::downgrade(&emote));
        emote
    }
}

/// The emotes of one owner that the user can send.
#[derive(Debug, Clone)]
pub struct TwitchEmoteSet<Set> {
    /// The channel's ID, or `None` for Twitch's own emotes.
    pub owner_id: Option<String>,
    /// The emotes.
    pub emotes: EmoteMap<Set>,
    /// Whether they were earned with bits.
    pub is_bits: bool,
    /// Whether they were earned with a subscription or bits.
    pub is_sub_like: bool,
}

impl<Set> TwitchEmoteSet<Set> {
    /// The heading for these emotes, given the owner's name if it is known.
    pub fn title(&self, owner_name: &str) -> String {
        if owner_name.is_empty() {
            "Twitch".to_owned()
        } else if self.is_bits {
            format!("{owner_name} (Bits)")
        } else {
            owner_name.to_owned()
        }
    }
}

/// The emotes that the user can send.
#[derive(Debug, Clone)]
pub struct AccountEmotes<Set> {
    /// By set.
    pub sets: HashMap<String, TwitchEmoteSet<Set>>,
    /// All of them.
    pub emotes: EmoteMap<Set>,
}

impl<Set> Default for AccountEmotes<Set> {
    fn default() -> Self {
        Self {
            sets: HashMap::new(),
            emotes: EmoteMap::default(),
        }
    }
}

impl<Set> AccountEmotes<Set> {
    /// Adds an emote unless there is one with its name. `make` makes it from its ID and name.
    pub fn add(&mut self, emote: &ChannelEmote, make: &dyn Fn(&str, &str) -> EmotePtr<Set>) {
        let made = make(&emote.id, &emote.name);
        if self.emotes.0.contains_key(made.name.as_str()) {
            return;
        }
        self.emotes.0.insert(made.name.clone(), Arc::clone(&made));
        let (set_id, is_bits, is_sub_like) = set_of(emote);
        let set = self.sets.entry(set_id).or_insert_with(|| TwitchEmoteSet {
            owner_id: is_sub_like.then(|| emote.owner_id.clone()),
            emotes: EmoteMap::default(),
            is_bits,
            is_sub_like,
        });
        set.emotes.0.insert(made.name.clone(), made);
    }
}

/// The set that an emote is shown in, whether that is for bits, and whether for bits or a
/// subscription (`getTwitchEmoteSetMeta`).
pub fn set_of(emote: &ChannelEmote) -> (String, bool, bool) {
    let owned = !(emote.owner_id.is_empty() && emote.set_id.is_empty());
    match emote.kind.as_str() {
        "bitstier" => (format!("x-c2-b-{}", emote.owner_id), true, true),
        "subscriptions" | "follower" if owned => {
            (format!("x-c2-s-{}", emote.owner_id), false, true)
        }
        _ => ("x-c2-globals".to_owned(), false, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(id: &str) -> Vec<(f64, (u32, u32))> {
        let urls = image_urls(id).into_iter();
        urls.map(|url| (url.scale, url.expected_size.unwrap_or_default()))
            .collect()
    }

    #[test]
    fn sizes() {
        let usual = [(1.0, (28, 28)), (0.5, (56, 56)), (0.25, (112, 112))];
        assert_eq!(urls("emotesv2_abc"), usual);
        let third = 1.0 / 3.0;
        assert_eq!(
            urls("25"),
            [(1.0, (25, 28)), (0.5, (50, 56)), (third, (75, 84))]
        );
        assert_eq!(urls("245")[2], (third, (84, 84)));
        assert_eq!(urls("9")[2].1, (112, 84));
        assert_eq!(SIZES.iter().map(|(_, ids)| ids.len()).sum::<usize>(), 173);
    }

    #[test]
    fn emotes_are_shared_while_in_use() {
        let emotes = TwitchEmotes::default();
        let get = || emotes.get("9", r"\&lt\;3", &|urls| urls[0].url.clone());
        let heart = get();
        assert_eq!(heart.name.as_str(), "<3");
        assert_eq!(heart.tooltip.as_str(), "&lt;3<br>Twitch Emote");
        let url = "https://static-cdn.jtvnw.net/emoticons/v2/9/default/dark/1.0";
        assert_eq!(heart.images, url);
        assert!(Arc::ptr_eq(&heart, &get()));
    }

    #[test]
    fn sets_of_the_account() {
        let emote = |id: &str, kind: &str, owner: &str| ChannelEmote {
            id: id.into(),
            name: format!("Emote{id}"),
            kind: kind.into(),
            set_id: String::new(),
            owner_id: owner.into(),
        };
        let cache = TwitchEmotes::default();
        let mut account = AccountEmotes::default();
        for one in [
            emote("1", "globals", "0"),
            emote("2", "subscriptions", "7"),
            emote("3", "follower", "7"),
            emote("4", "bitstier", "7"),
            emote("5", "subscriptions", ""),
            emote("2", "bitstier", "8"),
        ] {
            account.add(&one, &|id, name| cache.get(id, name, &|_| ()));
        }
        assert_eq!(account.emotes.0.len(), 5);
        let mut sets: Vec<_> = account.sets.iter().collect();
        sets.sort_by_key(|(id, _)| *id);
        let sets = sets.iter().map(|(id, set)| {
            let title = set.title(set.owner_id.as_deref().unwrap_or_default());
            (id.as_str(), title, set.emotes.0.len())
        });
        assert_eq!(
            sets.collect::<Vec<_>>(),
            [
                ("x-c2-b-7", "7 (Bits)".to_owned(), 1),
                ("x-c2-globals", "Twitch".to_owned(), 2),
                ("x-c2-s-7", "7".to_owned(), 2),
            ]
        );
    }
}
