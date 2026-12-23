// SPDX-License-Identifier: MIT
//! Highlights, from the `/highlighting` settings: the user's own name, the user's phrases and
//! highlighted senders, and the blacklist of senders who never highlight. The other types
//! aren't here yet.
//!
//! Ported from `src/controllers/highlights/`: `HighlightController`, `YourUsernameHighlight`,
//! `MessageHighlight`, `UserHighlight`, `Outcome` and `HighlightBlacklistUser`.

use chat_model::color::Rgba;
use pcre2::bytes::Regex;
use serde::Deserialize;

use crate::{pattern, sounds::resolve_default_sound};

/// The ID of the username highlight in `/highlighting/highlights2`.
pub const YOUR_USERNAME_ID: &str = "yourusername";

/// The sound used when none is saved.
const YOUR_USERNAME_SOUND: &str = "001-ping2";

/// The colour used when none is saved.
const DEFAULT_COLOR: Rgba = Rgba::new(127, 63, 73, 127);

/// One entry of `/highlighting/highlights2`. A missing value means the highlight's default.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedHighlight {
    /// Which built-in highlight this is, or the ID of one of the user's.
    pub id: String,
    /// `message` or `user` for the user's own highlights.
    #[serde(rename = "type")]
    pub kind: String,
    /// The phrase of a `message` highlight.
    pub pattern: String,
    /// Whether `pattern` is a regular expression.
    pub regex: Option<bool>,
    /// Whether `pattern` minds case.
    pub case_sensitive: Option<bool>,
    /// The sender of a `user` highlight.
    pub username: String,
    /// Whether it runs.
    pub enabled: Option<bool>,
    /// Whether matches are also listed in mentions.
    pub show_in_mentions: Option<bool>,
    /// Whether to flash the window.
    pub alert: Option<bool>,
    /// A built-in sound's ID or a file URL; empty for no sound.
    pub sound: Option<String>,
    /// `#AARRGGBB`, or `none` for no colour.
    pub background_color: Option<String>,
}

/// One entry of `/highlighting/blacklist`.
#[derive(Debug, Clone, Deserialize)]
#[serde(from = "SavedSender")]
pub struct BlacklistedSender {
    pattern: String,
    is_regex: bool,
    /// `None` for plain text and for an invalid pattern.
    regex: Option<Regex>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedSender {
    pattern: String,
    regex: bool,
}

impl From<SavedSender> for BlacklistedSender {
    fn from(saved: SavedSender) -> Self {
        let regex = saved
            .regex
            .then(|| pattern::compile(&saved.pattern, false))
            .flatten();
        Self {
            pattern: saved.pattern,
            is_regex: saved.regex,
            regex,
        }
    }
}

impl BlacklistedSender {
    fn is_match(&self, sender: &str) -> bool {
        if self.is_regex {
            self.regex
                .as_ref()
                .is_some_and(|regex| regex.is_match(sender.as_bytes()).unwrap_or(false))
        } else {
            sender.to_lowercase() == self.pattern.to_lowercase()
        }
    }
}

/// What a matching highlight does to a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightMatch {
    /// The background colour, if any.
    pub color: Option<Rgba>,
    /// Also list the message in mentions.
    pub show_in_mentions: bool,
    /// Flash the window.
    pub alert: bool,
    /// The URL of the sound to play, if any.
    pub sound: Option<String>,
}

/// What makes one highlight match.
#[derive(Debug)]
enum Matcher {
    /// Text that the user didn't send themselves: their name, or a phrase.
    Text(Regex),
    /// Everything a sender says, by their name in lower case.
    Sender(String),
}

impl Matcher {
    fn is_match(&self, sender: &str, text: &str, is_self: bool) -> bool {
        match self {
            Self::Text(regex) => !is_self && regex.is_match(text.as_bytes()).unwrap_or(false),
            Self::Sender(name) => sender.to_lowercase() == *name,
        }
    }
}

/// The highlights that apply to one account.
#[derive(Debug, Default)]
pub struct Highlights {
    /// The enabled ones, in the order of the settings.
    rules: Vec<(Matcher, HighlightMatch)>,
    blacklist: Vec<BlacklistedSender>,
}

impl Highlights {
    /// `username` is that of the logged-in account; `None` for a guest. The username highlight
    /// runs with its defaults if `saved` doesn't list it.
    #[must_use]
    pub fn new(
        username: Option<&str>,
        saved: &[SavedHighlight],
        blacklist: Vec<BlacklistedSender>,
    ) -> Self {
        let unlisted =
            (!saved.iter().any(|entry| entry.id == YOUR_USERNAME_ID)).then(|| SavedHighlight {
                id: YOUR_USERNAME_ID.to_owned(),
                ..SavedHighlight::default()
            });
        let rules = saved
            .iter()
            .chain(&unlisted)
            .filter(|entry| entry.enabled.unwrap_or(true))
            .filter_map(|entry| rule(username, entry))
            .collect();
        Self { rules, blacklist }
    }

    /// What highlights `text` from `sender`, if anything. Of several matches, the first with a
    /// colour gives the colour and the first with a sound gives the sound.
    #[must_use]
    pub fn check(&self, sender: &str, text: &str, is_self: bool) -> Option<HighlightMatch> {
        if self.blacklist.iter().any(|entry| entry.is_match(sender)) {
            return None;
        }
        self.rules
            .iter()
            .filter(|(matcher, _)| matcher.is_match(sender, text, is_self))
            .map(|(_, outcome)| outcome.clone())
            .reduce(|mut all, next| {
                all.color = all.color.or(next.color);
                all.sound = all.sound.or(next.sound);
                all.show_in_mentions |= next.show_in_mentions;
                all.alert |= next.alert;
                all
            })
    }
}

/// The matcher and outcome of one entry. `None` for a type that isn't here yet, and for an
/// entry that can never match.
fn rule(username: Option<&str>, saved: &SavedHighlight) -> Option<(Matcher, HighlightMatch)> {
    let mut default_sound = "";
    let matcher = if saved.id == YOUR_USERNAME_ID {
        default_sound = YOUR_USERNAME_SOUND;
        let name = username.filter(|name| !name.is_empty())?;
        Matcher::Text(pattern::compile(&whole_word(name), false)?)
    } else if saved.kind == "message" && !saved.pattern.is_empty() {
        let phrase = if saved.regex.unwrap_or(false) {
            saved.pattern.clone()
        } else {
            whole_word(&saved.pattern)
        };
        let case_sensitive = saved.case_sensitive.unwrap_or(false);
        Matcher::Text(pattern::compile(&phrase, case_sensitive)?)
    } else if saved.kind == "user" && !saved.username.is_empty() {
        Matcher::Sender(saved.username.to_lowercase())
    } else {
        return None;
    };
    let color = match &saved.background_color {
        Some(text) => parse_color(text),
        None => Some(DEFAULT_COLOR),
    };
    let outcome = HighlightMatch {
        color,
        show_in_mentions: saved.show_in_mentions.unwrap_or(true),
        alert: saved.alert.unwrap_or(true),
        sound: sound_url(saved.sound.as_deref().unwrap_or(default_sound)),
    };
    Some((matcher, outcome))
}

/// A pattern for `text` as it is, not inside a longer word.
fn whole_word(text: &str) -> String {
    format!(r"(?:\b|\s|^){}(?:\b|\s|$)", escape(text))
}

/// What to play for a saved sound, as `Outcome::updateSoundURL` resolves it.
fn sound_url(saved: &str) -> Option<String> {
    if saved.is_empty() {
        return None;
    }
    let url = resolve_default_sound(saved).map_or(saved, |sound| sound.resource_path);
    Some(url.to_owned())
}

/// `text` as a pattern that matches only itself.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii() && !c.is_ascii_alphanumeric() {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `#RGB`, `#RRGGBB` or `#AARRGGBB`, as `QColor` reads them. `None` for anything else.
fn parse_color(text: &str) -> Option<Rgba> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let part = |at: usize, len: usize| u8::from_str_radix(&hex[at..at + len], 16).ok();
    match hex.len() {
        3 => Some(Rgba::new(
            part(0, 1)? * 17,
            part(1, 1)? * 17,
            part(2, 1)? * 17,
            255,
        )),
        6 => Some(Rgba::new(part(0, 2)?, part(2, 2)?, part(4, 2)?, 255)),
        8 => Some(Rgba::new(
            part(2, 2)?,
            part(4, 2)?,
            part(6, 2)?,
            part(0, 2)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn for_name(name: &str) -> Highlights {
        Highlights::new(Some(name), &[], Vec::new())
    }

    fn saved(json: &str) -> Vec<SavedHighlight> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_name_matches_as_a_whole_word_in_any_case() {
        let highlights = for_name("Cake");
        for text in ["cake", "hi CAKE!", "@Cake hello", "what, cake?"] {
            assert!(highlights.check("bob", text, false).is_some(), "{text}");
        }
        for text in ["cakes", "pancake", "cake_2", ""] {
            assert!(highlights.check("bob", text, false).is_none(), "{text}");
        }
    }

    #[test]
    fn own_messages_and_guests_never_match() {
        assert_eq!(for_name("Cake").check("cake", "cake", true), None);
        let guest = Highlights::new(None, &[], Vec::new());
        assert_eq!(guest.check("bob", "anonymous", false), None);
    }

    #[test]
    fn defaults_and_saved_values() {
        let found = for_name("Cake").check("bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(DEFAULT_COLOR));
        assert!(found.show_in_mentions && found.alert);

        let entries = saved(
            r##"[{"id":"yourusername","showInMentions":false,"alert":false,"backgroundColor":"#80102030"}]"##,
        );
        let highlights = Highlights::new(Some("Cake"), &entries, Vec::new());
        let found = highlights.check("bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0x10, 0x20, 0x30, 0x80)));
        assert!(!found.show_in_mentions && !found.alert);
    }

    #[test]
    fn it_can_be_turned_off_or_left_without_colour() {
        let off = saved(r#"[{"id":"yourusername","enabled":false}]"#);
        let highlights = Highlights::new(Some("Cake"), &off, Vec::new());
        assert_eq!(highlights.check("bob", "cake", false), None);

        let plain = saved(r#"[{"id":"yourusername","backgroundColor":"none"}]"#);
        let highlights = Highlights::new(Some("Cake"), &plain, Vec::new());
        assert_eq!(highlights.check("bob", "cake", false).unwrap().color, None);
    }

    #[test]
    fn saved_sounds() {
        let sound = |json: &str| {
            let entries = saved(&format!("[{json}]"));
            let highlights = Highlights::new(Some("Cake"), &entries, Vec::new());
            highlights.check("bob", "cake", false).unwrap().sound
        };
        assert_eq!(
            sound(r#"{"id":"yourusername"}"#).as_deref(),
            Some("qrc:/sounds/ping2.wav")
        );
        assert_eq!(sound(r#"{"id":"yourusername","sound":""}"#), None);
        assert_eq!(
            sound(r#"{"id":"yourusername","sound":"004-yfjesse-notification"}"#).as_deref(),
            Some("qrc:/sounds/yfjesse-notification.wav")
        );
        assert_eq!(
            sound(r#"{"id":"yourusername","sound":"file:///ping.mp3"}"#).as_deref(),
            Some("file:///ping.mp3")
        );
    }

    #[test]
    fn blacklisted_senders_never_match() {
        let blacklist: Vec<BlacklistedSender> =
            serde_json::from_str(r#"[{"pattern":"Spammer"},{"pattern":"bot$","regex":true}]"#)
                .unwrap();
        let highlights = Highlights::new(Some("Cake"), &[], blacklist);
        assert_eq!(highlights.check("spammer", "cake", false), None);
        assert_eq!(highlights.check("ModBot", "cake", false), None);
        assert!(highlights.check("bob", "cake", false).is_some());
    }

    #[test]
    fn phrases_match_others_as_whole_words_or_patterns() {
        let entries = saved(
            r#"[{"id":"a","type":"message","pattern":"cake day"},
                {"id":"b","type":"message","pattern":"pie+s","regex":true,"caseSensitive":true},
                {"id":"c","type":"message","pattern":"(","regex":true},
                {"id":"d","type":"message","pattern":""}]"#,
        );
        let highlights = Highlights::new(None, &entries, Vec::new());
        for text in ["Cake Day!", "happy piees"] {
            assert!(highlights.check("bob", text, false).is_some(), "{text}");
        }
        for text in ["cake days", "PIES", "("] {
            assert!(highlights.check("bob", text, false).is_none(), "{text}");
        }
        assert_eq!(highlights.check("me", "cake day", true), None);
        // no sound unless one is saved
        assert_eq!(highlights.check("bob", "pies", false).unwrap().sound, None);
    }

    #[test]
    fn highlighted_senders_match_in_any_case() {
        let entries = saved(r#"[{"id":"a","type":"user","username":"Destiny"}]"#);
        let highlights = Highlights::new(None, &entries, Vec::new());
        assert!(highlights.check("destiny", "hi", false).is_some());
        assert_eq!(highlights.check("destiny2", "hi", false), None);
    }

    #[test]
    fn several_matches_are_merged_in_list_order() {
        let entries = saved(
            r##"[{"id":"a","type":"user","username":"bob","backgroundColor":"none",
                  "showInMentions":false,"alert":false},
                {"id":"b","type":"message","pattern":"cake","backgroundColor":"#102030",
                  "sound":"004-yfjesse-notification","showInMentions":false},
                {"id":"yourusername","backgroundColor":"#405060"}]"##,
        );
        let highlights = Highlights::new(Some("Cake"), &entries, Vec::new());
        let found = highlights.check("bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0x10, 0x20, 0x30, 255)));
        assert_eq!(
            found.sound.as_deref(),
            Some("qrc:/sounds/yfjesse-notification.wav")
        );
        assert!(found.show_in_mentions && found.alert);
    }
}
