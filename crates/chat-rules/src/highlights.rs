// SPDX-License-Identifier: MIT
//! Highlights, from the `/highlighting` settings: the built-in ones, the user's phrases,
//! highlighted senders, badges and filters, and the blacklist of senders who never highlight.
//!
//! Ported from `src/controllers/highlights/`: `HighlightController`, the types under `types/`,
//! `Outcome` and `HighlightBlacklistUser`.

use chat_model::{
    color::Rgba,
    flags::MessageFlags,
    message::{AnnouncementColor, TwitchBadge},
};
use chat_util::irc_helpers::slash_key_value;
use pcre2::bytes::Regex;
use serde::Deserialize;

use crate::{
    filters::{Filter, Subject},
    pattern,
    sounds::resolve_default_sound,
};

/// What a built-in highlight looks for.
#[derive(Debug, Clone, Copy)]
enum Trigger {
    /// Another sender's text with the user's name in it.
    Username,
    /// A whisper somebody sent to the user.
    Whisper,
    /// The user's own lines.
    OwnMessages,
    /// Lines with any of these flags.
    Flags(MessageFlags),
    /// Another sender's reply in a thread the user subscribed to.
    SubscribedThread,
    /// Announcements, which can bring their own colour.
    Announcement,
}

/// What a highlight does where nothing is saved.
#[derive(Debug, Clone, Copy)]
struct Defaults {
    enabled: bool,
    color: Rgba,
    show_in_mentions: bool,
    alert: bool,
    /// A built-in sound's ID; empty for no sound.
    sound: &'static str,
}

/// The defaults of the user's phrases and senders.
const USER_DEFINED: Defaults = Defaults {
    enabled: true,
    color: Rgba::new(127, 63, 73, 127),
    show_in_mentions: true,
    alert: true,
    sound: "",
};

/// A built-in highlight that only colours its lines.
const fn colored(color: Rgba) -> Defaults {
    Defaults {
        enabled: true,
        color,
        show_in_mentions: false,
        alert: false,
        sound: "",
    }
}

/// The built-in highlights by ID, in the order the settings list them by default.
const BUILT_IN: [(&str, Trigger, Defaults); 19] = [
    (
        "firstmessage",
        Trigger::Flags(MessageFlags::FIRST_MESSAGE),
        colored(Rgba::new(72, 127, 63, 60)),
    ),
    (
        "watchstreak",
        Trigger::Flags(MessageFlags::WATCH_STREAK),
        colored(Rgba::new(0, 130, 255, 70)),
    ),
    (
        "subscriptions",
        Trigger::Flags(MessageFlags::SUBSCRIPTION),
        colored(Rgba::new(196, 102, 255, 100)),
    ),
    (
        "whispers",
        Trigger::Whisper,
        colored(Rgba::new(127, 63, 73, 127)),
    ),
    (
        "yourusername",
        Trigger::Username,
        Defaults {
            sound: "001-ping2",
            ..USER_DEFINED
        },
    ),
    (
        "yourmessages",
        Trigger::OwnMessages,
        Defaults {
            enabled: false,
            ..colored(Rgba::new(0, 118, 221, 115))
        },
    ),
    (
        "subscribedthread",
        Trigger::SubscribedThread,
        Defaults {
            sound: "001-ping2",
            color: Rgba::new(143, 48, 24, 60),
            ..USER_DEFINED
        },
    ),
    (
        "announcements",
        Trigger::Announcement,
        colored(Rgba::new(255, 102, 237, 100)),
    ),
    (
        "channelpoints",
        Trigger::Flags(
            MessageFlags::REDEEMED_HIGHLIGHT.union(MessageFlags::REDEEMED_CHANNEL_POINT_REWARD),
        ),
        colored(Rgba::new(28, 126, 141, 60)),
    ),
    (
        "automodcaught",
        Trigger::Flags(
            MessageFlags::AUTO_MOD_OFFENDING_MESSAGE
                .union(MessageFlags::AUTO_MOD_OFFENDING_MESSAGE_HEADER),
        ),
        colored(Rgba::new(64, 64, 64, 127)),
    ),
    (
        "lowtrustuser",
        Trigger::Flags(MessageFlags::LOW_TRUST_USERS),
        colored(Rgba::new(64, 64, 64, 127)),
    ),
    (
        "uncategorizednotification",
        Trigger::Flags(MessageFlags::UNCATEGORIZED_NOTIFICATION),
        colored(Rgba::new(196, 102, 255, 100)),
    ),
    (
        "dggsubscription",
        Trigger::Flags(MessageFlags::DGG_SUBSCRIPTION),
        colored(Rgba::new(196, 102, 255, 100)),
    ),
    (
        "dgggift",
        Trigger::Flags(MessageFlags::DGG_GIFT),
        colored(Rgba::new(255, 102, 178, 100)),
    ),
    (
        "dggdonation",
        Trigger::Flags(MessageFlags::DGG_DONATION),
        colored(Rgba::new(80, 200, 120, 100)),
    ),
    (
        "dggspotlight",
        Trigger::Flags(MessageFlags::DGG_SPOTLIGHT),
        colored(Rgba::new(255, 190, 60, 100)),
    ),
    (
        "dggbroadcast",
        Trigger::Flags(MessageFlags::DGG_BROADCAST),
        colored(Rgba::new(70, 160, 255, 100)),
    ),
    (
        "dggxpost",
        Trigger::Flags(MessageFlags::DGG_X_POST),
        colored(Rgba::new(200, 200, 200, 70)),
    ),
    (
        "dggvestaboard",
        Trigger::Flags(MessageFlags::DGG_VESTABOARD),
        colored(Rgba::new(0, 144, 255, 80)),
    ),
];

/// One entry of `/highlighting/highlights2`. A missing value means the highlight's default.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedHighlight {
    /// Which built-in highlight this is, or the ID of one of the user's.
    pub id: String,
    /// What the user called it; empty for the default name.
    pub name: String,
    /// `message`, `user`, `badge` or `filter` for the user's own highlights.
    #[serde(rename = "type")]
    pub kind: String,
    /// The phrase of a `message` highlight.
    pub pattern: String,
    /// Whether `pattern` is a regular expression.
    pub regex: Option<bool>,
    /// Whether `pattern` minds case.
    pub case_sensitive: Option<bool>,
    /// The expression of a `filter` highlight.
    pub filter_text: String,
    /// The sender of a `user` highlight.
    pub username: String,
    /// The badges of a `badge` highlight, such as `vip` or
    /// `predictions/blue-1,predictions/blue-2`.
    pub badge_name: String,
    /// Whether the `announcements` highlight gives coloured announcements its own colour.
    pub override_colored_announcements: Option<bool>,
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

/// How the settings speak of a built-in highlight.
struct Names {
    id: &'static str,
    /// `TYPE_NAME`
    kind: &'static str,
    /// `DEFAULT_NAME`
    name: &'static str,
    /// `DESCRIPTION`, empty for none.
    description: &'static str,
}

/// The constants of the types under `types/`, in the order of [`BUILT_IN`].
const NAMES: [Names; 19] = [
    Names {
        id: "firstmessage",
        kind: "First message",
        name: "First Messages",
        description: "",
    },
    Names {
        id: "watchstreak",
        kind: "Watch Streak",
        name: "Watch Streaks",
        description: "",
    },
    Names {
        id: "subscriptions",
        kind: "Subscriptions",
        name: "Subscriptions",
        description: "",
    },
    Names {
        id: "whispers",
        kind: "Whisper",
        name: "Whispers",
        description: "The background color only applies to inline whispers if\nthe \"Show Twitch whispers inline\" setting is enabled.",
    },
    Names {
        id: "yourusername",
        kind: "Your username",
        name: "Your Username",
        description: "",
    },
    Names {
        id: "yourmessages",
        kind: "Your message",
        name: "Your messages",
        description: "",
    },
    Names {
        id: "subscribedthread",
        kind: "Subscribed thread",
        name: "Subscribed Reply Threads",
        description: "",
    },
    Names {
        id: "announcements",
        kind: "Announcements",
        name: "Announcements",
        description: "",
    },
    Names {
        id: "channelpoints",
        kind: "Channel point redemption",
        name: "Channel Point Redemptions",
        description: "",
    },
    Names {
        id: "automodcaught",
        kind: "AutoMod Caught Message",
        name: "AutoMod Caught Messages",
        description: "",
    },
    Names {
        id: "lowtrustuser",
        kind: "Low trust user",
        name: "Low Trust User",
        description: "",
    },
    Names {
        id: "uncategorizednotification",
        kind: "Uncategorized notification",
        name: "Uncategorized Notification",
        description: "Any notification that isn't categorized,\nor too rare to have its own category.\nExamples include subscription upgrades from Prime subs.",
    },
    Names {
        id: "dggsubscription",
        kind: "DGG subscriptions",
        name: "DGG Subscriptions",
        description: "A destiny.gg subscription (SUBSCRIPTION event).",
    },
    Names {
        id: "dgggift",
        kind: "DGG gifted subscriptions",
        name: "DGG Gifted Subscriptions",
        description: "A destiny.gg gifted subscription or mass gift\n(GIFTSUB and MASSGIFT events).",
    },
    Names {
        id: "dggdonation",
        kind: "DGG donations",
        name: "DGG Donations",
        description: "A destiny.gg donation (DONATION event).",
    },
    Names {
        id: "dggspotlight",
        kind: "DGG spotlights",
        name: "DGG Spotlights",
        description: "A destiny.gg spotlighted message (SPOTLIGHT event).",
    },
    Names {
        id: "dggbroadcast",
        kind: "DGG broadcasts",
        name: "DGG Broadcasts",
        description: "A destiny.gg broadcast from a moderator or a bot (BROADCAST event).",
    },
    Names {
        id: "dggxpost",
        kind: "DGG X posts",
        name: "DGG X Posts",
        description: "A destiny.gg X post (XPOST event).",
    },
    Names {
        id: "dggvestaboard",
        kind: "DGG Vestaboard",
        name: "DGG Vestaboard",
        description: "A destiny.gg Vestaboard event (VESTABOARD_LEAD, VESTABOARD_HOURLY or VESTABOARD_RESET).",
    },
];

impl SavedHighlight {
    /// The IDs of the built-in highlights, in the order the settings list them by default.
    pub fn built_in_ids() -> impl Iterator<Item = &'static str> {
        BUILT_IN.iter().map(|&(id, ..)| id)
    }

    fn defaults(&self) -> Defaults {
        BUILT_IN
            .iter()
            .find(|(id, ..)| *id == self.id)
            .map_or(USER_DEFINED, |&(.., defaults)| defaults)
    }

    fn names(&self) -> Option<&'static Names> {
        NAMES.iter().find(|names| names.id == self.id)
    }

    /// Whether the user added it, and so may remove it (`isUserDefined`).
    #[must_use]
    pub fn is_user_defined(&self) -> bool {
        self.names().is_none()
    }

    /// Whether it is on (`isEnabled`).
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.enabled.unwrap_or(self.defaults().enabled)
    }

    /// Whether matches are also listed in mentions (`shouldShowInMentions`).
    #[must_use]
    pub fn shows_in_mentions(&self) -> bool {
        let default = self.defaults().show_in_mentions;
        self.show_in_mentions.unwrap_or(default)
    }

    /// Whether matches flash the window (`shouldAlert`).
    #[must_use]
    pub fn alerts(&self) -> bool {
        self.alert.unwrap_or(self.defaults().alert)
    }

    /// Its sound's ID or file URL; empty for none (`getSound`).
    #[must_use]
    pub fn sound_id(&self) -> &str {
        self.sound.as_deref().unwrap_or(self.defaults().sound)
    }

    /// What to play for its sound, if any.
    #[must_use]
    pub fn sound_url(&self) -> Option<String> {
        sound_url(self.sound_id())
    }

    /// Its colour, on or off; `None` if it was taken away (`getBackgroundColor`).
    #[must_use]
    pub fn color(&self) -> Option<Rgba> {
        match &self.background_color {
            Some(text) => parse_color(text),
            None => Some(self.defaults().color),
        }
    }

    /// The colour it paints a line with while it is on, saved or its default
    /// (`ColorProvider::recentColors`).
    #[must_use]
    pub fn shown_color(&self) -> Option<Rgba> {
        self.color().filter(|_| self.is_enabled())
    }

    /// What kind of highlight it is (`getHighlightTypeName`).
    #[must_use]
    pub fn type_name(&self) -> &'static str {
        match (self.names(), self.kind.as_str()) {
            (Some(names), _) => names.kind,
            (None, "user") => "User",
            (None, "badge") => "Badge",
            (None, "filter") => "Filter",
            (None, _) => "Message",
        }
    }

    /// What a built-in one matches, if that needs saying.
    #[must_use]
    pub fn description(&self) -> Option<&'static str> {
        let text = self.names()?.description;
        (!text.is_empty()).then_some(text)
    }

    /// Why it can't match: a filter that doesn't parse (`getError`).
    #[must_use]
    pub fn error(&self) -> Option<String> {
        if self.kind != "filter" || !self.is_user_defined() {
            return None;
        }
        Filter::parse(&self.filter_text).err()
    }

    /// The name it has unless the user gave it one (`getDefaultName`): a built-in highlight's
    /// own, or what one of the user's looks for.
    #[must_use]
    pub fn default_name(&self) -> &str {
        if let Some(names) = self.names() {
            return names.name;
        }
        match self.kind.as_str() {
            "user" => &self.username,
            "filter" => &self.filter_text,
            "badge" => {
                let mut badges = BADGES.iter();
                let badge = badges.find(|(_, name)| *name == self.badge_name);
                badge.map_or("", |(shown, _)| shown)
            }
            _ => &self.pattern,
        }
    }

    /// What the settings list it as (`getName`).
    #[must_use]
    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            self.default_name()
        } else {
            &self.name
        }
    }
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
    /// Whether the entry is about `sender`.
    #[must_use]
    pub fn is_match(&self, sender: &str) -> bool {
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

/// What highlights are told about a line.
#[derive(Debug, Clone, Copy, Default)]
pub struct Line<'a> {
    /// The sender's name; empty for lines without one.
    pub sender: &'a str,
    /// What was said.
    pub text: &'a str,
    /// The message's flags, which tell the kinds of event apart.
    pub flags: MessageFlags,
    /// The user's own line.
    pub is_self: bool,
    /// A whisper somebody sent to the user.
    pub received_whisper: bool,
    /// The sender's Twitch badges, in shared chat those of both channels.
    pub badges: &'a [TwitchBadge],
    /// The colour of an announcement.
    pub announcement_color: AnnouncementColor,
    /// What filter highlights can ask about.
    pub subject: Subject<'a>,
}

/// What makes one highlight match.
#[derive(Debug)]
enum Matcher {
    /// Text that the user didn't send themselves: their name, or a phrase.
    Text(Regex),
    /// Everything a sender says, by their name in lower case.
    Sender(String),
    /// Any of these badges, with a version for `key/version`.
    Badges(Vec<(String, Option<String>)>),
    Whisper,
    OwnMessages,
    Flags(MessageFlags),
    SubscribedThread,
    Announcement {
        /// Whether to use the highlight's colour for coloured announcements too.
        override_color: bool,
    },
    Filter(Filter),
}

impl Matcher {
    fn is_match(&self, line: &Line<'_>) -> bool {
        match self {
            Self::Text(regex) => {
                !line.is_self && regex.is_match(line.text.as_bytes()).unwrap_or(false)
            }
            Self::Sender(name) => line.sender.to_lowercase() == *name,
            Self::Whisper => line.received_whisper,
            Self::OwnMessages => line.is_self,
            Self::Flags(flags) => line.flags.intersects(*flags),
            Self::SubscribedThread => {
                !line.is_self && line.flags.contains(MessageFlags::SUBSCRIBED_THREAD)
            }
            Self::Announcement { .. } => line.flags.contains(MessageFlags::ANNOUNCEMENT),
            Self::Badges(wanted) => line.badges.iter().any(|badge| {
                wanted.iter().any(|(key, version)| {
                    key.eq_ignore_ascii_case(&badge.key)
                        && version
                            .as_ref()
                            .is_none_or(|version| version.eq_ignore_ascii_case(&badge.value))
                })
            }),
            Self::Filter(filter) => filter.matches(&line.subject),
        }
    }

    /// The colour that replaces the highlight's for `line`.
    fn color(&self, line: &Line<'_>) -> Option<Rgba> {
        if !matches!(
            self,
            Self::Announcement {
                override_color: false
            }
        ) {
            return None;
        }
        match line.announcement_color {
            AnnouncementColor::Blue => Some(Rgba::new(102, 148, 255, 100)),
            AnnouncementColor::Green => Some(Rgba::new(96, 255, 96, 100)),
            AnnouncementColor::Orange => Some(Rgba::new(233, 210, 0, 100)),
            AnnouncementColor::Purple => Some(Rgba::new(255, 102, 237, 100)),
            AnnouncementColor::Primary => None,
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
    /// `username` is that of the logged-in account; `None` for a guest. A built-in highlight
    /// that `saved` doesn't list runs with its defaults.
    #[must_use]
    pub fn new(
        username: Option<&str>,
        saved: &[SavedHighlight],
        blacklist: Vec<BlacklistedSender>,
    ) -> Self {
        let unlisted: Vec<SavedHighlight> = BUILT_IN
            .iter()
            .filter(|(id, ..)| !saved.iter().any(|entry| entry.id == *id))
            .map(|(id, ..)| SavedHighlight {
                id: (*id).to_owned(),
                ..SavedHighlight::default()
            })
            .collect();
        let rules = saved
            .iter()
            .chain(&unlisted)
            .filter_map(|entry| rule(username, entry))
            .collect();
        Self { rules, blacklist }
    }

    /// What highlights `line`, if anything. Of several matches, the first with a colour gives
    /// the colour and the first with a sound gives the sound.
    #[must_use]
    pub fn check(&self, line: &Line<'_>) -> Option<HighlightMatch> {
        if self
            .blacklist
            .iter()
            .any(|entry| entry.is_match(line.sender))
        {
            return None;
        }
        self.rules
            .iter()
            .filter(|(matcher, _)| matcher.is_match(line))
            .map(|(matcher, outcome)| HighlightMatch {
                color: matcher.color(line).or(outcome.color),
                ..outcome.clone()
            })
            .reduce(|mut all, next| {
                all.color = all.color.or(next.color);
                all.sound = all.sound.or(next.sound);
                all.show_in_mentions |= next.show_in_mentions;
                all.alert |= next.alert;
                all
            })
    }
}

/// The matcher and outcome of one entry. `None` if it is off, of an unknown type, or can never
/// match.
fn rule(username: Option<&str>, saved: &SavedHighlight) -> Option<(Matcher, HighlightMatch)> {
    let built_in = BUILT_IN.iter().find(|(id, ..)| *id == saved.id);
    if !saved.is_enabled() {
        return None;
    }
    let matcher = match built_in {
        Some(&(_, Trigger::Username, _)) => {
            let name = username.filter(|name| !name.is_empty())?;
            Matcher::Text(pattern::compile(&whole_word(name), false)?)
        }
        Some(&(_, Trigger::Whisper, _)) => Matcher::Whisper,
        Some(&(_, Trigger::OwnMessages, _)) => Matcher::OwnMessages,
        Some(&(_, Trigger::Flags(flags), _)) => Matcher::Flags(flags),
        Some(&(_, Trigger::SubscribedThread, _)) => Matcher::SubscribedThread,
        Some(&(_, Trigger::Announcement, _)) => Matcher::Announcement {
            override_color: saved.override_colored_announcements.unwrap_or(false),
        },
        None if saved.kind == "message" && !saved.pattern.is_empty() => {
            let phrase = if saved.regex.unwrap_or(false) {
                saved.pattern.clone()
            } else {
                whole_word(&saved.pattern)
            };
            let case_sensitive = saved.case_sensitive.unwrap_or(false);
            Matcher::Text(pattern::compile(&phrase, case_sensitive)?)
        }
        None if saved.kind == "user" && !saved.username.is_empty() => {
            Matcher::Sender(saved.username.to_lowercase())
        }
        None if saved.kind == "badge" && !saved.badge_name.is_empty() => {
            Matcher::Badges(wanted_badges(&saved.badge_name))
        }
        // one that doesn't parse never matches
        None if saved.kind == "filter" => Matcher::Filter(Filter::parse(&saved.filter_text).ok()?),
        None => return None,
    };
    let outcome = HighlightMatch {
        color: saved.color(),
        show_in_mentions: saved.shows_in_mentions(),
        alert: saved.alerts(),
        sound: saved.sound_url(),
    };
    Some((matcher, outcome))
}

/// The Twitch badges to choose from (`twitchBadges`): how each is shown, and how it is saved.
pub const BADGES: [(&str, &str); 11] = [
    ("Broadcaster", "broadcaster"),
    ("Admin", "admin"),
    ("Staff", "staff"),
    ("Moderator", "moderator"),
    ("Lead Moderator", "lead_moderator"),
    ("Verified", "partner"),
    ("VIP", "vip"),
    ("Founder", "founder"),
    ("Subscriber", "subscriber"),
    ("Predicted Blue", "predictions/blue-1,predictions/blue-2"),
    ("Predicted Pink", "predictions/pink-2,predictions/pink-1"),
];

/// Reads a comma-separated list of badges. If one has a version, all are compared with theirs.
fn wanted_badges(names: &str) -> Vec<(String, Option<String>)> {
    let has_versions = names.contains('/');
    names
        .split(',')
        .map(|name| {
            if has_versions {
                let (key, version) = slash_key_value(name);
                (key.to_owned(), Some(version.to_owned()))
            } else {
                (name.to_owned(), None)
            }
        })
        .collect()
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
pub(crate) fn parse_color(text: &str) -> Option<Rgba> {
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

    fn said(
        highlights: &Highlights,
        sender: &str,
        text: &str,
        is_self: bool,
    ) -> Option<HighlightMatch> {
        highlights.check(&Line {
            sender,
            text,
            is_self,
            ..Line::default()
        })
    }

    fn saved(json: &str) -> Vec<SavedHighlight> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn the_name_matches_as_a_whole_word_in_any_case() {
        let highlights = for_name("Cake");
        for text in ["cake", "hi CAKE!", "@Cake hello", "what, cake?"] {
            assert!(said(&highlights, "bob", text, false).is_some(), "{text}");
        }
        for text in ["cakes", "pancake", "cake_2", ""] {
            assert!(said(&highlights, "bob", text, false).is_none(), "{text}");
        }
    }

    #[test]
    fn own_messages_and_guests_never_match() {
        assert_eq!(said(&for_name("Cake"), "cake", "cake", true), None);
        let guest = Highlights::new(None, &[], Vec::new());
        assert_eq!(said(&guest, "bob", "anonymous", false), None);
    }

    #[test]
    fn defaults_and_saved_values() {
        let found = said(&for_name("Cake"), "bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(USER_DEFINED.color));
        assert!(found.show_in_mentions && found.alert);

        let entries = saved(
            r##"[{"id":"yourusername","showInMentions":false,"alert":false,"backgroundColor":"#80102030"}]"##,
        );
        let highlights = Highlights::new(Some("Cake"), &entries, Vec::new());
        let found = said(&highlights, "bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0x10, 0x20, 0x30, 0x80)));
        assert!(!found.show_in_mentions && !found.alert);
    }

    #[test]
    fn it_can_be_turned_off_or_left_without_colour() {
        let off = saved(r#"[{"id":"yourusername","enabled":false}]"#);
        let highlights = Highlights::new(Some("Cake"), &off, Vec::new());
        assert_eq!(said(&highlights, "bob", "cake", false), None);

        let plain = saved(r#"[{"id":"yourusername","backgroundColor":"none"}]"#);
        let highlights = Highlights::new(Some("Cake"), &plain, Vec::new());
        assert_eq!(said(&highlights, "bob", "cake", false).unwrap().color, None);
    }

    #[test]
    fn saved_sounds() {
        let sound = |json: &str| {
            let entries = saved(&format!("[{json}]"));
            let highlights = Highlights::new(Some("Cake"), &entries, Vec::new());
            said(&highlights, "bob", "cake", false).unwrap().sound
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
        assert_eq!(said(&highlights, "spammer", "cake", false), None);
        assert_eq!(said(&highlights, "ModBot", "cake", false), None);
        assert!(said(&highlights, "bob", "cake", false).is_some());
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
            assert!(said(&highlights, "bob", text, false).is_some(), "{text}");
        }
        for text in ["cake days", "PIES", "("] {
            assert!(said(&highlights, "bob", text, false).is_none(), "{text}");
        }
        assert_eq!(said(&highlights, "me", "cake day", true), None);
        // no sound unless one is saved
        assert_eq!(said(&highlights, "bob", "pies", false).unwrap().sound, None);
    }

    #[test]
    fn highlighted_senders_match_in_any_case() {
        let entries = saved(r#"[{"id":"a","type":"user","username":"Destiny"}]"#);
        let highlights = Highlights::new(None, &entries, Vec::new());
        assert!(said(&highlights, "destiny", "hi", false).is_some());
        assert_eq!(said(&highlights, "destiny2", "hi", false), None);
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
        let found = said(&highlights, "bob", "cake", false).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0x10, 0x20, 0x30, 255)));
        assert_eq!(
            found.sound.as_deref(),
            Some("qrc:/sounds/yfjesse-notification.wav")
        );
        assert!(found.show_in_mentions && found.alert);
    }

    #[test]
    fn events_are_coloured_by_their_flag_without_alerting() {
        let highlights = Highlights::new(None, &[], Vec::new());
        let donation = Line {
            flags: MessageFlags::DGG_DONATION,
            ..Line::default()
        };
        let found = highlights.check(&donation).unwrap();
        assert_eq!(found.color, Some(Rgba::new(80, 200, 120, 100)));
        assert!(!found.show_in_mentions && !found.alert);
        assert_eq!(found.sound, None);

        let off = saved(r#"[{"id":"dggdonation","enabled":false}]"#);
        let highlights = Highlights::new(None, &off, Vec::new());
        assert_eq!(highlights.check(&donation), None);
    }

    /// `tests/src/HighlightCommon.cpp`. Its `getID` case is the `id` field itself, and the
    /// announcements highlight is Twitch's (WP-404).
    #[test]
    fn cpp_names() {
        let mut phrase = SavedHighlight {
            id: "123".to_owned(),
            kind: "message".to_owned(),
            pattern: "message pattern".to_owned(),
            name: "this is not being checked".to_owned(),
            ..SavedHighlight::default()
        };
        assert_eq!(phrase.default_name(), "message pattern");
        "message pattern 2".clone_into(&mut phrase.pattern);
        assert_eq!(phrase.default_name(), "message pattern 2");

        "message pattern".clone_into(&mut phrase.pattern);
        phrase.name.clear();
        assert_eq!(phrase.display_name(), "message pattern");
        "custom name".clone_into(&mut phrase.name);
        assert_eq!(phrase.display_name(), "custom name");

        let mut username = SavedHighlight {
            id: "yourusername".to_owned(),
            ..SavedHighlight::default()
        };
        assert_eq!(username.default_name(), "Your Username");
        assert_eq!(username.display_name(), "Your Username");
        "custom name".clone_into(&mut username.name);
        assert_eq!(username.display_name(), "custom name");
    }

    #[test]
    fn every_built_in_has_a_name() {
        assert!(SavedHighlight::built_in_ids().eq(NAMES.iter().map(|names| names.id)));
    }

    #[test]
    fn subscribed_threads_highlight_but_not_for_own_replies() {
        let thread = SavedHighlight {
            id: "subscribedthread".to_owned(),
            ..SavedHighlight::default()
        };
        assert_eq!(thread.display_name(), "Subscribed Reply Threads");
        assert_eq!(thread.color(), Some(Rgba::new(143, 48, 24, 60)));
        assert_eq!(thread.sound_id(), "001-ping2");
        assert!(!thread.is_user_defined());
        let highlights = Highlights::new(None, &[thread], Vec::new());
        let mut line = Line {
            flags: MessageFlags::SUBSCRIBED_THREAD,
            ..Line::default()
        };
        assert!(highlights.check(&line).is_some());
        line.is_self = true;
        assert_eq!(highlights.check(&line), None);
    }

    #[test]
    fn announcements_bring_their_colour_unless_overridden() {
        let color = |json: &str, announcement_color| {
            let highlights = Highlights::new(None, &saved(json), Vec::new());
            let line = Line {
                flags: MessageFlags::ANNOUNCEMENT,
                announcement_color,
                ..Line::default()
            };
            highlights.check(&line).unwrap().color.unwrap()
        };
        let own = Rgba::new(255, 102, 237, 100);
        let blue = Rgba::new(102, 148, 255, 100);
        assert_eq!(color("[]", AnnouncementColor::Primary), own);
        assert_eq!(color("[]", AnnouncementColor::Blue), blue);
        let overridden = r#"[{"id":"announcements","overrideColoredAnnouncements":true}]"#;
        assert_eq!(color(overridden, AnnouncementColor::Blue), own);
    }

    #[test]
    fn badge_highlights_are_called_like_their_badge() {
        let saved = |name: &str| SavedHighlight {
            id: "own".to_owned(),
            kind: "badge".to_owned(),
            badge_name: name.to_owned(),
            ..SavedHighlight::default()
        };
        for (shown, name) in BADGES {
            assert_eq!(saved(name).default_name(), shown);
        }
        assert_eq!(saved("unknown").default_name(), "");
    }

    #[test]
    fn badges_match_with_or_without_a_version() {
        let matches = |wanted: &str, key: &str, value: &str| {
            let entry = SavedHighlight {
                id: "1".to_owned(),
                kind: "badge".to_owned(),
                badge_name: wanted.to_owned(),
                ..SavedHighlight::default()
            };
            let badges = [TwitchBadge::new(key, value)];
            let line = Line {
                badges: &badges,
                ..Line::default()
            };
            Highlights::new(None, &[entry], Vec::new())
                .check(&line)
                .is_some()
        };
        assert!(matches("vip", "VIP", "1"));
        assert!(!matches("vip", "moderator", "1"));
        let blue = "predictions/blue-1,predictions/blue-2";
        assert!(matches(blue, "predictions", "blue-2"));
        assert!(!matches(blue, "predictions", "pink-2"));
        assert!(!matches("", "", ""));
    }

    #[test]
    fn a_filter_that_does_not_parse_says_why() {
        let mut filter = SavedHighlight {
            id: "1".to_owned(),
            kind: "filter".to_owned(),
            filter_text: "message.content contains \"a\"".to_owned(),
            ..SavedHighlight::default()
        };
        assert_eq!(filter.error(), None);
        filter.filter_text = "message.content contains".to_owned();
        assert!(filter.error().is_some());
    }

    #[test]
    fn whispers_and_own_messages() {
        let whisper = Line {
            received_whisper: true,
            ..Line::default()
        };
        let own = Line {
            is_self: true,
            ..Line::default()
        };
        let highlights = Highlights::new(None, &[], Vec::new());
        assert!(highlights.check(&whisper).is_some());
        // off unless turned on
        assert_eq!(highlights.check(&own), None);

        let on = saved(r#"[{"id":"yourmessages","enabled":true}]"#);
        let highlights = Highlights::new(None, &on, Vec::new());
        let found = highlights.check(&own).unwrap();
        assert_eq!(found.color, Some(Rgba::new(0, 118, 221, 115)));
    }
}
