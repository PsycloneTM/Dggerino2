// SPDX-License-Identifier: MIT
//! What Twitch's API answers. Ported from the structs in `src/providers/twitch/api/Helix.hpp`.
//!
//! Times are kept as the RFC 3339 text that Twitch sends.

use chat_model::enums::UsernameDisplayMode;
use serde_json::Value;

use crate::json::{FromJson, json_structs};

json_structs! {
    /// A user.
    User {
        /// The user's ID.
        id: String = "/id",
        /// The name in lower case.
        login: String = "/login",
        /// The name as shown.
        display_name: String = "/display_name",
        /// When the account was made.
        created_at: String = "/created_at",
        /// What the user wrote about themselves.
        description: String = "/description",
        /// The avatar's address.
        profile_image_url: String = "/profile_image_url",
    }

    /// Someone who follows a channel.
    ChannelFollower {
        /// The follower's ID.
        user_id: String = "/user_id",
        /// The name in lower case.
        user_login: String = "/user_login",
        /// The name as shown.
        user_name: String = "/user_name",
        /// Since when.
        followed_at: String = "/followed_at",
    }

    /// The followers of a channel.
    ChannelFollowers {
        /// How many there are.
        total: i64 = "/total",
        /// The user asked for, if they follow the channel.
        follower: Option<ChannelFollower> = "/data/0",
    }

    /// A live stream.
    Stream {
        /// The stream's ID.
        id: String = "/id",
        /// The streamer's ID.
        user_id: String = "/user_id",
        /// The streamer's name in lower case.
        user_login: String = "/user_login",
        /// The streamer's name as shown.
        user_name: String = "/user_name",
        /// The category's ID.
        game_id: String = "/game_id",
        /// The category's name.
        game_name: String = "/game_name",
        /// `live`, or empty after an error on Twitch's side.
        kind: String = "/type",
        /// The title.
        title: String = "/title",
        /// How many watch.
        viewer_count: i64 = "/viewer_count",
        /// Since when.
        started_at: String = "/started_at",
        /// The language's code.
        language: String = "/language",
        /// The preview's address, with `{width}` and `{height}` to fill in.
        thumbnail_url: String = "/thumbnail_url",
        /// The tags.
        tags: Vec<String> = "/tags",
    }

    /// A category.
    Game {
        /// The category's ID.
        id: String = "/id",
        /// The name.
        name: String = "/name",
        /// The box art's address.
        box_art_url: String = "/box_art_url",
    }

    /// A new clip.
    Clip {
        /// The clip's ID.
        id: String = "/id",
        /// Where it can be edited.
        edit_url: String = "/edit_url",
    }

    /// A channel's details.
    Channel {
        /// The streamer's ID.
        user_id: String = "/broadcaster_id",
        /// The streamer's name.
        name: String = "/broadcaster_name",
        /// The language's code.
        language: String = "/broadcaster_language",
        /// The category's ID.
        game_id: String = "/game_id",
        /// The category's name.
        game_name: String = "/game_name",
        /// The title.
        title: String = "/title",
    }

    /// A marked moment of a stream.
    StreamMarker {
        /// When it was made.
        created_at: String = "/created_at",
        /// What the user wrote for it.
        description: String = "/description",
        /// The marker's ID.
        id: String = "/id",
        /// How far into the stream it is.
        position_seconds: i64 = "/position_seconds",
    }

    /// A blocked user.
    Block {
        /// The user's ID.
        user_id: String = "/user_id",
        /// The name in lower case.
        user_login: String = "/user_login",
        /// The name as shown.
        display_name: String = "/display_name",
    }

    /// A cheermote.
    CheermoteSet {
        /// What comes before the number, such as `Cheer`.
        prefix: String = "/prefix",
        /// Where it can be used.
        kind: String = "/type",
        /// The looks for different amounts.
        tiers: Vec<CheermoteTier> = "/tiers",
    }

    /// How a cheermote looks from some amount on.
    CheermoteTier {
        /// The amount as text.
        id: String = "/id",
        /// `#RRGGBB`
        color: String = "/color",
        /// The smallest amount.
        min_bits: i64 = "/min_bits",
        /// Moving, for dark themes.
        dark_animated: CheermoteUrls = "/images/dark/animated",
        /// Still, for dark themes.
        dark_static: CheermoteUrls = "/images/dark/static",
        /// Moving, for light themes.
        light_animated: CheermoteUrls = "/images/light/animated",
        /// Still, for light themes.
        light_static: CheermoteUrls = "/images/light/static",
    }

    /// The addresses of a cheermote's image in three sizes.
    CheermoteUrls {
        /// 1x
        x1: String = "/1",
        /// 2x
        x2: String = "/2",
        /// 4x
        x4: String = "/4",
    }

    /// Whom an emote set belongs to.
    EmoteSetData {
        /// The set's ID.
        set_id: String = "/emote_set_id",
        /// The owner's ID.
        owner_id: String = "/owner_id",
        /// How the emotes are earned, such as `subscriptions`.
        emote_type: String = "/emote_type",
    }

    /// An emote of a channel or user.
    ChannelEmote {
        /// The emote's ID.
        id: String = "/id",
        /// The name.
        name: String = "/name",
        /// How it is earned, such as `follower`.
        kind: String = "/emote_type",
        /// The ID of its set.
        set_id: String = "/emote_set_id",
        /// The owner's ID.
        owner_id: String = "/owner_id",
    }

    /// A VIP or moderator.
    ChannelUser {
        /// The user's ID.
        user_id: String = "/user_id",
        /// The name as shown.
        user_name: String = "/user_name",
        /// The name in lower case.
        user_login: String = "/user_login",
    }

    /// One look of a badge.
    BadgeVersion {
        /// The version, such as the number of months.
        id: String = "/id",
        /// The small image.
        image_url_1x: String = "/image_url_1x",
        /// The medium image.
        image_url_2x: String = "/image_url_2x",
        /// The large image.
        image_url_4x: String = "/image_url_4x",
        /// The tooltip.
        title: String = "/title",
        /// What a click opens.
        click_url: String = "/click_url",
    }

    /// A badge.
    BadgeSet {
        /// The badge's ID, such as `subscriber`.
        set_id: String = "/set_id",
        /// Its looks.
        versions: Vec<BadgeVersion> = "/versions",
    }

    /// Why a message was not shown.
    DropReason {
        /// A code.
        code: String = "/code",
        /// The reason in words.
        message: String = "/message",
    }

    /// What became of a message.
    SentMessage {
        /// The message's ID.
        id: String = "/message_id",
        /// Whether it got through.
        is_sent: bool = "/is_sent",
        /// Why not.
        drop_reason: Option<DropReason> = "/drop_reason",
    }

    /// A channel that a user follows.
    FollowedChannel {
        /// The streamer's ID.
        broadcaster_id: String = "/broadcaster_id",
        /// The name in lower case.
        broadcaster_login: String = "/broadcaster_login",
        /// The name as shown.
        broadcaster_name: String = "/broadcaster_name",
        /// Since when.
        followed_at: String = "/followed_at",
    }

    /// An answer of a poll.
    PollChoice {
        /// The answer's ID.
        id: String = "/id",
        /// The answer.
        title: String = "/title",
        /// How many chose it.
        votes: i64 = "/votes",
    }

    /// A poll.
    Poll {
        /// The poll's ID.
        id: String = "/id",
        /// The question.
        title: String = "/title",
        /// The answers.
        choices: Vec<PollChoice> = "/choices",
        /// Such as `ACTIVE`.
        status: String = "/status",
    }

    /// An outcome of a prediction.
    PredictionOutcome {
        /// The outcome's ID.
        id: String = "/id",
        /// The outcome.
        title: String = "/title",
        /// How many bet on it.
        users: i64 = "/users",
        /// How much they bet.
        channel_points: i64 = "/channel_points",
    }

    /// A prediction.
    Prediction {
        /// The prediction's ID.
        id: String = "/id",
        /// The question.
        title: String = "/title",
        /// The outcome that won, if any did yet.
        winning_outcome_id: String = "/winning_outcome_id",
        /// Such as `LOCKED`.
        status: String = "/status",
        /// The outcomes.
        outcomes: Vec<PredictionOutcome> = "/outcomes",
    }

    /// What became of a commercial.
    StartedCommercial {
        /// How long it is, in seconds.
        length: i64 = "/length",
        /// A note from Twitch.
        message: String = "/message",
        /// How long to wait before the next one, in seconds.
        retry_after: i64 = "/retry_after",
    }

    /// Shield mode of a channel.
    ShieldModeStatus {
        /// Whether it is on.
        is_active: bool = "/is_active",
        /// The ID of who last turned it on.
        moderator_id: String = "/moderator_id",
        /// Their name in lower case.
        moderator_login: String = "/moderator_login",
        /// Their name as shown.
        moderator_name: String = "/moderator_name",
        /// When.
        last_activated_at: String = "/last_activated_at",
    }

    /// A new EventSub subscription.
    CreatedSubscription {
        /// The subscription's ID.
        id: String = "/data/0/id",
        /// Such as `enabled`.
        status: String = "/data/0/status",
        /// What it is for, such as `channel.ban`.
        kind: String = "/data/0/type",
        /// The version of that.
        version: String = "/data/0/version",
        /// When it was made.
        created_at: String = "/data/0/created_at",
        /// The session that gets the events.
        session_id: String = "/data/0/transport/session_id",
        /// When that session began.
        connected_at: String = "/data/0/transport/connected_at",
        /// What it counts towards the limit.
        cost: i64 = "/data/0/cost",
        /// How many subscriptions there are.
        total: i64 = "/total",
        /// What they cost together.
        total_cost: i64 = "/total_cost",
        /// How much they may cost.
        max_total_cost: i64 = "/max_total_cost",
    }
}

/// The names of a user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MinimalUser {
    /// The user's ID.
    pub id: String,
    /// The name in lower case.
    pub login: String,
    /// The name as shown.
    pub display_name: String,
}

impl MinimalUser {
    /// The name in the style that the user chose.
    pub fn formatted(&self, mode: UsernameDisplayMode) -> String {
        let localized = self.display_name.to_lowercase() != self.login.to_lowercase();
        match mode {
            UsernameDisplayMode::Username if localized => self.login.clone(),
            UsernameDisplayMode::UsernameAndLocalizedName if localized => {
                format!("{} ({})", self.login, self.display_name)
            }
            _ => self.display_name.clone(),
        }
    }
}

/// How a chat is set up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChatSettings {
    /// The streamer's ID.
    pub broadcaster_id: String,
    /// Only emotes are allowed.
    pub emote_mode: bool,
    /// Only those who follow for this many minutes may write.
    pub follower_mode_duration: Option<i64>,
    /// How many seconds messages are held back for moderators.
    pub non_moderator_chat_delay_duration: Option<i64>,
    /// How many seconds users wait between messages.
    pub slow_mode_wait_time: Option<i64>,
    /// Only subscribers may write.
    pub subscriber_mode: bool,
    /// Messages must differ.
    pub unique_chat_mode: bool,
}

impl FromJson for ChatSettings {
    fn from_json(value: &Value) -> Self {
        let number_if =
            |on: &str, key: &str| bool::from_json(&value[on]).then(|| i64::from_json(&value[key]));
        Self {
            broadcaster_id: String::from_json(&value["broadcaster_id"]),
            emote_mode: bool::from_json(&value["emote_mode"]),
            follower_mode_duration: number_if("follower_mode", "follower_mode_duration"),
            non_moderator_chat_delay_duration: number_if(
                "non_moderator_chat_delay",
                "non_moderator_chat_delay_duration",
            ),
            slow_mode_wait_time: number_if("slow_mode", "slow_mode_wait_time"),
            subscriber_mode: bool::from_json(&value["subscriber_mode"]),
            unique_chat_mode: bool::from_json(&value["unique_chat_mode"]),
        }
    }
}

/// The users in a chat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Chatters {
    /// Their names in lower case. There may be more than were fetched.
    pub logins: std::collections::HashSet<String>,
    /// How many there are.
    pub total: i64,
}

/// A pinned message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PinnedChatMessage {
    /// Who wrote it.
    pub sender: MinimalUser,
    /// Who pinned it.
    pub pinned_by: MinimalUser,
    /// The message's ID.
    pub message_id: String,
    /// The message.
    pub text: String,
    /// Since when it is pinned.
    pub starts_at: String,
    /// Until when.
    pub ends_at: Option<String>,
}

impl FromJson for PinnedChatMessage {
    fn from_json(value: &Value) -> Self {
        let text = |key: &str| String::from_json(&value[key]);
        let user = |prefix: &str| MinimalUser {
            id: text(&format!("{prefix}_id")),
            login: text(&format!("{prefix}_login")),
            display_name: text(&format!("{prefix}_name")),
        };
        Self {
            sender: user("sender_user"),
            pinned_by: user("pinned_by_user"),
            message_id: text("message_id"),
            text: String::from_json(&value["message"]["text"]),
            starts_at: text("starts_at"),
            ends_at: Some(text("ends_at")).filter(|time| !time.is_empty()),
        }
    }
}

#[cfg(test)]
mod tests {
    use chat_model::enums::UsernameDisplayMode::{
        LocalizedName, Username, UsernameAndLocalizedName,
    };
    use serde_json::json;

    use super::*;

    /// `TEST(HelixMinimalUser, Formatted)`
    #[test]
    fn formatted() {
        let cases = [
            ("forsen", "forsen", ["forsen", "forsen", "forsen"]),
            (
                "testaccount_420",
                "테스트계정420",
                [
                    "testaccount_420",
                    "테스트계정420",
                    "testaccount_420 (테스트계정420)",
                ],
            ),
            ("nymn", "NymN", ["NymN", "NymN", "NymN"]),
        ];
        for (login, display_name, expected) in cases {
            let user = MinimalUser {
                id: String::new(),
                login: login.into(),
                display_name: display_name.into(),
            };
            let modes = [Username, LocalizedName, UsernameAndLocalizedName];
            assert_eq!(modes.map(|mode| user.formatted(mode)), expected);
        }
    }

    #[test]
    fn missing_and_wrong_values_become_defaults() {
        let stream = Stream::from_json(&json!({
            "id": "1", "title": null, "viewer_count": "many", "tags": null,
        }));
        let expected = Stream {
            id: "1".into(),
            ..Stream::default()
        };
        assert_eq!(stream, expected);
        assert_eq!(Vec::<User>::from_json(&json!({})), []);
    }

    #[test]
    fn chat_settings_hide_times_of_modes_that_are_off() {
        let settings = ChatSettings::from_json(&json!({
            "slow_mode": false, "slow_mode_wait_time": 30,
            "follower_mode": true, "follower_mode_duration": 10,
            "non_moderator_chat_delay": true, "non_moderator_chat_delay_duration": null,
        }));
        assert_eq!(settings.slow_mode_wait_time, None);
        assert_eq!(settings.follower_mode_duration, Some(10));
        assert_eq!(settings.non_moderator_chat_delay_duration, Some(0));
    }

    #[test]
    fn pinned_message() {
        let pinned = PinnedChatMessage::from_json(&json!({
            "sender_user_id": "1", "sender_user_login": "a", "sender_user_name": "A",
            "pinned_by_user_id": "2", "message_id": "m", "message": {"text": "hi"},
            "starts_at": "2026-01-01T00:00:00Z", "ends_at": "",
        }));
        assert_eq!(pinned.sender.display_name, "A");
        assert_eq!(pinned.pinned_by.id, "2");
        assert_eq!(pinned.text, "hi");
        assert_eq!(pinned.ends_at, None);
    }
}
