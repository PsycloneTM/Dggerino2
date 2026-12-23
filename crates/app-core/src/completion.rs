// SPDX-License-Identifier: MIT
//! Tab completion in the destiny.gg input box: a word completes to an emote or to a user.
//!
//! Ported from the destiny.gg path of `src/controllers/completion/` and the Tab handling of
//! `src/widgets/helper/ResizingTextEdit.cpp`.

use std::{cmp::Ordering, ops::Range};

use chat_util::helpers::{compare_emote_strings, starts_with_or_contains};

/// The settings that change what completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// `/behaviour/autocompletion/prefixOnlyCompletion`: emotes must start with the word.
    pub prefix_only: bool,
    /// `/experiments/useSmartEmoteCompletion`: capitals narrow the search and change the order.
    pub smart: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            prefix_only: true,
            smart: false,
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
        let first_word = !before.contains(' ');
        let candidates = candidates(&before[start..end], first_word, emotes, nicks, options);
        (!candidates.is_empty()).then(|| Self {
            candidates,
            index: 0,
            range: start..cursor,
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

/// What `word` can complete to, each with the space that follows it: emotes, then users.
fn candidates<'a>(
    word: &str,
    first_word: bool,
    emotes: &[&'a str],
    nicks: &[&'a str],
    options: Options,
) -> Vec<String> {
    let colon = word.starts_with(':');
    let command = first_word && word.starts_with(['/', '.']);
    if word.chars().count() < 2 || (command && !colon) {
        return Vec::new();
    }
    let mut found = if options.smart {
        smart_emotes(word, emotes, options.prefix_only)
    } else {
        classic_emotes(word, emotes, options.prefix_only)
    };
    if !colon {
        let query = word.strip_prefix('@').unwrap_or(word).to_lowercase();
        let mut users: Vec<&'a str> = nicks
            .iter()
            .copied()
            .filter(|nick| nick.to_lowercase().starts_with(&query))
            .collect();
        users.sort_by_cached_key(|nick| nick.to_lowercase());
        found.extend(users);
    }
    found.dedup();
    found.into_iter().map(|name| format!("{name} ")).collect()
}

fn classic_emotes<'a>(word: &str, emotes: &[&'a str], prefix_only: bool) -> Vec<&'a str> {
    let mut found: Vec<&str> = emotes
        .iter()
        .copied()
        .filter(|name| starts_with_or_contains(name, word, false, prefix_only))
        .collect();
    found.sort_by(|a, b| {
        if compare_emote_strings(a, b) {
            Ordering::Less
        } else if compare_emote_strings(b, a) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    found
}

fn smart_emotes<'a>(word: &str, emotes: &[&'a str], prefix_only: bool) -> Vec<&'a str> {
    let query = word.strip_prefix(':').unwrap_or(word);
    let has_upper = query.chars().any(char::is_uppercase);
    let matching = |case_sensitive: bool| -> Vec<&'a str> {
        emotes
            .iter()
            .copied()
            .filter(|name| starts_with_or_contains(name, word, case_sensitive, prefix_only))
            .collect()
    };
    let mut found = matching(has_upper);
    // Capitals that match nothing: search again without them and prefer capitalised names.
    let prefer_upper = found.is_empty() && has_upper;
    if prefer_upper {
        found = matching(false);
    }
    found.sort_by_cached_key(|name| (cost(query, name, prefer_upper), name.to_lowercase()));
    found
}

/// `costOfEmote`: how far `emote` is from what was typed.
fn cost(query: &str, emote: &str, prefer_upper: bool) -> i64 {
    let differences = if prefer_upper {
        emote.chars().filter(|c| !c.is_uppercase()).count()
    } else {
        query
            .chars()
            .zip(emote.chars())
            .filter(|(a, b)| a.is_uppercase() != b.is_uppercase())
            .count()
    };
    let score = match i64::try_from(differences).unwrap_or(i64::MAX) {
        0 => -10,
        count => count,
    };
    let longer = emote.chars().count().saturating_sub(query.chars().count());
    score.saturating_add(i64::try_from(longer).unwrap_or(0).saturating_mul(100))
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
    fn tab_cycles_in_the_middle_of_a_line() {
        let text = "hi pep there";
        let mut cycle = Cycle::start(text, 6, &EMOTES, &[], Options::default()).unwrap();
        assert_eq!(cycle.apply(), (3..6, "PEPE ".to_owned()));
        assert!(cycle.continues("hi PEPE  there", 8));
        cycle.step(true);
        assert_eq!(cycle.apply(), (3..8, "PepeLaugh ".to_owned()));
        assert!(!cycle.continues("hi PepeLaugh  there!", 13));
    }
}
