// SPDX-License-Identifier: MIT
//! The settings of the General page that Twitch's messages brought: where they are saved and what
//! they start at. Ports their rows of `src/widgets/settingspages/GeneralPage.cpp` and
//! `src/singletons/Settings.hpp`. Owner: WP-410.

use std::collections::HashMap;

use app_core::SettingsStore;
use chat_model::message_similarity::SimilarityConfig;
use serde_json::Value;

pub(crate) const REPLY_BUTTON: &str = "/appearance/showReplyButton";
pub(crate) const REPLY_CONTEXT: &str = "/appearance/hideReplyContext";
pub(crate) const AUTO_CLOSE_THREADS: &str = "/behaviour/autoCloseThreadPopup";
pub(crate) const HIDE_SIMILAR: &str = "/similarity/hideSimilar";
pub(crate) const SIMILAR_HIGHLIGHTS: &str = "/similarity/shownSimilarTriggerHighlights";
pub(crate) const HIDE_DELETIONS: &str = "/appearance/messages/hideDeletionActions";
pub(crate) const LIVE_TITLE: &str = "/extraChannels/live/showTitle";
pub(crate) const WATCH_STREAK_HEADER: &str = "/appearance/messages/watchstreaks/showHeader";
pub(crate) const HIDE_RESTRICTED: &str = "/streamerMode/hideRestrictedUsers";
pub(crate) const BLOCKED_TERM_MESSAGES: &str = "/moderation/showBlockedTermAutomodMessages";
pub(crate) const COLLAPSE_LINES: &str = "/appearance/messages/collapseMessagesMinLines";
pub(crate) const GIGANTIFIED_SCALE: &str = "/emotes/gigantifiedScale";
pub(crate) const GIF_SCALE: &str = "/appearance/messages/twitchGifScale";
pub(crate) const HISTORY_URL: &str = "/misc/twitch/messageHistoryUrl";
pub(crate) const AUTHORITY_BADGES: &str = "/appearance/badges/GlobalAuthority";
pub(crate) const PREDICTION_BADGES: &str = "/appearance/badges/predictions";
pub(crate) const CHANNEL_BADGES: &str = "/appearance/badges/ChannelAuthority";
pub(crate) const SUBSCRIPTION_BADGES: &str = "/appearance/badges/subscription";
pub(crate) const CHATTERINO_BADGES: &str = "/appearance/badges/chatterino";
pub(crate) const FFZ_BADGES: &str = "/appearance/badges/ffz";
pub(crate) const SEVENTV_BADGES: &str = "/appearance/badges/seventv";
pub(crate) const BTTV_BADGES: &str = "/appearance/badges/bttv";
pub(crate) const SEVENTV_AVATARS: &str = "/misc/displaySevenTVAnimatedProfile";
/// How large thumbnails of links are, or 0.
pub(crate) const THUMBNAIL_SIZE: &str = "/appearance/thumbnailSize";
pub(crate) const HIDE_THUMBNAILS: &str = "/streamerMode/hideLinkThumbnails";
pub(crate) const SUPPRESS_LIVE: &str = "/streamerMode/supressLiveNotifications";
pub(crate) const ZERO_WIDTH: &str = "/emotes/enableZeroWidthEmotes";
pub(crate) const PAINTS: &str = "/misc/displaySevenTVPaints";
pub(crate) const PAINT_SHADOWS: &str = "/misc/displaySevenTVPaintShadows";
pub(crate) const LARGE_SHADOWS: &str = "/misc/largeSevenTVPaintShadows";
pub(crate) const SEND_WAIT: &str = "/appearance/messages/showSendWaitTimer";
pub(crate) const PULSE: &str = "/appearance/pulseTextInputOnSelfMessage";
pub(crate) const PRONOUNS: &str = "/misc/showPronouns";
pub(crate) const INLINE_WHISPERS: &str = "/whispers/enableInlineWhispers";
pub(crate) const HIGHLIGHT_MENTIONS: &str = "/highlighting/mentions";
pub(crate) const ALWAYS_SHOW_PIN: &str = "/behaviour/alwaysShowPinnedMessage";
pub(crate) const STREAMS_PRIVATE: &str = "/misc/openStreamsIncognito";
/// What goes before a channel's address to open it in a player. Of the External tools page.
pub(crate) const CUSTOM_PLAYER: &str = "/external/urischeme";

/// A checkbox: its label, where it is saved, and what is saved at first.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Flag {
    pub(crate) label: &'static str,
    pub(crate) path: &'static str,
    pub(crate) default: bool,
    /// Ticked while the saved value is false.
    pub(crate) inverted: bool,
}

const fn flag(label: &'static str, path: &'static str, default: bool) -> Flag {
    Flag {
        label,
        path,
        default,
        inverted: false,
    }
}

const fn inverted(label: &'static str, path: &'static str) -> Flag {
    Flag {
        label,
        path,
        default: false,
        inverted: true,
    }
}

/// C++ gives this checkbox the label of the channel emotes.
pub(crate) const PERSONAL_EMOTES: Flag =
    flag("Show 7TV channel emotes", "/emotes/seventv/personal", true);

/// Shares its label with the checkbox for emotes.
pub(crate) const LINK_TIPS: Flag = flag("Enable", "/links/linkInfoTooltip", false);

#[rustfmt::skip]
pub(crate) const FLAGS: &[Flag] = &[
    flag("Show countdown on slow mode or when timed out", SEND_WAIT, false),
    flag("Pulse text input when one of your messages is successfully sent", PULSE, false),
    flag("Hide link thumbnails", HIDE_THUMBNAILS, true),
    flag("Unshorten links", "/links/unshortLinks", false),
    flag("Display 7TV Paints", PAINTS, true),
    flag("Display 7TV Paint Shadows", PAINT_SHADOWS, true),
    flag("Use larger 7TV Paint Shadows", LARGE_SHADOWS, true),
    flag("Allow sending duplicate messages", "/behaviour/allowDuplicateMessages", true),
    flag("Correct ASCII art wrapping", "/appearance/messages/wrapAsciiArt", false),
    flag("Show watch streak header", WATCH_STREAK_HEADER, true),
    flag("Show Twitch GIFs", "/appearance/messages/showTwitchGifs", true),
    flag("Enable zero-width emotes", ZERO_WIDTH, true),
    flag("Show unlisted 7TV emotes", "/emotes/showUnlistedSevenTVEmotes", false),
    flag("Show BetterTTV global emotes", "/emotes/bttv/global", true),
    flag("Show BetterTTV channel emotes", "/emotes/bttv/channel", true),
    flag("Enable BetterTTV live emote updates (requires restart)", "/emotes/bttv/liveupdates", true),
    flag("Send activity to BetterTTV", "/emotes/bttv/sendActivity", true),
    flag("Show FrankerFaceZ global emotes", "/emotes/ffz/global", true),
    flag("Show FrankerFaceZ channel emotes", "/emotes/ffz/channel", true),
    flag("Show 7TV global emotes", "/emotes/seventv/global", true),
    flag("Show 7TV channel emotes", "/emotes/seventv/channel", true),
    flag("Enable 7TV live emote updates (requires restart)", "/emotes/seventv/eventapi", true),
    flag("Send activity to 7TV", "/emotes/seventv/sendActivity", true),
    flag("Hide messages from restricted users", HIDE_RESTRICTED, true),
    flag("Hide blocked terms", "/streamerMode/hideBlockedTermText", true),
    flag("Suppress Live Notifications", SUPPRESS_LIVE, false),
    flag("Suppress Inline Whispers", "/streamerMode/suppressInlineWhispers", true),
    flag("Enable similarity checks", "/similarity/similarityEnabled", false),
    flag("Only if by the same user", "/similarity/hideSimilarBySameUser", true),
    flag("Hide my own messages", "/similarity/hideSimilarMyself", false),
    flag("Receive notification sounds from hidden messages", SIMILAR_HIGHLIGHTS, false),
    flag("Authority", AUTHORITY_BADGES, true),
    flag("Predictions", PREDICTION_BADGES, true),
    flag("Channel", CHANNEL_BADGES, true),
    flag("Subscriber ", SUBSCRIPTION_BADGES, true),
    flag("Chatterino", CHATTERINO_BADGES, true),
    flag("FrankerFaceZ", FFZ_BADGES, true),
    flag("7TV", SEVENTV_BADGES, true),
    flag("BetterTTV", BTTV_BADGES, true),
    flag("Use custom FrankerFaceZ moderator badges", "/appearance/badges/useCustomFfzModeratorBadges", true),
    flag("Use custom FrankerFaceZ VIP badges", "/appearance/badges/useCustomFfzVipBadges", true),
    flag("Animate 7TV badges", "/appearance/badges/animateSeventv", true),
    flag("Load AVIF images", "/emotes/allowAvif", true),
    inverted("Show deletions of single messages", HIDE_DELETIONS),
    flag("Colorize users without color set (gray names)", "/appearance/messages/colorizeNicknames", true),
    flag("Mention users with a comma", "/behaviour/mentionUsersWithComma", true),
    flag("Show joined users (< 1000 chatters)", "/behaviour/showJoins", false),
    flag("Show parted users (< 1000 chatters)", "/behaviour/showParts", false),
    flag("Show stream title in live message", LIVE_TITLE, false),
    flag("Try to find usernames without @ prefix", "/appearance/messages/findAllUsernames", false),
    flag("Always include broadcaster in user completions", "/behaviour/autocompletion/alwaysIncludeBroadcasterInUserCompletions", true),
    flag("Only search for username autocompletion with an @", "/behaviour/autocompletion/userCompletionOnlyWithAt", false),
    flag("Show Twitch whispers inline", INLINE_WHISPERS, true),
    flag("Automatically subscribe to participated reply threads", "/behaviour/autoSubToParticipatedThreads", true),
    flag("Load message history on connect", "/misc/twitch/loadMessageHistoryOnConnect", true),
    flag("Combine multiple bit tips into one", "/emotes/stackBits", false),
    flag("Messages in /mentions highlights tab", HIGHLIGHT_MENTIONS, true),
    inverted("Show message reply context", REPLY_CONTEXT),
    flag("Show message reply button", REPLY_BUTTON, false),
    flag("Automatically close reply thread popup when it loses focus", AUTO_CLOSE_THREADS, false),
    flag("Strip leading mention in replies", "/appearance/stripReplyMention", true),
    flag("Show shared chat badge for all messages", "/behaviour/sharedChatAlwaysShowBadge", true),
    flag("Show 7TV Animated Profile Picture", SEVENTV_AVATARS, true),
    flag("Show user's pronouns in user card", PRONOUNS, false),
    flag("Always show pinned channel message", ALWAYS_SHOW_PIN, false),
    flag("Open streams and players in incognito/private mode", STREAMS_PRIVATE, true),
];

/// What a dropdown offers.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Choices {
    /// Saved as a number.
    Number(&'static [(&'static str, i64)]),
    /// Saved as a number with a fraction.
    Factor(&'static [(&'static str, f64)]),
    /// Saved as its name.
    Name(&'static [&'static str]),
}

/// A dropdown: its label, where it is saved, and what is saved at first.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pick {
    pub(crate) label: &'static str,
    pub(crate) path: &'static str,
    default: Default,
    pub(crate) choices: Choices,
}

#[derive(Debug, Clone, Copy)]
enum Default {
    Number(i64),
    Factor(f64),
    Name(&'static str),
}

const fn number(
    label: &'static str,
    path: &'static str,
    default: i64,
    choices: &'static [(&'static str, i64)],
) -> Pick {
    Pick {
        label,
        path,
        default: Default::Number(default),
        choices: Choices::Number(choices),
    }
}

const fn factor(
    label: &'static str,
    path: &'static str,
    default: f64,
    choices: &'static [(&'static str, f64)],
) -> Pick {
    Pick {
        label,
        path,
        default: Default::Factor(default),
        choices: Choices::Factor(choices),
    }
}

const fn named(label: &'static str, path: &'static str, choices: &'static [&'static str]) -> Pick {
    Pick {
        label,
        path,
        default: Default::Name(choices[0]),
        choices: Choices::Name(choices),
    }
}

/// The dropdowns. Those that C++ also lets you type in have its choices only, and fixed choices
/// stand for its number boxes.
#[rustfmt::skip]
pub(crate) const PICKS: &[Pick] = &[
    factor("Twitch GIF size", GIF_SCALE, 1.0, &[
        ("0.5x", 0.5), ("0.75x", 0.75), ("Default", 1.0), ("1.25x", 1.25), ("1.4x (Twitch)", 1.4),
        ("1.5x", 1.5), ("2x", 2.0),
    ]),
    number("Limit message height", COLLAPSE_LINES, 0, &[
        ("Never", 0), ("2 lines", 2), ("3 lines", 3), ("4 lines", 4), ("5 lines", 5),
    ]),
    number("Limit length of deleted messages", "/behaviour/deletedMessageLengthLimit", 50, &[
        ("No limit", 0), ("50 characters", 50), ("100 characters", 100), ("200 characters", 200),
        ("300 characters", 300), ("400 characters", 400),
    ]),
    factor("Gigantified emote size", GIGANTIFIED_SCALE, 4.0, &[
        ("1x", 1.0), ("2x", 2.0), ("4x", 4.0),
    ]),
    factor("Similarity threshold", "/similarity/similarityPercentage", 0.9, &[
        ("0.5", 0.5), ("0.75", 0.75), ("0.9", 0.9),
    ]),
    number("Maximum delay between messages", "/similarity/hideSimilarMaxDelay", 5, &[
        ("5s", 5), ("10s", 10), ("15s", 15), ("30s", 30), ("60s", 60), ("120s", 120),
    ]),
    number("Amount of previous messages to check", "/similarity/hideSimilarMaxMessagesToCheck", 3, &[
        ("1", 1), ("2", 2), ("3", 3), ("4", 4), ("5", 5),
    ]),
    number("Username style", "/appearance/messages/usernameDisplayMode", 3, &[
        ("Username", 1), ("Localized name", 2), ("Username and localized name", 3),
    ]),
    number("Max number of history messages to load on connect", "/misc/twitch/messageHistoryLimit", 800, &[
        ("10", 10), ("50", 50), ("100", 100), ("200", 200), ("400", 400), ("800", 800),
    ]),
    number("Also show thumbnails if available", THUMBNAIL_SIZE, 0, &[
        ("Off", 0), ("Small", 100), ("Medium", 200), ("Large", 300),
    ]),
    named("Show blocked term automod messages", BLOCKED_TERM_MESSAGES, &["Always", "Never"]),
    number("Stack timeouts", "/moderation/timeoutStackStyle", 1, &[
        ("Stack", 0), ("Stack until timeout", 1), ("Don't stack", 2),
    ]),
    named("Chat send protocol", "/misc/chatSendProtocol", &["Default", "IRC", "Helix"]),
    number("Shared chat session status refresh interval", "/behaviour/sharedChatSessionRefreshInterval", 60, &[
        ("5s", 5), ("15s", 15), ("30s", 30), ("60s", 60), ("120s", 120), ("300s", 300), ("999s", 999),
    ]),
    named("Twitch read connection mode (requires restart)", "/misc/x-7tv/twitchReadConnectionMode",
        &["Authenticated", "Anonymous", "AnonymousParallel"]),
];

/// The saved values of these settings. One that isn't saved has its default.
#[derive(Debug, Clone, Default)]
pub(crate) struct MoreSettings(HashMap<&'static str, Value>);

fn paths() -> impl Iterator<Item = &'static str> {
    let flags = FLAGS.iter().map(|flag| flag.path);
    let picks = PICKS.iter().map(|pick| pick.path);
    let others = [
        PERSONAL_EMOTES.path,
        LINK_TIPS.path,
        REPLY_BUTTON,
        HIDE_SIMILAR,
        "/similarity/colorSimilarDisabled",
        CUSTOM_PLAYER,
    ];
    flags.chain(picks).chain(others)
}

impl MoreSettings {
    pub(crate) fn load(settings: &SettingsStore) -> Self {
        let saved = |path| settings.value(path).map(|value| (path, value));
        Self(paths().filter_map(saved).collect())
    }

    /// Takes a new value, if `path` is one of these settings.
    pub(crate) fn set(&mut self, path: &str, value: &Value) {
        if let Some(path) = paths().find(|known| *known == path) {
            self.0.insert(path, value.clone());
        }
    }

    /// Whether the setting is on, as it is saved.
    pub(crate) fn is_on(&self, path: &str) -> bool {
        let saved = self.0.get(path).and_then(Value::as_bool);
        saved.unwrap_or_else(|| {
            let known = FLAGS.iter().chain([&PERSONAL_EMOTES]);
            known
                .filter(|flag| flag.path == path)
                .any(|flag| flag.default)
        })
    }

    pub(crate) fn number(&self, path: &str) -> Option<i64> {
        self.0.get(path)?.as_i64()
    }

    pub(crate) fn chosen_name(&self, path: &str) -> Option<&str> {
        self.0.get(path)?.as_str()
    }

    /// How repeated messages are told.
    pub(crate) fn similarity(&self) -> SimilarityConfig {
        crate::twitch::similarity(&|path| self.0.get(path).cloned())
    }

    /// Which choice of the dropdown is saved, as it reads.
    pub(crate) fn chosen(&self, pick: &Pick) -> String {
        let saved = self.0.get(pick.path);
        match (pick.choices, pick.default) {
            (Choices::Number(choices), Default::Number(default)) => {
                let saved = saved.and_then(Value::as_i64).unwrap_or(default);
                let known = choices.iter().find(|(_, value)| *value == saved);
                known.map_or_else(|| saved.to_string(), |(name, _)| (*name).to_owned())
            }
            (Choices::Factor(choices), Default::Factor(default)) => {
                let saved = saved.and_then(Value::as_f64).unwrap_or(default);
                // C++ saves a `float`
                let known = choices
                    .iter()
                    .find(|(_, value)| (*value - saved).abs() < 0.001);
                known.map_or_else(|| saved.to_string(), |(name, _)| (*name).to_owned())
            }
            (Choices::Name(names), Default::Name(default)) => {
                let saved = saved.and_then(Value::as_str).unwrap_or(default);
                let known = names.iter().find(|name| name.eq_ignore_ascii_case(saved));
                (*known.unwrap_or(&default)).to_owned()
            }
            _ => String::new(),
        }
    }
}

impl Pick {
    /// Every choice, as it reads and as it is saved.
    pub(crate) fn values(&self) -> Vec<(String, Value)> {
        match self.choices {
            Choices::Number(choices) => choices
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.into()))
                .collect(),
            Choices::Factor(choices) => choices
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.into()))
                .collect(),
            Choices::Name(names) => names
                .iter()
                .map(|&name| (name.to_owned(), name.into()))
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unsaved_settings_have_the_cpp_defaults() {
        let mut settings = MoreSettings::default();
        assert!(settings.is_on(SEVENTV_BADGES) && settings.is_on(PERSONAL_EMOTES.path));
        assert!(!settings.is_on(REPLY_BUTTON) && !settings.is_on(HIDE_SIMILAR));
        let shown: Vec<_> = PICKS.iter().map(|pick| settings.chosen(pick)).collect();
        assert_eq!(
            shown,
            [
                "Default",
                "Never",
                "50 characters",
                "4x",
                "0.9",
                "5s",
                "3",
                "Username and localized name",
                "800",
                "Off",
                "Always",
                "Stack until timeout",
                "Default",
                "60s",
                "Authenticated"
            ]
        );
        settings.set("/similarity/similarityPercentage", &json!(0.75));
        settings.set("/misc/chatSendProtocol", &json!("Helix"));
        settings.set("/unknown", &json!(1));
        assert_eq!(settings.chosen(&PICKS[4]), "0.75");
        assert_eq!(settings.chosen(&PICKS[12]), "Helix");
        assert_eq!(settings.0.len(), 2);
    }
}
