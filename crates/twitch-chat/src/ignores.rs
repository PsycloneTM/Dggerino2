// SPDX-License-Identifier: MIT
//! Ignored phrases that replace text, with the emotes and GIFs of the message kept in place.
//! Ported from `processIgnorePhrases` in `src/controllers/ignores/IgnoreController.cpp`.

use chat_rules::ignores::{IgnorePhrase, Replacement, replace_phrases_with};
use pcre2::bytes::RegexBuilder;
use twitch_irc::{TwitchOccurrence, TwitchOccurrenceData};

/// Applies the replacing phrases to `content` and moves `occurrences` along. Those that a
/// replacement breaks are removed. `account_emote` gives the ID of an emote that the user can
/// send, by name: a replacement can add such emotes.
pub fn process_ignore_phrases(
    phrases: &[IgnorePhrase],
    content: &mut String,
    occurrences: &mut Vec<TwitchOccurrence>,
    account_emote: &dyn Fn(&str) -> Option<String>,
) {
    replace_phrases_with(phrases, content, &mut |replaced| {
        update_occurrences(&replaced, occurrences, account_emote);
    });
}

fn update_occurrences(
    replaced: &Replacement<'_>,
    occurrences: &mut Vec<TwitchOccurrence>,
    account_emote: &dyn Fn(&str) -> Option<String>,
) {
    let content = replaced.content;
    let (start, end) = replaced.range;
    let from = utf16_len(&content[..start]);
    let removed = utf16_len(replaced.removed);
    let inserted = utf16_len(&content[start..end]);

    let (outside, inside): (Vec<_>, Vec<_>) = occurrences.drain(..).partition(|item| {
        if item.start < from {
            item.start + item.length <= from
        } else {
            item.start >= from + removed
        }
    });
    *occurrences = outside;
    for item in occurrences.iter_mut() {
        if item.start >= from + removed {
            item.start = item.start - removed + inserted;
        }
    }

    // The new text and the words it touches.
    let words_start = content[..start].rfind(' ').map_or(0, |space| space + 1);
    let words_end = content[end..]
        .find(' ')
        .map_or(content.len(), |space| end + space);
    let words = &content[words_start..words_end];
    let words_from = utf16_len(&content[..words_start]);

    for mut item in inside {
        let TwitchOccurrenceData::Emote { name, .. } = &item.data else {
            continue;
        };
        if let Some((start, end)) = find_word(words, name) {
            item.start = words_from + utf16_len(&words[..start]);
            item.length = utf16_len(&words[start..end]);
            occurrences.push(item);
        }
    }

    let mut position = words_from;
    for word in words.split(' ') {
        let length = utf16_len(word);
        if !word.is_empty()
            && replaced.phrase.replacement().contains(word)
            && let Some(id) = account_emote(word)
        {
            occurrences.push(TwitchOccurrence {
                start: position,
                length,
                data: TwitchOccurrenceData::Emote {
                    id,
                    name: word.to_owned(),
                },
            });
        }
        position += length + 1;
    }
}

/// Where the emote `name` is in `text`. As in C++, the name is not escaped, so emotes such as
/// `:)` are not found again.
fn find_word(text: &str, name: &str) -> Option<(usize, usize)> {
    let regex = RegexBuilder::new()
        .utf(true)
        .ucp(true)
        .build(&format!(r"\b{name}\b"))
        .ok()?;
    let found = regex.find(text.as_bytes()).ok()??;
    Some((found.start(), found.end()))
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}
