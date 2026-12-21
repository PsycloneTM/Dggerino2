// SPDX-License-Identifier: MIT
//! The emoji set (C++ `providers/emoji/Emojis`, `EmojiStyle`).
//!
//! Loads the emoji table (`data/emoji.json`, the emoji-data-source JSON, see
//! `data/emoji-data-source.txt` for its licence), finds emoji in message text and turns `:short
//! codes:` into emoji. Every emoji has an [`Emote`] whose image comes from the CDN of the chosen
//! emoji set (Twitter, Facebook, Apple or Google).
//!
//! Text is UTF-8 here, so all positions are byte offsets; C++ used UTF-16 offsets.

use std::collections::HashMap;
use std::fmt;

use bitflags::bitflags;
use chat_model::emote::{Emote, EmotePtr};
use chat_util::aliases::{Tooltip, Url};
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};

use crate::image::Image;
use crate::image_set::ImageSet;

/// The emoji table that ships with the client.
const EMBEDDED_EMOJI_JSON: &str = include_str!("../data/emoji.json");

/// The emoji set used when the setting names none we know (and for emoji the set lacks).
const FALLBACK_SET_NAME: &str = "Twitter";

/// A look of the emoji images (C++ `EmojiStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EmojiStyle {
    /// Twemoji.
    Twitter,
    /// Facebook.
    Facebook,
    /// Apple.
    Apple,
    /// Google.
    Google,
}

impl EmojiStyle {
    /// The style called `name`, ignoring case.
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Twitter, Self::Facebook, Self::Apple, Self::Google]
            .into_iter()
            .find(|style| style.name().eq_ignore_ascii_case(name))
    }

    /// The name used in settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Twitter => "Twitter",
            Self::Facebook => "Facebook",
            Self::Apple => "Apple",
            Self::Google => "Google",
        }
    }

    fn flag(self) -> EmojiStyles {
        match self {
            Self::Twitter => EmojiStyles::TWITTER,
            Self::Facebook => EmojiStyles::FACEBOOK,
            Self::Apple => EmojiStyles::APPLE,
            Self::Google => EmojiStyles::GOOGLE,
        }
    }

    /// Where the 64px images of this style live.
    fn url_prefix(self) -> &'static str {
        match self {
            Self::Twitter => "https://pajbot.com/static/emoji-v2/img/twitter/64/",
            Self::Facebook => "https://pajbot.com/static/emoji-v2/img/facebook/64/",
            Self::Apple => "https://pajbot.com/static/emoji-v2/img/apple/64/",
            Self::Google => "https://pajbot.com/static/emoji-v2/img/google/64/",
        }
    }
}

bitflags! {
    /// The styles that have an image for an emoji.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct EmojiStyles: u8 {
        /// Has a Twitter image.
        const TWITTER = 1 << 0;
        /// Has a Facebook image.
        const FACEBOOK = 1 << 1;
        /// Has an Apple image.
        const APPLE = 1 << 2;
        /// Has a Google image.
        const GOOGLE = 1 << 3;
    }
}

/// One emoji.
#[derive(Debug, Clone)]
pub struct EmojiData {
    /// The emoji itself (the fully qualified sequence).
    pub value: String,
    /// The non-qualified sequence, if the emoji has one.
    pub non_qualified: Option<String>,
    /// The code points, like `204e-50a2`.
    pub unified_code: String,
    /// The non-qualified code points (empty if none).
    pub non_qualified_code: String,
    /// Names, like `thinking`.
    pub short_codes: Vec<String>,
    /// Category, like `Smileys & Emotion`.
    pub category: String,
    /// The styles that have an image.
    pub capabilities: EmojiStyles,
    /// The emote that shows the emoji.
    pub emote: Option<EmotePtr<ImageSet>>,
}

/// A piece of parsed text.
#[derive(Debug, Clone)]
pub enum EmojiPart<'a> {
    /// An emoji.
    Emote(EmotePtr<ImageSet>),
    /// Text between emoji.
    Text(&'a str),
}

/// Why the emoji table could not be loaded.
#[derive(Debug)]
pub enum EmojiError {
    /// The JSON is malformed.
    Json(serde_json::Error),
}

impl fmt::Display for EmojiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(error) => write!(f, "emoji JSON parse error: {error}"),
        }
    }
}

impl std::error::Error for EmojiError {}

/// An object's entries in file order (`serde_json::Map` sorts them without its `preserve_order`
/// feature, and the order of the skin variations decides the order of the emoji list).
#[derive(Debug, Default)]
struct OrderedMap(Vec<(String, RawEmoji)>);

impl<'de> Deserialize<'de> for OrderedMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor;
        impl<'de> Visitor<'de> for MapVisitor {
            type Value = OrderedMap;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an object of emoji variations")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<OrderedMap, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = map.next_entry::<String, RawEmoji>()? {
                    entries.push(entry);
                }
                Ok(OrderedMap(entries))
            }
        }
        deserializer.deserialize_map(MapVisitor)
    }
}

/// One entry of `emoji.json` (or one of its skin variations, which have fewer fields).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct RawEmoji {
    unified: Option<String>,
    non_qualified: Option<String>,
    short_names: Vec<String>,
    category: Option<String>,
    has_img_apple: bool,
    has_img_google: bool,
    has_img_twitter: bool,
    has_img_facebook: bool,
    skin_variations: Option<OrderedMap>,
}

fn tone_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "1F3FB" => "tone1",
        "1F3FC" => "tone2",
        "1F3FD" => "tone3",
        "1F3FE" => "tone4",
        "1F3FF" => "tone5",
        _ => return None,
    })
}

/// `"1F3FB-1F3FC"` becomes `"tone1-tone2"`. Unknown codes are skipped.
fn tone_names(tones: &str) -> String {
    tones
        .split('-')
        .filter_map(tone_name)
        .collect::<Vec<_>>()
        .join("-")
}

/// `"1F9D1-200D-1F4BB"` becomes the string of those code points.
fn parse_code_points(code: &str) -> Option<String> {
    code.split('-')
        .map(|part| u32::from_str_radix(part, 16).ok().and_then(char::from_u32))
        .collect()
}

/// Builds an emoji from its JSON. `short_code` replaces the JSON's `short_names`. `None` if the
/// entry has no usable code points (C++ would leave a half-filled emoji and crash later).
fn parse_emoji(raw: &RawEmoji, short_code: Option<String>) -> Option<EmojiData> {
    let unified_code = raw.unified.clone().filter(|code| !code.is_empty())?;
    let short_codes = match short_code {
        Some(code) if !code.is_empty() => vec![code],
        _ => raw.short_names.clone(),
    };
    let Some(value) = parse_code_points(&unified_code) else {
        tracing::warn!(?short_codes, "failed to parse emoji");
        return None;
    };
    let non_qualified_code = raw.non_qualified.clone().unwrap_or_default();
    let non_qualified = if non_qualified_code.is_empty() {
        None
    } else if let Some(text) = parse_code_points(&non_qualified_code) {
        Some(text)
    } else {
        tracing::warn!(?short_codes, "failed to parse emoji non-qualified form");
        return None;
    };

    let mut capabilities = EmojiStyles::empty();
    capabilities.set(EmojiStyles::APPLE, raw.has_img_apple);
    capabilities.set(EmojiStyles::GOOGLE, raw.has_img_google);
    capabilities.set(EmojiStyles::TWITTER, raw.has_img_twitter);
    capabilities.set(EmojiStyles::FACEBOOK, raw.has_img_facebook);

    Some(EmojiData {
        value,
        non_qualified,
        unified_code,
        non_qualified_code,
        short_codes,
        category: raw.category.clone().unwrap_or_default(),
        capabilities,
        emote: None,
    })
}

/// All emoji, with lookup by character and by short code.
#[derive(Debug, Default)]
pub struct Emojis {
    emojis: Vec<EmojiData>,
    /// Every short code, sorted.
    short_codes: Vec<String>,
    /// Short code (like `sunglasses`) to index into `emojis`.
    by_short_code: HashMap<String, usize>,
    /// First character of the emoji to the indices of the emoji that start with it, longest
    /// first.
    by_first_char: HashMap<char, Vec<usize>>,
}

impl Emojis {
    /// The emoji table that ships with the client, using the Twitter set.
    pub fn embedded() -> Result<Self, EmojiError> {
        Self::from_json(EMBEDDED_EMOJI_JSON)
    }

    /// Loads an `emoji.json`, using the Twitter set.
    pub fn from_json(json: &str) -> Result<Self, EmojiError> {
        let raw: Vec<RawEmoji> = serde_json::from_str(json).map_err(EmojiError::Json)?;
        let mut emojis = Self::default();
        for entry in &raw {
            let Some(emoji) = parse_emoji(entry, None) else {
                continue;
            };
            let base_short_code = emoji.short_codes.first().cloned();
            let category = emoji.category.clone();
            emojis.add(emoji);

            let (Some(variations), Some(base_short_code)) =
                (&entry.skin_variations, base_short_code)
            else {
                continue;
            };
            for (tones, variation) in &variations.0 {
                let names = tone_names(tones);
                if names.is_empty() {
                    tracing::debug!(tones, "tone has no name");
                    continue;
                }
                let short_code = format!("{base_short_code}_{names}");
                let Some(mut emoji) = parse_emoji(variation, Some(short_code)) else {
                    continue;
                };
                // Emoji variations do not have a category: inherit it from the original.
                emoji.category.clone_from(&category);
                emojis.add(emoji);
            }
        }
        emojis.sort();
        emojis.set_emoji_set(FALLBACK_SET_NAME);
        Ok(emojis)
    }

    fn add(&mut self, emoji: EmojiData) {
        let index = self.emojis.len();
        for code in &emoji.short_codes {
            self.by_short_code.insert(code.clone(), index);
            self.short_codes.push(code.clone());
        }
        if let Some(first) = emoji.value.chars().next() {
            self.by_first_char.entry(first).or_default().push(index);
        }
        self.emojis.push(emoji);
    }

    fn sort(&mut self) {
        for indices in self.by_first_char.values_mut() {
            // longest first (stable, so equal lengths keep the file order)
            indices.sort_by_key(|&index| {
                std::cmp::Reverse(self.emojis[index].value.encode_utf16().count())
            });
        }
        self.short_codes.sort();
    }

    /// Makes the emote of every emoji for the emoji set called `set_name` (case-insensitive;
    /// unknown names use the Google capabilities and the Twitter images). Emoji the set has no
    /// image for use the Twitter image.
    pub fn set_emoji_set(&mut self, set_name: &str) {
        let wanted = EmojiStyle::from_name(set_name);
        let capability = wanted.unwrap_or(EmojiStyle::Google).flag();
        for emoji in &mut self.emojis {
            // Both Twitter/Twemoji and Google have all images
            let style = match wanted {
                Some(style) if emoji.capabilities.contains(capability) => style,
                _ => EmojiStyle::Twitter,
            };
            let url = format!(
                "{}{}.png",
                style.url_prefix(),
                emoji.unified_code.to_lowercase()
            );
            let images =
                ImageSet::from_image(Image::from_url(&Url::from(url), 0.35, Some((64, 64))));
            let mut emote = Emote::new(emoji.value.as_str(), images);
            let short_code = emoji.short_codes.first().map_or("", String::as_str);
            emote.tooltip = Tooltip::from(format!(":{short_code}:<br/>Emoji"));
            emoji.emote = Some(std::sync::Arc::new(emote));
        }
    }

    /// Every emoji, in table order (skin variations right after their base emoji).
    pub fn emojis(&self) -> &[EmojiData] {
        &self.emojis
    }

    /// Every short code, sorted.
    pub fn short_codes(&self) -> &[String] {
        &self.short_codes
    }

    /// The emoji with the short code `code` (without colons), case-sensitive.
    pub fn by_short_code(&self, code: &str) -> Option<&EmojiData> {
        self.by_short_code
            .get(code)
            .map(|&index| &self.emojis[index])
    }

    /// The length in bytes of the emoji that `text` starts with, and its index.
    fn match_at(&self, text: &str) -> Option<(usize, usize)> {
        let first = text.chars().next()?;
        for &index in self.by_first_char.get(&first)? {
            let emoji = &self.emojis[index];
            if text.starts_with(&emoji.value) {
                return Some((index, emoji.value.len()));
            }
            if let Some(non_qualified) = &emoji.non_qualified {
                // This relies on the non-qualified string starting with the same character as
                // the value.
                if text.starts_with(non_qualified.as_str()) {
                    return Some((index, non_qualified.len()));
                }
            }
        }
        None
    }

    /// Splits `text` into emoji and the text between them.
    pub fn parse<'a>(&self, text: &'a str) -> Vec<EmojiPart<'a>> {
        let mut result = Vec::new();
        let mut last_end = 0;
        let mut position = 0;
        while position < text.len() {
            let rest = &text[position..];
            let Some(char_len) = rest.chars().next().map(char::len_utf8) else {
                break;
            };
            let matched = self
                .match_at(rest)
                .and_then(|(index, len)| Some((self.emojis[index].emote.clone()?, len)));
            let Some((emote, len)) = matched else {
                position += char_len;
                continue;
            };
            if position > last_end {
                // characters in between emoji
                result.push(EmojiPart::Text(&text[last_end..position]));
            }
            result.push(EmojiPart::Emote(emote));
            position += len;
            last_end = position;
        }
        if last_end < text.len() {
            result.push(EmojiPart::Text(&text[last_end..]));
        }
        result
    }

    /// Replaces every known `:short_code:` with its emoji. The match is case-insensitive.
    ///
    /// A short code is a colon, one or more of `-`, `+` and ASCII word characters, and a colon,
    /// with no word character right before the first or right after the last colon (C++:
    /// `(?<!\w):(?:[-+\w]+):(?!\w)`).
    pub fn replace_short_codes(&self, text: &str) -> String {
        let bytes = text.as_bytes();
        let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
        let is_code_byte = |b: u8| is_word(b) || b == b'-' || b == b'+';

        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b':' && (i == 0 || !is_word(bytes[i - 1])) {
                let mut j = i + 1;
                while j < bytes.len() && is_code_byte(bytes[j]) {
                    j += 1;
                }
                let closes = j > i + 1
                    && bytes.get(j) == Some(&b':')
                    && bytes.get(j + 1).is_none_or(|&b| !is_word(b));
                if closes {
                    let name = text[i + 1..j].to_lowercase();
                    if let Some(emoji) = self.by_short_code(&name) {
                        out.push_str(&text[copied..i]);
                        out.push_str(&emoji.value);
                        copied = j + 1;
                    }
                    // the next match starts after this one, known or not
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        out.push_str(&text[copied..]);
        out
    }
}
