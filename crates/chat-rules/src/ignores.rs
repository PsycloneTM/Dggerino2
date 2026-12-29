// SPDX-License-Identifier: MIT
//! Ignored phrases, from the `/ignore/phrases` setting: a phrase blocks a message or replaces
//! part of it.
//!
//! Ported from `src/controllers/ignores/`. `twitch-chat` keeps Twitch emotes in place through a
//! replacement and asks about blocked users.

use std::ops::Range;

use pcre2::bytes::Regex;
use serde::{Deserialize, Serialize};

use crate::pattern;

/// When messages of blocked Twitch users are shown (`ShowIgnoredUsersMessages`), as saved in
/// `/ignore/showBlockedUsers`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ShowBlockedUsers {
    /// Never.
    #[default]
    Never,
    /// Where the user is a moderator or the broadcaster.
    IfModerator,
    /// In the user's own channel.
    IfBroadcaster,
}

impl ShowBlockedUsers {
    /// The saved value. Unknown ones are never, as the C++ `switch` leaves them.
    #[must_use]
    pub fn from_i32(value: i32) -> Self {
        match value {
            1 => Self::IfModerator,
            2 => Self::IfBroadcaster,
            _ => Self::Never,
        }
    }

    /// Whether they are shown in a channel where the user has these roles.
    #[must_use]
    pub fn shows(self, is_mod: bool, is_broadcaster: bool) -> bool {
        match self {
            Self::Never => false,
            Self::IfModerator => is_mod || is_broadcaster,
            Self::IfBroadcaster => is_broadcaster,
        }
    }
}

/// One replacement that was just made.
#[derive(Debug, Clone, Copy)]
pub struct Replacement<'a> {
    /// The phrase that matched.
    pub phrase: &'a IgnorePhrase,
    /// The message after the replacement.
    pub content: &'a str,
    /// Where the new text is in `content`, in bytes.
    pub range: (usize, usize),
    /// The text that was there before.
    pub removed: &'a str,
}

/// A pattern that matches this often in one message gives up.
const MAX_REPLACEMENTS: usize = 128;

/// One saved phrase.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct IgnorePhrase {
    pattern: String,
    #[serde(rename = "regex")]
    is_regex: bool,
    #[serde(rename = "isBlock")]
    is_block: bool,
    #[serde(rename = "replaceWith")]
    replace: String,
    #[serde(rename = "caseSensitive")]
    case_sensitive: bool,
    /// `None` for plain text and for an invalid pattern.
    #[serde(skip)]
    compiled: Option<Regex>,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    pattern: String,
    regex: bool,
    is_block: bool,
    replace_with: String,
    case_sensitive: bool,
}

impl Default for Saved {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            regex: false,
            is_block: false,
            replace_with: String::new(),
            case_sensitive: true,
        }
    }
}

impl From<Saved> for IgnorePhrase {
    fn from(saved: Saved) -> Self {
        Self::new(
            saved.pattern,
            saved.regex,
            saved.is_block,
            saved.replace_with,
            saved.case_sensitive,
        )
    }
}

impl IgnorePhrase {
    /// A phrase that blocks if `is_block`, and otherwise is replaced by `replace`.
    #[must_use]
    pub fn new(
        pattern: String,
        is_regex: bool,
        is_block: bool,
        replace: String,
        case_sensitive: bool,
    ) -> Self {
        let compiled = is_regex
            .then(|| pattern::compile(&pattern, case_sensitive))
            .flatten();
        Self {
            pattern,
            is_regex,
            is_block,
            replace,
            case_sensitive,
            compiled,
        }
    }

    /// Whether `subject` contains the phrase.
    #[must_use]
    pub fn is_match(&self, subject: &str) -> bool {
        if self.pattern.is_empty() {
            false
        } else if self.is_regex {
            self.compiled
                .as_ref()
                .is_some_and(|regex| regex.is_match(subject.as_bytes()).unwrap_or(false))
        } else {
            pattern::find_text(subject, &self.pattern, self.case_sensitive, 0).is_some()
        }
    }

    /// What it is replaced with. A pattern's groups are `\1`, `\2` and so on.
    #[must_use]
    pub fn replacement(&self) -> &str {
        &self.replace
    }

    fn replace_at(
        &self,
        content: &mut String,
        found: Range<usize>,
        replacement: &str,
        on_replace: &mut dyn FnMut(Replacement<'_>),
    ) -> usize {
        let removed = content[found.clone()].to_owned();
        let end = found.start + replacement.len();
        content.replace_range(found.clone(), replacement);
        on_replace(Replacement {
            phrase: self,
            content,
            range: (found.start, end),
            removed: &removed,
        });
        end
    }

    /// Replaces every occurrence in `content`. `false` if there were too many to go on.
    fn replace_in(
        &self,
        content: &mut String,
        on_replace: &mut dyn FnMut(Replacement<'_>),
    ) -> bool {
        if self.pattern.is_empty() {
            return true;
        }
        if !self.is_regex {
            let mut from = 0;
            while let Some(found) =
                pattern::find_text(content, &self.pattern, self.case_sensitive, from)
            {
                from = self.replace_at(content, found, &self.replace, on_replace);
            }
            return true;
        }
        let Some(regex) = &self.compiled else {
            return true;
        };
        let mut locations = regex.capture_locations();
        let mut from = 0;
        for _ in 0..MAX_REPLACEMENTS {
            let Some(found) = pattern::find_at(regex, &mut locations, content, from) else {
                return true;
            };
            let replacement = pattern::expand(&self.replace, regex, &locations, content);
            from = self.replace_at(content, found, &replacement, on_replace);
        }
        // As the C++: reaching the limit gives up, whether or not more would have matched.
        false
    }
}

/// Whether one of the blocking phrases is in `message`.
#[must_use]
pub fn is_blocked(phrases: &[IgnorePhrase], message: &str) -> bool {
    phrases
        .iter()
        .any(|phrase| phrase.is_block && phrase.is_match(message))
}

/// Applies the replacing phrases to `content`, in order.
pub fn replace_phrases(phrases: &[IgnorePhrase], content: &mut String) {
    replace_phrases_with(phrases, content, &mut |_| {});
}

/// Like [`replace_phrases`], and tells `on_replace` about each replacement.
pub fn replace_phrases_with(
    phrases: &[IgnorePhrase],
    content: &mut String,
    on_replace: &mut dyn FnMut(Replacement<'_>),
) {
    for phrase in phrases.iter().filter(|phrase| !phrase.is_block) {
        if !phrase.replace_in(content, on_replace) {
            "Too many replacements - check your ignores!".clone_into(content);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(pattern: &str, replace: &str, case_sensitive: bool) -> IgnorePhrase {
        IgnorePhrase::new(pattern.into(), false, false, replace.into(), case_sensitive)
    }

    fn regex(pattern: &str, replace: &str, case_sensitive: bool) -> IgnorePhrase {
        IgnorePhrase::new(pattern.into(), true, false, replace.into(), case_sensitive)
    }

    fn replaced(phrases: &[IgnorePhrase], input: &str) -> String {
        let mut content = input.to_owned();
        replace_phrases(phrases, &mut content);
        content
    }

    #[test]
    fn phrases_apply_in_order() {
        let phrases = [regex("abc", "def", false), plain("def", "ghi", true)];
        assert_eq!(replaced(&phrases, "AbC"), "ghi");
    }

    #[test]
    fn too_many_replacements_give_up() {
        let phrases = [regex("x*", "", true)];
        assert_eq!(
            replaced(&phrases, "abc"),
            "Too many replacements - check your ignores!"
        );
    }

    #[test]
    fn only_blocking_phrases_block() {
        let phrases: Vec<IgnorePhrase> = serde_json::from_str(
            r#"[{"pattern":"spam","isBlock":true,"caseSensitive":false},{"pattern":"eggs"}]"#,
        )
        .unwrap();
        assert!(is_blocked(&phrases, "SPAM!"));
        assert!(!is_blocked(&phrases, "eggs"));
    }
}
