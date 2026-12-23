// SPDX-License-Identifier: MIT
//! Highlights, from the `/highlighting` settings. So far the one for the user's own name, and
//! the blacklist of senders who never highlight.
//!
//! Ported from `src/controllers/highlights/`: `YourUsernameHighlight`, `Outcome` and
//! `HighlightBlacklistUser`.

use chat_model::color::Rgba;
use pcre2::bytes::Regex;
use serde::Deserialize;

use crate::{pattern, sounds::resolve_default_sound};

/// The ID of the username highlight in `/highlighting/highlights2`.
pub const YOUR_USERNAME_ID: &str = "yourusername";

/// The sound used when none is saved.
const YOUR_USERNAME_SOUND: &str = "001-ping2";

/// The colour used when none is saved.
const YOUR_USERNAME_COLOR: Rgba = Rgba::new(127, 63, 73, 127);

/// What was saved for a built-in highlight. A missing value means the highlight's default.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedHighlight {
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

/// The highlights that apply to one account.
#[derive(Debug, Default)]
pub struct Highlights {
    /// The user's name as a whole word, and what a match does. `None` for a guest, or if the
    /// highlight is off.
    username: Option<(Regex, HighlightMatch)>,
    blacklist: Vec<BlacklistedSender>,
}

impl Highlights {
    /// `username` is that of the logged-in account; `None` for a guest.
    #[must_use]
    pub fn new(
        username: Option<&str>,
        saved: &SavedHighlight,
        blacklist: Vec<BlacklistedSender>,
    ) -> Self {
        let username = username
            .filter(|name| !name.is_empty() && saved.enabled.unwrap_or(true))
            .and_then(|name| {
                let word = format!(r"(?:\b|\s|^){}(?:\b|\s|$)", escape(name));
                pattern::compile(&word, false)
            })
            .map(|regex| {
                let color = match &saved.background_color {
                    Some(text) => parse_color(text),
                    None => Some(YOUR_USERNAME_COLOR),
                };
                let outcome = HighlightMatch {
                    color,
                    show_in_mentions: saved.show_in_mentions.unwrap_or(true),
                    alert: saved.alert.unwrap_or(true),
                    sound: sound_url(saved.sound.as_deref().unwrap_or(YOUR_USERNAME_SOUND)),
                };
                (regex, outcome)
            });
        Self {
            username,
            blacklist,
        }
    }

    /// What highlights `text` from `sender`. The user's own messages (`is_self`) don't
    /// mention them.
    #[must_use]
    pub fn check(&self, sender: &str, text: &str, is_self: bool) -> Option<HighlightMatch> {
        let (regex, outcome) = self.username.as_ref()?;
        if is_self || self.blacklist.iter().any(|entry| entry.is_match(sender)) {
            return None;
        }
        regex
            .is_match(text.as_bytes())
            .unwrap_or(false)
            .then(|| outcome.clone())
    }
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
        Highlights::new(Some(name), &SavedHighlight::default(), Vec::new())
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
        let guest = Highlights::new(None, &SavedHighlight::default(), Vec::new());
        assert_eq!(guest.check("bob", "anonymous", false), None);
    }

    #[test]
    fn defaults_and_saved_values() {
        let found = for_name("Cake").check("bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(YOUR_USERNAME_COLOR));
        assert!(found.show_in_mentions && found.alert);

        let saved: SavedHighlight = serde_json::from_str(
            r##"{"id":"yourusername","showInMentions":false,"alert":false,"backgroundColor":"#80102030"}"##,
        )
        .unwrap();
        let highlights = Highlights::new(Some("Cake"), &saved, Vec::new());
        let found = highlights.check("bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0x10, 0x20, 0x30, 0x80)));
        assert!(!found.show_in_mentions && !found.alert);
    }

    #[test]
    fn it_can_be_turned_off_or_left_without_colour() {
        let off: SavedHighlight = serde_json::from_str(r#"{"enabled":false}"#).unwrap();
        let highlights = Highlights::new(Some("Cake"), &off, Vec::new());
        assert_eq!(highlights.check("bob", "cake", false), None);

        let plain: SavedHighlight =
            serde_json::from_str(r#"{"backgroundColor":"none"}"#).unwrap();
        let highlights = Highlights::new(Some("Cake"), &plain, Vec::new());
        assert_eq!(highlights.check("bob", "cake", false).unwrap().color, None);
    }

    #[test]
    fn saved_sounds() {
        let sound = |json: &str| {
            let saved: SavedHighlight = serde_json::from_str(json).unwrap();
            let highlights = Highlights::new(Some("Cake"), &saved, Vec::new());
            highlights.check("bob", "cake", false).unwrap().sound
        };
        assert_eq!(sound("{}").as_deref(), Some("qrc:/sounds/ping2.wav"));
        assert_eq!(sound(r#"{"sound":""}"#), None);
        assert_eq!(
            sound(r#"{"sound":"004-yfjesse-notification"}"#).as_deref(),
            Some("qrc:/sounds/yfjesse-notification.wav")
        );
        assert_eq!(
            sound(r#"{"sound":"file:///ping.mp3"}"#).as_deref(),
            Some("file:///ping.mp3")
        );
    }

    #[test]
    fn blacklisted_senders_never_match() {
        let blacklist: Vec<BlacklistedSender> = serde_json::from_str(
            r#"[{"pattern":"Spammer"},{"pattern":"bot$","regex":true}]"#,
        )
        .unwrap();
        let highlights = Highlights::new(Some("Cake"), &SavedHighlight::default(), blacklist);
        assert_eq!(highlights.check("spammer", "cake", false), None);
        assert_eq!(highlights.check("ModBot", "cake", false), None);
        assert!(highlights.check("bob", "cake", false).is_some());
    }
}
