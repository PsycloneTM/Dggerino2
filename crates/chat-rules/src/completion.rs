// SPDX-License-Identifier: MIT
//! What a typed word can complete to: the strategies and sources of
//! `src/controllers/completion/`. The caller gathers the emotes, users and commands of the
//! channel; this module picks and orders them.
//!
//! Names are compared by `char`; C++ counts UTF-16 code units.

use std::cmp::Ordering;

use chat_util::helpers::{compare_emote_strings, starts_with_or_contains};

/// An emote or emoji that can be completed to (`EmoteItem`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmoteItem<'a> {
    /// What the typed word is matched against; for an emoji, the short code without colons.
    pub search_name: &'a str,
    /// What Tab puts into the box.
    pub tab_name: &'a str,
    /// The name shown in a list.
    pub display_name: &'a str,
    /// Where it comes from, shown in a list.
    pub provider: &'a str,
    /// Emojis only complete on Tab after a `:`.
    pub is_emoji: bool,
    /// `~` asks for these only.
    pub zero_width: bool,
}

/// A user, in lower case for matching and as shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UserItem<'a> {
    /// The name in lower case, which the typed word is matched against.
    pub lower: &'a str,
    /// The name as shown, and as Tab puts it into the box.
    pub display: &'a str,
}

/// `query` without its `:`, and whether it then asked for zero-width emotes with `~`.
fn list_query(query: &str) -> (&str, bool) {
    let query = query.strip_prefix(':').unwrap_or(query);
    match query.strip_prefix('~') {
        Some(rest) => (rest, true),
        None => (query, false),
    }
}

/// The list opened with `:` (`ClassicEmoteStrategy`): emotes that contain the word, an exact
/// match first.
#[must_use]
pub fn classic_emotes<'a>(items: &[EmoteItem<'a>], query: &str) -> Vec<EmoteItem<'a>> {
    let (query, zero_width) = list_query(query);
    let lower = query.to_lowercase();
    let mut found: Vec<_> = items
        .iter()
        .filter(|item| !zero_width || item.zero_width)
        .filter(|item| item.search_name.to_lowercase().contains(&lower))
        .copied()
        .collect();
    // C++ starts looking at the second entry, so a later exact match passes a first one.
    let exact = found.iter().skip(1).position(|item| {
        let name = item.search_name.to_lowercase();
        name == lower || name.strip_prefix(':') == Some(lower.as_str())
    });
    if let Some(exact) = exact {
        found[..=exact + 1].rotate_right(1);
    }
    found
}

/// What an item is matched against on Tab, or `None` for an emoji without a `:`.
fn tab_query<'q>(item: &EmoteItem<'_>, query: &'q str) -> Option<&'q str> {
    if item.is_emoji {
        query.strip_prefix(':')
    } else {
        Some(query)
    }
}

/// Tab (`ClassicTabEmoteStrategy`): in the order of the names, each name once.
#[must_use]
pub fn classic_tab_emotes<'a>(
    items: &[EmoteItem<'a>],
    query: &str,
    prefix_only: bool,
) -> Vec<EmoteItem<'a>> {
    let mut found: Vec<_> = items
        .iter()
        .filter(|item| {
            tab_query(item, query).is_some_and(|query| {
                starts_with_or_contains(item.search_name, query, false, prefix_only)
            })
        })
        .copied()
        .collect();
    // Stable, so the first of two equal names is the one kept, as in a `std::set`.
    found.sort_by(|a, b| {
        if compare_emote_strings(a.search_name, b.search_name) {
            Ordering::Less
        } else if compare_emote_strings(b.search_name, a.search_name) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    found.dedup_by(|a, b| a.search_name == b.search_name);
    found
}

/// The list opened with `:` (`SmartEmoteStrategy`).
#[must_use]
pub fn smart_emotes<'a>(items: &[EmoteItem<'a>], query: &str) -> Vec<EmoteItem<'a>> {
    let colon = query.starts_with(':');
    let (query, zero_width) = list_query(query);
    let items: Vec<_> = items
        .iter()
        .filter(|item| !zero_width || item.zero_width)
        .copied()
        .collect();
    smart(
        &items,
        query,
        |item, case_sensitive| {
            starts_with_or_contains(item.search_name, query, case_sensitive, false)
        },
        |name| {
            let name = match name.strip_prefix(':') {
                Some(rest) if colon => rest,
                _ => name,
            };
            match name.strip_prefix('~') {
                Some(rest) if zero_width => rest,
                _ => name,
            }
        },
    )
}

/// Tab (`SmartTabEmoteStrategy`).
#[must_use]
pub fn smart_tab_emotes<'a>(
    items: &[EmoteItem<'a>],
    query: &str,
    prefix_only: bool,
) -> Vec<EmoteItem<'a>> {
    smart(
        items,
        query.strip_prefix(':').unwrap_or(query),
        |item, case_sensitive| {
            tab_query(item, query).is_some_and(|query| {
                starts_with_or_contains(item.search_name, query, case_sensitive, prefix_only)
            })
        },
        |name| name,
    )
}

/// `completeEmotes`: capitals in `query` narrow the search, and the closest names come first.
fn smart<'a>(
    items: &[EmoteItem<'a>],
    query: &str,
    matches: impl Fn(&EmoteItem<'a>, bool) -> bool,
    costed: impl Fn(&'a str) -> &'a str,
) -> Vec<EmoteItem<'a>> {
    let has_upper = query.chars().any(char::is_uppercase);
    let matching = |case_sensitive: bool| -> Vec<EmoteItem<'a>> {
        items
            .iter()
            .filter(|item| matches(item, case_sensitive))
            .copied()
            .collect()
    };
    let mut found = matching(has_upper);
    // Capitals that match nothing: search again without them and prefer capitalised names.
    let prefer_upper = found.is_empty() && has_upper;
    if prefer_upper {
        found = matching(false);
    }
    found.sort_by_cached_key(|item| {
        let name = costed(item.search_name);
        (cost(query, name, prefer_upper), name.to_lowercase())
    });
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

/// `ClassicUserStrategy`: users whose name starts with the word, its `@` aside.
#[must_use]
pub fn matching_users<'a>(items: &[UserItem<'a>], query: &str) -> Vec<UserItem<'a>> {
    let query = query.to_lowercase();
    let query = query.strip_prefix('@').unwrap_or(&query);
    items
        .iter()
        .filter(|item| item.lower.starts_with(query))
        .copied()
        .collect()
}

/// `CommandStrategy`: the commands (with their `/` or `.`, if any) that the word names.
#[must_use]
pub fn matching_commands<'a>(commands: &[&'a str], query: &str, starts_only: bool) -> Vec<&'a str> {
    let query = query.strip_prefix(['/', '.']).unwrap_or(query);
    commands
        .iter()
        .filter(|command| {
            let name = command.strip_prefix(['/', '.']).unwrap_or(command);
            starts_with_or_contains(name, query, false, starts_only)
        })
        .copied()
        .collect()
}

/// What the Tab key depends on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabSettings {
    /// A destiny.gg chat: no `@`, commas or commands.
    pub dgg: bool,
    /// `/behaviour/autocompletion/prefixOnlyCompletion`
    pub prefix_only: bool,
    /// `/experiments/useSmartEmoteCompletion`
    pub smart: bool,
    /// `/behaviour/autocompletion/userCompletionOnlyWithAt`
    pub users_only_with_at: bool,
    /// `/behaviour/mentionUsersWithComma`
    pub mention_with_comma: bool,
}

/// `TabCompletionModel`: what `word` can complete to, each with the space that follows it:
/// emotes, then users, then commands.
#[must_use]
pub fn tab_completions(
    word: &str,
    first_word: bool,
    emotes: &[EmoteItem<'_>],
    users: &[UserItem<'_>],
    commands: &[&str],
    settings: TabSettings,
) -> Vec<String> {
    if word.chars().count() < 2 {
        return Vec::new();
    }
    let colon = word.starts_with(':');
    let at = !settings.dgg && word.starts_with('@');
    let command = first_word && word.starts_with(['/', '.']);
    if settings.dgg && command && !colon {
        return Vec::new();
    }
    let with_emotes = colon || !(at || command);
    let with_users = at || (!colon && !command && (settings.dgg || !settings.users_only_with_at));
    let with_commands = !settings.dgg && !colon && !at && (command || first_word);

    let mut found = Vec::new();
    if with_emotes {
        let emotes = if settings.smart {
            smart_tab_emotes(emotes, word, settings.prefix_only)
        } else {
            classic_tab_emotes(emotes, word, settings.prefix_only)
        };
        found.extend(emotes.iter().map(|emote| format!("{} ", emote.tab_name)));
    }
    if with_users {
        let comma = first_word && settings.mention_with_comma && !settings.dgg;
        let prefix = if at { "@" } else { "" };
        let suffix = if comma { "," } else { "" };
        found.extend(
            matching_users(users, word)
                .iter()
                .map(|user| format!("{prefix}{}{suffix} ", user.display)),
        );
    }
    if with_commands {
        let named = matching_commands(commands, word, true);
        found.extend(named.iter().map(|command| format!("{command} ")));
    }
    found.dedup();
    found
}
