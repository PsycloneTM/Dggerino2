// SPDX-License-Identifier: MIT
//! Completion in the destiny.gg input box: Tab completes a word to an emote or to a user, and
//! `:` or `@` opens a list of names to pick from.
//!
//! Ported from the destiny.gg path of `src/controllers/completion/` and the Tab handling of
//! `src/widgets/helper/ResizingTextEdit.cpp`.

use std::ops::Range;

use chat_rules::completion::{
    EmoteItem, TabSettings, UserItem, classic_emotes, matching_users, smart_emotes, tab_completions,
};

/// The settings that change what completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// `/behaviour/autocompletion/prefixOnlyCompletion`: emotes must start with the word.
    pub prefix_only: bool,
    /// `/experiments/useSmartEmoteCompletion`: capitals narrow the search and change the order.
    pub smart: bool,
    /// `/behaviour/autocompletion/emoteCompletionWithColon`: `:` opens the list of emotes.
    pub colon_popup: bool,
    /// `/behaviour/autocompletion/showUsernameCompletionMenu`: `@` opens the list of users.
    pub user_popup: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prefix_only: true,
            smart: false,
            colon_popup: true,
            user_popup: true,
        }
    }
}

/// A completion in progress: each further Tab swaps in the next candidate.
#[derive(Debug, Clone)]
pub struct Cycle {
    candidates: Vec<String>,
    index: usize,
    /// The bytes of the text that the next candidate replaces.
    range: Range<usize>,
    /// The text as the last replacement left it, to notice that the person has typed since.
    text: String,
}

impl Cycle {
    /// Starts completing the word before `cursor` (a byte offset). `None` if nothing fits.
    #[must_use]
    pub fn start(
        text: &str,
        cursor: usize,
        emotes: &[&str],
        nicks: &[&str],
        options: Options,
    ) -> Option<Self> {
        let before = text.get(..cursor)?;
        // One space after the word belongs to it, as in the C++.
        let end = before.strip_suffix(' ').map_or(cursor, str::len);
        let start = before[..end]
            .char_indices()
            .rev()
            .find(|(_, c)| c.is_whitespace())
            .map_or(0, |(at, c)| at + c.len_utf8());
        let first_word = !before.contains(char::is_whitespace);
        let candidates = candidates(&before[start..end], first_word, emotes, nicks, options);
        (!candidates.is_empty()).then(|| Self {
            candidates,
            index: 0,
            range: start..cursor,
            text: text.to_owned(),
        })
    }

    /// Takes up a choice from the list of names, so that Tab goes on through that list. The
    /// chosen candidate replaces `range` of `text` at the next [`Self::apply`]. `None` if
    /// there is no such candidate or range.
    #[must_use]
    pub fn chosen(
        text: &str,
        range: Range<usize>,
        candidates: Vec<String>,
        index: usize,
    ) -> Option<Self> {
        let selected = candidates.get(index)?.clone();
        text.get(range.clone())?;
        let mut unique = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            if !unique.contains(&candidate) {
                unique.push(candidate);
            }
        }
        let index = unique.iter().position(|candidate| candidate == &selected)?;
        Some(Self {
            candidates: unique,
            index,
            range,
            text: text.to_owned(),
        })
    }

    /// Whether the box still holds what the last replacement left, with the cursor behind it.
    #[must_use]
    pub fn continues(&self, text: &str, cursor: usize) -> bool {
        self.text == text && self.range.end == cursor
    }

    /// Moves to the next candidate, or the one before, wrapping around.
    pub fn step(&mut self, backwards: bool) {
        let count = self.candidates.len();
        let by = if backwards { count - 1 } else { 1 };
        self.index = (self.index + by) % count;
    }

    /// The bytes to replace and what to put there. The cycle assumes that this is done.
    pub fn apply(&mut self) -> (Range<usize>, String) {
        let replaced = self.range.clone();
        let word = self.candidates[self.index].clone();
        self.text.replace_range(replaced.clone(), &word);
        self.range.end = replaced.start + word.len();
        (replaced, word)
    }
}

/// What a list of names holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameKind {
    /// Opened with `:`.
    Emote,
    /// Opened with `@`.
    User,
}

/// Names the list shows at most (`InputCompletionPopup::MAX_ENTRY_COUNT`).
const MAX_LISTED: usize = 200;

/// `SplitInput::updateCompletionPopup`: whether the word the cursor is in asks for a list. The
/// range is that of the word up to the cursor, with its `:` or `@`.
#[must_use]
pub fn name_query(text: &str, cursor: usize, options: Options) -> Option<(NameKind, Range<usize>)> {
    for (at, c) in text.get(..cursor)?.char_indices().rev() {
        let kind = match c {
            c if c.is_whitespace() => return None,
            ':' if options.colon_popup => NameKind::Emote,
            '@' if options.user_popup => NameKind::User,
            _ => continue,
        };
        let starts_word = text[..at]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        return starts_word.then_some((kind, at..cursor));
    }
    None
}

/// The names to list for `query`, which begins with its `:` or `@`, as positions in `names`.
/// Emotes that contain the word (`ClassicEmoteStrategy`, `SmartEmoteStrategy`), users whose
/// name starts with it (`ClassicUserStrategy`).
#[must_use]
pub fn listed_names(kind: NameKind, query: &str, names: &[&str], options: Options) -> Vec<usize> {
    // Outside the match, as the names found borrow from it.
    let lower: Vec<String> = match kind {
        NameKind::User => names.iter().map(|name| name.to_lowercase()).collect(),
        NameKind::Emote => Vec::new(),
    };
    let found: Vec<&str> = match kind {
        NameKind::Emote => {
            let items = emote_items(names);
            let found = if options.smart {
                smart_emotes(&items, query)
            } else {
                classic_emotes(&items, query)
            };
            found.iter().map(|item| item.search_name).collect()
        }
        NameKind::User => matching_users(&user_items(&lower, names), query)
            .iter()
            .map(|user| user.display)
            .collect(),
    };
    found
        .into_iter()
        .take(MAX_LISTED)
        .filter_map(|name| names.iter().position(|other| *other == name))
        .collect()
}

/// destiny.gg's emotes as the completion strategies take them. It has no emojis or
/// zero-width ones.
fn emote_items<'a>(names: &[&'a str]) -> Vec<EmoteItem<'a>> {
    names
        .iter()
        .map(|&name| EmoteItem {
            search_name: name,
            tab_name: name,
            display_name: name,
            provider: "Destiny.gg",
            ..EmoteItem::default()
        })
        .collect()
}

fn user_items<'a>(lower: &'a [String], names: &[&'a str]) -> Vec<UserItem<'a>> {
    lower
        .iter()
        .zip(names)
        .map(|(lower, &display)| UserItem { lower, display })
        .collect()
}

/// What `word` can complete to, each with the space that follows it: emotes, then users.
fn candidates(
    word: &str,
    first_word: bool,
    emotes: &[&str],
    nicks: &[&str],
    options: Options,
) -> Vec<String> {
    let mut nicks = nicks.to_vec();
    nicks.sort_by_cached_key(|nick| nick.to_lowercase());
    let lower: Vec<String> = nicks.iter().map(|nick| nick.to_lowercase()).collect();
    let settings = TabSettings {
        dgg: true,
        prefix_only: options.prefix_only,
        smart: options.smart,
        users_only_with_at: false,
        mention_with_comma: false,
    };
    tab_completions(
        word,
        first_word,
        &emote_items(emotes),
        &user_items(&lower, &nicks),
        &[],
        settings,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMOTES: [&str; 4] = ["PEPE", "Pepega", "PepeLaugh", "monkaPepe"];

    fn complete(text: &str, nicks: &[&str], options: Options) -> Vec<String> {
        Cycle::start(text, text.len(), &EMOTES, nicks, options)
            .map_or_else(Vec::new, |cycle| cycle.candidates)
    }

    #[test]
    fn emotes_come_before_users() {
        let found = complete("pep", &["Pepper", "other"], Options::default());
        assert_eq!(found, ["PEPE ", "Pepega ", "PepeLaugh ", "Pepper "]);
    }

    #[test]
    fn contains_when_not_prefix_only() {
        let options = Options {
            prefix_only: false,
            ..Options::default()
        };
        assert!(complete("pep", &[], options).contains(&"monkaPepe ".to_owned()));
    }

    #[test]
    fn nothing_for_short_words_and_commands() {
        assert!(complete("p", &["pat"], Options::default()).is_empty());
        assert!(complete("/pe", &["/pelican"], Options::default()).is_empty());
    }

    #[test]
    fn smart_order_prefers_matching_capitals() {
        let options = Options {
            smart: true,
            ..Options::default()
        };
        assert_eq!(complete("Pepe", &[], options), ["Pepega ", "PepeLaugh "]);
    }

    #[test]
    fn colon_and_at_open_a_list_at_the_start_of_a_word() {
        let options = Options::default();
        assert_eq!(
            name_query("hi :pe", 6, options),
            Some((NameKind::Emote, 3..6))
        );
        assert_eq!(name_query("@", 1, options), Some((NameKind::User, 0..1)));
        assert_eq!(name_query("a:b", 3, options), None);
        assert_eq!(name_query(":pe ", 4, options), None);
    }

    #[test]
    fn the_exact_emote_is_listed_first() {
        let options = Options::default();
        let found = listed_names(NameKind::Emote, ":pepe", &EMOTES, options);
        assert_eq!(found, [0, 1, 2, 3]);
        let found = listed_names(NameKind::Emote, ":monkapepe", &EMOTES, options);
        assert_eq!(found, [3]);
    }

    #[test]
    fn tab_cycles_in_the_middle_of_a_line() {
        let text = "hi pep there";
        let mut cycle = Cycle::start(text, 6, &EMOTES, &[], Options::default()).unwrap();
        assert_eq!(cycle.apply(), (3..6, "PEPE ".to_owned()));
        assert!(cycle.continues("hi PEPE  there", 8));
        cycle.step(true);
        assert_eq!(cycle.apply(), (3..8, "PepeLaugh ".to_owned()));
        assert!(!cycle.continues("hi PepeLaugh  there!", 13));
    }

    #[test]
    fn chosen_duplicate_names_are_skipped_during_tab_cycle() {
        let candidates = vec![
            "zzdupone ".to_owned(),
            "zzdupone ".to_owned(),
            "zzduptwo ".to_owned(),
        ];
        let mut cycle = Cycle::chosen("zzdup", 0..5, candidates, 1).expect("valid selection");
        assert_eq!(cycle.apply(), (0..5, "zzdupone ".to_owned()));
        cycle.step(false);
        assert_eq!(cycle.apply(), (0..9, "zzduptwo ".to_owned()));
    }
}
