// SPDX-License-Identifier: MIT
//! Names to show in place of users' own, from the `/nicknames` setting.
//!
//! Ported from `src/controllers/nicknames/Nickname.hpp`.

use pcre2::bytes::Regex;
use serde::{Deserialize, Serialize};

use crate::pattern;

/// One saved nickname.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(from = "Saved")]
pub struct Nickname {
    name: String,
    replace: String,
    #[serde(rename = "isRegex")]
    is_regex: bool,
    #[serde(rename = "isCaseSensitive")]
    case_sensitive: bool,
    /// `None` for plain text and for an invalid pattern.
    #[serde(skip)]
    regex: Option<Regex>,
}

#[derive(Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[derive(Default)]
struct Saved {
    name: String,
    replace: String,
    is_regex: bool,
    is_case_sensitive: bool,
}

impl From<Saved> for Nickname {
    fn from(saved: Saved) -> Self {
        Self::new(
            saved.name,
            saved.replace,
            saved.is_regex,
            saved.is_case_sensitive,
        )
    }
}

impl Nickname {
    /// A nickname for `name`, which is a pattern if `is_regex`.
    #[must_use]
    pub fn new(name: String, replace: String, is_regex: bool, case_sensitive: bool) -> Self {
        let regex = is_regex
            .then(|| pattern::compile(&name, case_sensitive))
            .flatten();
        Self {
            name,
            replace,
            is_regex,
            case_sensitive,
            regex,
        }
    }

    /// The user's name, or the pattern.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// What is shown instead.
    #[must_use]
    pub fn replacement(&self) -> &str {
        &self.replace
    }

    /// Whether the name is a pattern.
    #[must_use]
    pub fn is_regex(&self) -> bool {
        self.is_regex
    }

    /// Whether capitals matter.
    #[must_use]
    pub fn is_case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// What to show for `username`, if this nickname applies to it.
    #[must_use]
    pub fn matching(&self, username: &str) -> Option<String> {
        if !self.is_regex {
            return pattern::same_text(&self.name, username, self.case_sensitive)
                .then(|| self.replace.clone());
        }
        let regex = self.regex.as_ref().filter(|_| !self.name.is_empty())?;
        let mut locations = regex.capture_locations();
        let mut out = String::new();
        // `copied`: how much of the name is in `out`. `from`: where to search next.
        let (mut copied, mut from) = (0, 0);
        while let Some(found) = pattern::find_at(regex, &mut locations, username, from) {
            out.push_str(&username[copied..found.start]);
            out.push_str(&pattern::expand(&self.replace, regex, &locations, username));
            copied = found.end;
            from = found.end;
            if found.is_empty() {
                let Some(next) = username[from..].chars().next() else {
                    break;
                };
                from += next.len_utf8();
            }
        }
        out.push_str(&username[copied..]);
        (out != username).then_some(out)
    }
}

/// What the first nickname that applies shows for `username`.
#[must_use]
pub fn nickname_for(nicknames: &[Nickname], username: &str) -> Option<String> {
    nicknames
        .iter()
        .find_map(|nickname| nickname.matching(username))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_match_whole_and_the_first_wins() {
        let list: Vec<Nickname> = serde_json::from_str(
            r#"[{"name":"Alice","replace":"A","isRegex":false,"isCaseSensitive":false},
                {"name":"alice","replace":"B"}]"#,
        )
        .unwrap();
        assert_eq!(nickname_for(&list, "ALICE").as_deref(), Some("A"));
        assert_eq!(nickname_for(&list, "alice2"), None);
    }

    #[test]
    fn patterns_replace_with_groups() {
        let nickname = Nickname::new(r"^(\w+)_bot$".into(), r"\1 (bot)".into(), true, true);
        assert_eq!(nickname.matching("mod_bot").as_deref(), Some("mod (bot)"));
        assert_eq!(nickname.matching("MOD_BOT"), None);
    }

    #[test]
    fn invalid_patterns_match_nothing() {
        let nickname = Nickname::new("(".into(), "x".into(), true, false);
        assert_eq!(nickname.matching("("), None);
    }
}
