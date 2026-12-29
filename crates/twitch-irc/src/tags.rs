// SPDX-License-Identifier: MIT
//! Parsers for Twitch's `badges`, `badge-info`, `emotes` and `gifs` tags. Ported from
//! `src/providers/twitch/TwitchIrc.{hpp,cpp}`.

use std::collections::HashMap;

use chat_model::message::TwitchBadge;
use chat_util::irc_helpers::slash_key_value;

use crate::{message::Tags, twitch_badge};

/// What stands at a [`TwitchOccurrence`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TwitchOccurrenceData {
    /// A Twitch emote.
    Emote {
        /// The Twitch emote ID.
        id: String,
        /// The emote's text in the message.
        name: String,
    },
    /// A GIF.
    Gif {
        /// The Giphy ID.
        id: String,
    },
}

/// An emote or GIF in a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwitchOccurrence {
    /// Start position in the message, in UTF-16 units.
    pub start: usize,
    /// Length of the occurrence, in UTF-16 units.
    pub length: usize,
    /// The emote or GIF.
    pub data: TwitchOccurrenceData,
}

/// Parses the `badge-info` tag, which maps badge names to a value.
///
/// `badge-info=subscriber/22` gives `{ subscriber => 22 }` (22 months subscribed).
pub fn parse_badge_info_tag(tags: &Tags) -> HashMap<String, String> {
    let mut info = HashMap::new();
    for badge in tags.get_or_empty("badge-info").split(',') {
        if !badge.is_empty() {
            let (key, value) = slash_key_value(badge);
            // Like C++ `emplace`: the first value stays.
            info.entry(key.to_owned())
                .or_insert_with(|| value.to_owned());
        }
    }
    info
}

/// Parses a `badges`-type tag, such as `broadcaster/1,subscriber/18`. Entries without a `/` are
/// skipped.
pub fn parse_badge_tag(tags: &Tags, tag_name: &str) -> Vec<TwitchBadge> {
    tags.get_or_empty(tag_name)
        .split(',')
        .filter_map(|badge| badge.split_once('/'))
        .map(|(key, value)| twitch_badge(key, value))
        .collect()
}

/// Finds the emotes and GIFs that the `emotes` and `gifs` tags name.
///
/// `content` may leave out the start of the original message, and `message_offset` is the number of
/// code points left out: 3 if the original was `@a foo` and `content` is `foo`. Twitch counts in
/// code points; the result is in UTF-16 units of `content`. Invalid ranges are skipped.
pub fn parse_twitch_occurrences(
    tags: &Tags,
    content: &str,
    message_offset: usize,
) -> Vec<TwitchOccurrence> {
    let emotes = tags.get_or_empty("emotes");
    let gifs = tags.get_or_empty("gifs");
    let mut out = Vec::new();
    if emotes.is_empty() && gifs.is_empty() {
        return out;
    }

    let positions = Positions::new(content, message_offset);
    if positions.utf16_len() > usize::from(u16::MAX) {
        return out;
    }

    // `<id>:<range>,<range>/<id>:<range>`
    for emote in emotes.split('/') {
        let Some((id, ranges)) = emote.split_once(':') else {
            continue;
        };
        for range in ranges.split(',').filter(|_| !ranges.is_empty()) {
            out.extend(
                positions.occurrence(range, |name| TwitchOccurrenceData::Emote {
                    id: id.to_owned(),
                    name: name.to_owned(),
                }),
            );
        }
    }

    // `<range>|<gif ID>|<gif URL>,...`
    for gif in gifs.split(',').filter(|_| !gifs.is_empty()) {
        let mut parts = gif.splitn(3, '|');
        match (parts.next(), parts.next(), parts.next()) {
            (Some(range), Some(id), Some(link)) if !link.is_empty() => {
                out.extend(
                    positions
                        .occurrence(range, |_| TwitchOccurrenceData::Gif { id: id.to_owned() }),
                );
            }
            _ => tracing::warn!(gif, "invalid gif"),
        }
    }
    out
}

/// Maps code point indices to positions in the message.
struct Positions<'a> {
    content: &'a str,
    offset: usize,
    /// `(byte, UTF-16 unit)` of each code point, then of the end.
    starts: Vec<(usize, usize)>,
}

impl<'a> Positions<'a> {
    fn new(content: &'a str, offset: usize) -> Self {
        let mut starts = Vec::with_capacity(content.len() + 1);
        let mut utf16 = 0;
        for (byte, c) in content.char_indices() {
            starts.push((byte, utf16));
            utf16 += c.len_utf16();
        }
        starts.push((content.len(), utf16));
        Self {
            content,
            offset,
            starts,
        }
    }

    fn utf16_len(&self) -> usize {
        self.starts.last().map_or(0, |end| end.1)
    }

    /// Reads an inclusive code point range, such as `0-4`.
    fn occurrence(
        &self,
        range: &str,
        data: impl FnOnce(&str) -> TwitchOccurrenceData,
    ) -> Option<TwitchOccurrence> {
        let found = self.resolve(range);
        if found.is_none() {
            tracing::debug!(
                range,
                offset = self.offset,
                "invalid or out of bounds range"
            );
        }
        let (text, start, length) = found?;
        Some(TwitchOccurrence {
            start,
            length,
            data: data(text),
        })
    }

    fn resolve(&self, range: &str) -> Option<(&'a str, usize, usize)> {
        let (from, to) = range.split_once('-')?;
        let from = usize::from(from.parse::<u16>().ok()?);
        let to = usize::from(to.parse::<u16>().ok()?);
        if from > to {
            return None;
        }
        let start = self.starts.get(from.checked_sub(self.offset)?)?;
        let end = self.starts.get(to.checked_sub(self.offset)? + 1)?;
        Some((self.content.get(start.0..end.0)?, start.1, end.1 - start.1))
    }
}
