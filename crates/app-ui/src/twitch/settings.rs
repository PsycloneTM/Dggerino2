// SPDX-License-Identifier: MIT
//! Reads what `settings.json` says about Twitch.

use chat_model::enums::UsernameDisplayMode;
use chat_model::message_similarity::SimilarityConfig;
use chat_model::message_sink::TimeoutStackStyle;
use chat_rules::ignores::ShowBlockedUsers;
use emote_providers::ProviderSettings;
use emote_providers::links::LinkSettings;
use serde_json::Value;
use twitch_chat::handler::HandlerSettings;
use twitch_chat::host::TwitchSettings;
use twitch_chat::message_builder::MessageSettings;
use twitch_irc::pool::ReadConnectionMode;

/// The values of a settings file, by path.
pub(super) struct Values<'a>(pub(super) &'a dyn Fn(&str) -> Option<Value>);

impl Values<'_> {
    pub(super) fn flag(&self, path: &str, default: bool) -> bool {
        let value = (self.0)(path).and_then(|value| value.as_bool());
        value.unwrap_or(default)
    }

    fn number<T: TryFrom<i64>>(&self, path: &str, default: T) -> T {
        let value = (self.0)(path).and_then(|value| value.as_i64());
        value
            .and_then(|value| value.try_into().ok())
            .unwrap_or(default)
    }

    fn text(&self, path: &str) -> String {
        match (self.0)(path) {
            Some(Value::String(text)) => text,
            _ => String::new(),
        }
    }
}

fn message_settings(values: &Values<'_>) -> MessageSettings {
    let display_mode = values.number("/appearance/messages/usernameDisplayMode", 3);
    MessageSettings {
        username_display_mode: UsernameDisplayMode::from_i32(display_mode).unwrap_or_default(),
        colorize_nicknames: values.flag("/appearance/messages/colorizeNicknames", true),
        ffz_moderator_badges: values.flag("/appearance/badges/useCustomFfzModeratorBadges", true),
        ffz_vip_badges: values.flag("/appearance/badges/useCustomFfzVipBadges", true),
        zero_width_emotes: values.flag("/emotes/enableZeroWidthEmotes", true),
        find_all_usernames: values.flag("/appearance/messages/findAllUsernames", false),
        wrap_ascii_art: values.flag("/appearance/messages/wrapAsciiArt", false),
        show_twitch_gifs: values.flag("/appearance/messages/showTwitchGifs", true),
        strip_reply_mention: values.flag("/appearance/stripReplyMention", true),
        hide_reply_context: values.flag("/appearance/hideReplyContext", false),
        stack_bits: values.flag("/emotes/stackBits", false),
        shared_chat_always_show_badge: values.flag("/behaviour/sharedChatAlwaysShowBadge", true),
        hide_blocked_users: values.flag("/ignore/enableTwitchBlockedUsers", true),
        show_blocked_users: ShowBlockedUsers::from_i32(
            values.number("/ignore/showBlockedUsers", 0),
        ),
    }
}

/// How repeated messages are told, as the setting that `value` finds by path say.
pub(crate) fn similarity(value: &dyn Fn(&str) -> Option<Value>) -> SimilarityConfig {
    let values = Values(value);
    let percentage = (values.0)("/similarity/similarityPercentage");
    let percentage = percentage.and_then(|value| value.as_f64()).unwrap_or(0.9);
    #[allow(clippy::cast_possible_truncation)]
    let percentage = percentage as f32;
    SimilarityConfig {
        enabled: values.flag("/similarity/similarityEnabled", false),
        hide_myself: values.flag("/similarity/hideSimilarMyself", false),
        by_same_user: values.flag("/similarity/hideSimilarBySameUser", true),
        max_messages_to_check: values.number("/similarity/hideSimilarMaxMessagesToCheck", 3),
        max_delay_secs: values.number("/similarity/hideSimilarMaxDelay", 5),
        percentage,
        color_disabled: values.flag("/similarity/colorSimilarDisabled", true),
    }
}

pub(super) fn twitch_settings(values: &Values<'_>, scrollback_limit: usize) -> TwitchSettings {
    let lines = HandlerSettings {
        message: message_settings(values),
        subscribe_to_own_threads: values.flag("/behaviour/autoSubToParticipatedThreads", true),
        hide_deletion_actions: values.flag("/appearance/messages/hideDeletionActions", false),
        deleted_message_length_limit: values.number("/behaviour/deletedMessageLengthLimit", 50),
        similarity: similarity(values.0),
        hide_similar: values.flag("/similarity/hideSimilar", false),
        shown_similar_trigger_highlights: values
            .flag("/similarity/shownSimilarTriggerHighlights", false),
    };
    let small_only = values.flag(
        "/behaviour/autocompletion/onlyFetchChattersForSmallerStreamers",
        true,
    );
    let small = values.number("/behaviour/autocompletion/smallStreamerLimit", 1000);
    let protocol = values.text("/misc/chatSendProtocol");
    TwitchSettings {
        lines,
        scrollback_limit,
        allow_duplicate_messages: values.flag("/behaviour/allowDuplicateMessages", true),
        send_with_api: protocol.eq_ignore_ascii_case("helix"),
        show_joins: values.flag("/behaviour/showJoins", false),
        show_parts: values.flag("/behaviour/showParts", false),
        load_history: values.flag("/misc/twitch/loadMessageHistoryOnConnect", true),
        history_limit: values.number("/misc/twitch/messageHistoryLimit", 800),
        history_url: history_url(values),
        show_title_in_live_message: values.flag("/extraChannels/live/showTitle", false),
        inline_whispers: values.flag("/whispers/enableInlineWhispers", true),
        max_viewers_for_chatters: small_only.then_some(small),
        shared_chat_refresh_seconds: values
            .number("/behaviour/sharedChatSessionRefreshInterval", 60),
    }
}

/// Where old messages come from. The environment goes before the setting.
fn history_url(values: &Values<'_>) -> String {
    match std::env::var("CHATTERINO2_RECENT_MESSAGES_URL") {
        Ok(url) if !url.is_empty() => url,
        _ => values.text("/misc/twitch/messageHistoryUrl"),
    }
}

pub(super) fn read_mode(values: &Values<'_>) -> ReadConnectionMode {
    let mode = values.text("/misc/x-7tv/twitchReadConnectionMode");
    match mode.to_ascii_lowercase().as_str() {
        "anonymous" => ReadConnectionMode::Anonymous,
        "anonymousparallel" => ReadConnectionMode::AnonymousParallel,
        _ => ReadConnectionMode::Authenticated,
    }
}

pub(super) fn timeout_stack_style(values: &Values<'_>) -> TimeoutStackStyle {
    match values.number("/moderation/timeoutStackStyle", 1) {
        0 => TimeoutStackStyle::StackHard,
        2 => TimeoutStackStyle::DontStack,
        _ => TimeoutStackStyle::DontStackBeyondUserMessage,
    }
}

pub(super) fn provider_settings(values: &Values<'_>) -> ProviderSettings {
    let bttv_channel = values.flag("/emotes/bttv/channel", true);
    let bttv_badges = values.flag("/appearance/badges/bttv", true);
    ProviderSettings {
        bttv_global: values.flag("/emotes/bttv/global", true),
        bttv_channel,
        bttv_live_updates: values.flag("/emotes/bttv/liveupdates", true)
            && (bttv_channel || bttv_badges),
        send_bttv_activity: values.flag("/emotes/bttv/sendActivity", true),
        ffz_global: values.flag("/emotes/ffz/global", true),
        ffz_channel: values.flag("/emotes/ffz/channel", true),
        seventv_global: values.flag("/emotes/seventv/global", true),
        seventv_channel: values.flag("/emotes/seventv/channel", true),
        seventv_personal: values.flag("/emotes/seventv/personal", true),
        seventv_events: values.flag("/emotes/seventv/eventapi", true),
        send_seventv_activity: values.flag("/emotes/seventv/sendActivity", true),
        show_unlisted_seventv: values.flag("/emotes/showUnlistedSevenTVEmotes", false),
        animate_seventv_badges: values.flag("/appearance/badges/animateSeventv", true),
        allow_avif: values.flag("/emotes/allowAvif", true),
    }
}

pub(super) fn link_settings(values: &Values<'_>) -> LinkSettings {
    LinkSettings {
        enabled: values.flag("/links/linkInfoTooltip", false),
        unshorten: values.flag("/links/unshortLinks", false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_saved_values_and_defaults() {
        let nothing = Values(&|_| None);
        let settings = twitch_settings(&nothing, 7);
        assert_eq!(settings.scrollback_limit, 7);
        assert_eq!(settings.max_viewers_for_chatters, Some(1000));
        assert_eq!(settings.history_limit, 800);
        assert!(!settings.send_with_api && settings.load_history);
        assert_eq!(read_mode(&nothing), ReadConnectionMode::Authenticated);

        let saved = Values(&|path| match path {
            "/misc/chatSendProtocol" => Some(json!("Helix")),
            "/misc/x-7tv/twitchReadConnectionMode" => Some(json!("AnonymousParallel")),
            "/behaviour/showJoins" => Some(json!(true)),
            "/misc/twitch/messageHistoryLimit" => Some(json!(-1)),
            "/moderation/timeoutStackStyle" => Some(json!(2)),
            "/emotes/bttv/channel" | "/appearance/badges/bttv" => Some(json!(false)),
            _ => None,
        });
        let settings = twitch_settings(&saved, 7);
        assert!(settings.send_with_api && settings.show_joins);
        assert_eq!(settings.history_limit, 800);
        assert_eq!(read_mode(&saved), ReadConnectionMode::AnonymousParallel);
        assert_eq!(timeout_stack_style(&saved), TimeoutStackStyle::DontStack);
        assert!(!provider_settings(&saved).bttv_live_updates);
    }
}
