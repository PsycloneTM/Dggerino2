// SPDX-License-Identifier: MIT
//! The methods of Twitch's API. Ported from `src/providers/twitch/api/Helix.cpp`.
//!
//! Errors without a kind of their own are [`ErrorKind::Unknown`]. Channels and users are given by
//! their IDs.

use std::collections::HashSet;
use std::time::Duration;

use chat_net::NetworkRequestType::{Delete, Patch, Post, Put};
use serde_json::{Map, Value, json};

use crate::client::{Helix, bad_answer, first, list};
use crate::error::ErrorKind as Kind;
use crate::error::Text::{Any, Has, HasNoCase, Is, Starts};
use crate::error::{ErrorKind, Errors, HelixError, Wording};
use crate::json::FromJson;
use crate::types::{
    BadgeSet, Block, Channel, ChannelEmote, ChannelFollowers, ChannelUser, ChatSettings, Chatters,
    CheermoteSet, Clip, CreatedSubscription, EmoteSetData, FollowedChannel, Game,
    PinnedChatMessage, Poll, Prediction, SentMessage, ShieldModeStatus, StartedCommercial, Stream,
    StreamMarker, User,
};

type Result<T> = std::result::Result<T, HelixError>;

const MODERATORS_PER_PAGE: &str = "100";
const CHATTERS_PER_PAGE: &str = "1000";
const MAX_BLOCKS: usize = 1000;

const MISSING_SCOPE: crate::error::Text = Starts("Missing scope");
const NOT_YOUR_CHANNEL: crate::error::Text =
    Is("The ID in broadcaster_id must match the user ID found in the request's OAuth token.");
const WRONG_USER: crate::error::Text = Is("incorrect user authorization");
const NOT_THE_BROADCASTER: crate::error::Text =
    Starts("the id in broadcaster_id must match the user id");

/// Errors of which only the missing permission has a kind.
const SCOPE_ONLY: Errors = Errors::new(&[
    (400, Any, Kind::Forwarded),
    (401, MISSING_SCOPE, Kind::UserMissingScope),
    (401, Any, Kind::Forwarded),
    (403, Any, Kind::Forwarded),
]);

const CHANNEL_USERS: Errors = Errors::new(&[
    (400, Any, Kind::Forwarded),
    (401, MISSING_SCOPE, Kind::UserMissingScope),
    (401, Has("OAuth token"), Kind::UserNotAuthorized),
    (401, Any, Kind::Forwarded),
    (403, Any, Kind::UserNotAuthorized),
]);

const PIN: Errors = Errors::new(&[
    (400, Any, Kind::InvalidParameter),
    (401, Any, Kind::UserMissingScope),
    (403, Any, Kind::Forbidden),
    (404, Any, Kind::NotFound),
    (409, Any, Kind::AlreadyPinned),
])
.other(Kind::Forwarded)
.wording(Wording::TwitchOrNetwork);

/// The colour of an announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnnouncementColor {
    /// Blue
    Blue,
    /// Green
    Green,
    /// Orange
    Orange,
    /// Purple
    Purple,
    /// The channel's colour.
    Primary,
}

impl AnnouncementColor {
    fn name(self) -> &'static str {
        match self {
            Self::Blue => "blue",
            Self::Green => "green",
            Self::Orange => "orange",
            Self::Purple => "purple",
            Self::Primary => "primary",
        }
    }
}

/// A message to send.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SendMessage {
    /// The channel.
    pub broadcaster_id: String,
    /// The user who writes.
    pub sender_id: String,
    /// The message.
    pub message: String,
    /// The message that it answers, if any.
    pub reply_parent_message_id: String,
    /// Whether to pin it.
    pub pin: bool,
}

fn ids_and_names<'a>(
    id: &'a str,
    ids: &[&'a str],
    name: &'a str,
    names: &[&'a str],
) -> Vec<(&'a str, &'a str)> {
    let ids = ids.iter().map(|value| (id, *value));
    ids.chain(names.iter().map(|value| (name, *value)))
        .collect()
}

fn page_query<'a>(
    broadcaster_id: &'a str,
    count: &'a str,
    after: &'a str,
    ids: &[&'a str],
) -> Vec<(&'a str, &'a str)> {
    let mut query = vec![("broadcaster_id", broadcaster_id), ("first", count)];
    if !after.is_empty() {
        query.push(("after", after));
    }
    query.extend(ids.iter().map(|id| ("id", *id)));
    query
}

/// Users, streams and channels.
impl Helix {
    /// Finds users.
    pub async fn fetch_users(&self, ids: &[&str], logins: &[&str]) -> Result<Vec<User>> {
        let query = ids_and_names("id", ids, "login", logins);
        list(&self.get("users", &query, &Errors::new(&[])).await?)
    }

    /// Finds a user by name. A user who does not exist is an error.
    pub async fn get_user_by_name(&self, login: &str) -> Result<User> {
        let users = self.fetch_users(&[], &[login]).await?;
        users.into_iter().next().ok_or_else(|| bad_answer(""))
    }

    /// Finds a user. A user who does not exist is an error.
    pub async fn get_user_by_id(&self, id: &str) -> Result<User> {
        let users = self.fetch_users(&[id], &[]).await?;
        users.into_iter().next().ok_or_else(|| bad_answer(""))
    }

    /// Counts a channel's followers, and looks for `user_id` among them if it is not empty.
    pub async fn get_channel_followers(
        &self,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<ChannelFollowers> {
        let mut query = vec![("broadcaster_id", broadcaster_id)];
        if !user_id.is_empty() {
            query.push(("user_id", user_id));
        }
        let errors = Errors::new(&[]);
        let answer = self.get("channels/followers", &query, &errors).await;
        let answer = answer.map_err(|mut error| {
            if error.message.is_empty() || error.status.is_none() {
                error.message = "Unknown error".into();
            }
            error
        })?;
        if answer.as_object().is_none_or(Map::is_empty) {
            return Err(bad_answer("Bad JSON response"));
        }
        let mut followers = ChannelFollowers::from_json(&answer);
        if user_id.is_empty() {
            followers.follower = None;
        }
        Ok(followers)
    }

    /// The streams of those users who are live. Status 401 means that the login expired.
    pub async fn fetch_streams(&self, ids: &[&str], logins: &[&str]) -> Result<Vec<Stream>> {
        let query = ids_and_names("user_id", ids, "user_login", logins);
        list(&self.get("streams", &query, &Errors::new(&[])).await?)
    }

    /// The user's stream, if they are live.
    pub async fn get_stream_by_id(&self, user_id: &str) -> Result<Option<Stream>> {
        let streams = self.fetch_streams(&[user_id], &[]).await?;
        Ok(streams.into_iter().next())
    }

    /// The user's stream, if they are live.
    pub async fn get_stream_by_name(&self, login: &str) -> Result<Option<Stream>> {
        let streams = self.fetch_streams(&[], &[login]).await?;
        Ok(streams.into_iter().next())
    }

    /// Finds categories.
    pub async fn fetch_games(&self, ids: &[&str], names: &[&str]) -> Result<Vec<Game>> {
        let query = ids_and_names("id", ids, "name", names);
        list(&self.get("games", &query, &Errors::new(&[])).await?)
    }

    /// Searches for categories by name.
    pub async fn search_games(&self, name: &str) -> Result<Vec<Game>> {
        let query = [("query", name)];
        let errors = Errors::new(&[]);
        list(&self.get("search/categories", &query, &errors).await?)
    }

    /// Finds a category. One that does not exist is an error.
    pub async fn get_game_by_id(&self, id: &str) -> Result<Game> {
        let games = self.fetch_games(&[id], &[]).await?;
        games.into_iter().next().ok_or_else(|| bad_answer(""))
    }

    /// Makes a clip. `duration` is in seconds.
    pub async fn create_clip(
        &self,
        broadcaster_id: &str,
        title: &str,
        duration: Option<u32>,
    ) -> Result<Clip> {
        const ERRORS: Errors = Errors::new(&[
            (503, Any, Kind::ClipsUnavailable),
            (401, Any, Kind::UserNotAuthenticated),
            (403, Has("restricted for this channel"), Kind::ClipsDisabled),
            (
                403,
                Has("User does not have permissions"),
                Kind::ClipsRestricted,
            ),
            (
                403,
                Has("restricted for this category"),
                Kind::ClipsRestrictedCategory,
            ),
        ]);
        let duration = duration.map(|duration| duration.to_string());
        let mut query = vec![("broadcaster_id", broadcaster_id)];
        if !title.is_empty() {
            query.push(("title", title));
        }
        if let Some(duration) = &duration {
            query.push(("duration", duration));
        }
        let answer = self.send(Post, "clips", &query, None, &ERRORS).await?;
        first(&answer).map_err(|_| bad_answer("No clip was created"))
    }

    /// The details of channels. Status 401 means that the login expired.
    pub async fn fetch_channels(&self, ids: &[&str]) -> Result<Vec<Channel>> {
        let query = ids_and_names("broadcaster_id", ids, "", &[]);
        list(&self.get("channels", &query, &Errors::new(&[])).await?)
    }

    /// The details of a channel.
    pub async fn get_channel(&self, broadcaster_id: &str) -> Result<Channel> {
        let query = [("broadcaster_id", broadcaster_id)];
        first(&self.get("channels", &query, &Errors::new(&[])).await?)
    }

    /// Marks this moment of the user's stream.
    pub async fn create_stream_marker(
        &self,
        broadcaster_id: &str,
        description: &str,
    ) -> Result<StreamMarker> {
        const ERRORS: Errors = Errors::new(&[
            (403, Any, Kind::UserNotAuthorized),
            (401, Any, Kind::UserNotAuthenticated),
        ]);
        let mut body = json!({"user_id": broadcaster_id});
        if !description.is_empty() {
            body["description"] = description.into();
        }
        let path = "streams/markers";
        first(&self.send(Post, path, &[], Some(body), &ERRORS).await?)
    }

    /// Changes a channel. Empty values stay as they are.
    pub async fn update_channel(
        &self,
        broadcaster_id: &str,
        game_id: &str,
        language: &str,
        title: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, NOT_YOUR_CHANNEL, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (400, Any, Kind::Forwarded),
            (403, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let body: Map<String, Value> = [
            ("game_id", game_id),
            ("broadcaster_language", language),
            ("title", title),
        ]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| (key.to_owned(), value.into()))
        .collect();
        if body.is_empty() {
            return Ok(());
        }
        let query = [("broadcaster_id", broadcaster_id)];
        self.send(Patch, "channels", &query, Some(body.into()), &ERRORS)
            .await?;
        Ok(())
    }

    /// Starts a commercial of `length` seconds.
    pub async fn start_commercial(
        &self,
        broadcaster_id: &str,
        length: u32,
    ) -> Result<StartedCommercial> {
        const ERRORS: Errors = Errors::new(&[
            (400, MISSING_SCOPE, Kind::UserMissingScope),
            (
                400,
                HasNoCase("To start a commercial, the broadcaster must be streaming live."),
                Kind::BroadcasterNotStreaming,
            ),
            (
                400,
                Starts("Missing required parameter"),
                Kind::MissingLengthParameter,
            ),
            (400, Any, Kind::Forwarded),
            (
                401,
                HasNoCase(
                    "The ID in broadcaster_id must match the user ID found in the request's OAuth token.",
                ),
                Kind::TokenMustMatchBroadcaster,
            ),
            (401, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let body = json!({"broadcaster_id": broadcaster_id, "length": length});
        let path = "channels/commercial";
        let answer = self.send(Post, path, &[], Some(body), &ERRORS).await?;
        if answer.as_object().is_none_or(Map::is_empty) {
            let message = "Twitch didn't send any information about this error.";
            return Err(bad_answer(message));
        }
        Ok(StartedCommercial::from_json(&answer["data"][0]))
    }

    /// Starts a raid.
    pub async fn start_raid(&self, from_id: &str, to_id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Is("The IDs in from_broadcaster_id and to_broadcaster_id cannot be the same."),
                Kind::CantRaidYourself,
            ),
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, NOT_YOUR_CHANNEL, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (409, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [
            ("from_broadcaster_id", from_id),
            ("to_broadcaster_id", to_id),
        ];
        self.send(Post, "raids", &query, None, &ERRORS).await?;
        Ok(())
    }

    /// Cancels the raid.
    pub async fn cancel_raid(&self, broadcaster_id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, NOT_YOUR_CHANNEL, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (404, Any, Kind::NoRaidPending),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id)];
        self.send(Delete, "raids", &query, None, &ERRORS).await?;
        Ok(())
    }

    /// The channel with that ID, if the user follows it.
    pub async fn get_followed_channel(
        &self,
        user_id: &str,
        broadcaster_id: &str,
    ) -> Result<Option<FollowedChannel>> {
        let query = [("user_id", user_id), ("broadcaster_id", broadcaster_id)];
        let path = "channels/followed";
        let answer = self.get(path, &query, &Errors::PLAIN).await?;
        Ok(Option::from_json(&answer["data"][0]))
    }

    /// The channels that the user follows, page by page. `on_page` also gets whether the page is
    /// the last.
    pub async fn get_followed_channels(
        &self,
        user_id: &str,
        on_page: impl FnMut(Vec<FollowedChannel>, bool),
    ) -> Result<()> {
        self.followed("channels/followed", user_id, on_page).await
    }

    /// The live streams that the user follows, page by page. `on_page` also gets whether the page
    /// is the last.
    pub async fn get_followed_streams(
        &self,
        user_id: &str,
        on_page: impl FnMut(Vec<Stream>, bool),
    ) -> Result<()> {
        self.followed("streams/followed", user_id, on_page).await
    }

    async fn followed<T: FromJson>(
        &self,
        path: &str,
        user_id: &str,
        mut on_page: impl FnMut(Vec<T>, bool),
    ) -> Result<()> {
        let query = [("user_id", user_id), ("first", "100")];
        self.paginate(path, &query, &Errors::PLAIN, |page, done| {
            on_page(Vec::from_json(&page["data"]), done);
            true
        })
        .await
    }
}

/// Blocked users.
impl Helix {
    /// The first 1000 users that the user blocked, page by page.
    pub async fn load_blocks(
        &self,
        user_id: &str,
        mut on_page: impl FnMut(Vec<Block>),
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[]).wording(Wording::Network);
        let query = [("broadcaster_id", user_id), ("first", "100")];
        let mut received = 0;
        self.paginate("users/blocks", &query, &ERRORS, |page, _| {
            let blocks: Vec<Block> = Vec::from_json(&page["data"]);
            if blocks.is_empty() {
                return false;
            }
            received += blocks.len();
            on_page(blocks);
            received < MAX_BLOCKS
        })
        .await
    }

    /// Blocks a user.
    pub async fn block_user(&self, user_id: &str) -> Result<()> {
        let query = [("target_user_id", user_id)];
        self.send(Put, "users/blocks", &query, None, &Errors::new(&[]))
            .await?;
        Ok(())
    }

    /// Unblocks a user.
    pub async fn unblock_user(&self, user_id: &str) -> Result<()> {
        let query = [("target_user_id", user_id)];
        self.send(Delete, "users/blocks", &query, None, &Errors::new(&[]))
            .await?;
        Ok(())
    }
}

/// Emotes and badges.
impl Helix {
    /// The cheermotes of a channel.
    pub async fn get_cheermotes(&self, broadcaster_id: &str) -> Result<Vec<CheermoteSet>> {
        let query = [("broadcaster_id", broadcaster_id)];
        let errors = Errors::new(&[]);
        list(&self.get("bits/cheermotes", &query, &errors).await?)
    }

    /// Whom an emote set belongs to.
    pub async fn get_emote_set_data(&self, set_id: &str) -> Result<EmoteSetData> {
        let query = [("emote_set_id", set_id)];
        let errors = Errors::new(&[]);
        first(&self.get("chat/emotes/set", &query, &errors).await?)
    }

    /// The emotes of a channel.
    pub async fn get_channel_emotes(&self, broadcaster_id: &str) -> Result<Vec<ChannelEmote>> {
        let query = [("broadcaster_id", broadcaster_id)];
        list(&self.get("chat/emotes", &query, &Errors::new(&[])).await?)
    }

    /// The emotes that the user can use, page by page. With a `broadcaster_id`, these include the
    /// follower emotes of that channel. `on_page` also gets whether the page is the last.
    pub async fn get_user_emotes(
        &self,
        user_id: &str,
        broadcaster_id: &str,
        mut on_page: impl FnMut(Vec<ChannelEmote>, bool),
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[(401, MISSING_SCOPE, Kind::UserMissingScope)]);
        let mut query = vec![("user_id", user_id)];
        if !broadcaster_id.is_empty() {
            query.push(("broadcaster_id", broadcaster_id));
        }
        self.paginate("chat/emotes/user", &query, &ERRORS, |page, done| {
            on_page(Vec::from_json(&page["data"]), done);
            true
        })
        .await
        .map_err(|mut error| {
            if error.kind == ErrorKind::UserMissingScope {
                error.message =
                    "Missing required scope. Re-login with your account and try again.".into();
            }
            error
        })
    }

    /// The badges that all channels have.
    pub async fn get_global_badges(&self) -> Result<Vec<BadgeSet>> {
        const ERRORS: Errors = Errors::new(&[(401, Any, Kind::Forwarded)]);
        let answer = self.get("chat/badges/global", &[], &ERRORS).await?;
        Ok(Vec::from_json(&answer["data"]))
    }

    /// The badges of a channel.
    pub async fn get_channel_badges(&self, broadcaster_id: &str) -> Result<Vec<BadgeSet>> {
        const ERRORS: Errors =
            Errors::new(&[(400, Any, Kind::Forwarded), (401, Any, Kind::Forwarded)]);
        let query = [("broadcaster_id", broadcaster_id)];
        let answer = self.get("chat/badges", &query, &ERRORS).await?;
        Ok(Vec::from_json(&answer["data"]))
    }
}

/// Chat.
impl Helix {
    /// Changes the colour of the user's name.
    pub async fn update_user_chat_color(&self, user_id: &str, color: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (400, Starts("invalid color"), Kind::InvalidColor),
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::Forwarded),
        ]);
        let body = json!({"user_id": user_id, "color": color});
        self.send(Put, "chat/color", &[], Some(body), &ERRORS)
            .await?;
        Ok(())
    }

    /// Sends a message.
    pub async fn send_chat_message(&self, message: &SendMessage) -> Result<SentMessage> {
        const ERRORS: Errors = Errors::new(&[
            (
                401,
                Starts("User access token requires the"),
                Kind::UserMissingScope,
            ),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::Forbidden),
            (422, Any, Kind::MessageTooLarge),
        ])
        .wording(Wording::TwitchOrBrokenWithReason);
        let mut body = json!({
            "broadcaster_id": message.broadcaster_id,
            "sender_id": message.sender_id,
            "message": message.message,
        });
        if !message.reply_parent_message_id.is_empty() {
            body["reply_parent_message_id"] = message.reply_parent_message_id.as_str().into();
        }
        if message.pin {
            body["pin"] = true.into();
        }
        let answer = self
            .send(Post, "chat/messages", &[], Some(body), &ERRORS)
            .await?;
        Ok(SentMessage::from_json(&answer["data"][0]))
    }

    /// Sends an announcement.
    pub async fn send_chat_announcement(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        message: &str,
        color: AnnouncementColor,
    ) -> Result<()> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let body = json!({"message": message, "color": color.name()});
        let path = "chat/announcements";
        self.send(Post, path, &query, Some(body), &SCOPE_ONLY)
            .await?;
        Ok(())
    }

    /// Recommends another channel.
    pub async fn send_shoutout(
        &self,
        from_id: &str,
        to_id: &str,
        moderator_id: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("The broadcaster may not give themselves a Shoutout."),
                Kind::UserIsBroadcaster,
            ),
            (
                400,
                Starts(
                    "The broadcaster is not streaming live or does not have one or more viewers.",
                ),
                Kind::BroadcasterNotStreaming,
            ),
            (400, Any, Kind::UserNotAuthorized),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::UserNotAuthorized),
            (403, Any, Kind::UserNotAuthorized),
            (429, Any, Kind::Ratelimited),
        ])
        .wording(Wording::TwitchOrBroken500);
        let query = [
            ("from_broadcaster_id", from_id),
            ("to_broadcaster_id", to_id),
            ("moderator_id", moderator_id),
        ];
        self.send(Post, "chat/shoutouts", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Sends a whisper.
    pub async fn send_whisper(&self, from_id: &str, to_id: &str, message: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("A user cannot whisper themself"),
                Kind::WhisperSelf,
            ),
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (
                401,
                Starts("the sender does not have a verified phone number"),
                Kind::NoVerifiedPhone,
            ),
            (401, Any, Kind::Forwarded),
            (
                403,
                Starts("The recipient's settings prevent this sender from whispering them"),
                Kind::RecipientBlockedUser,
            ),
            (403, Any, Kind::UserNotAuthorized),
            (404, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("from_user_id", from_id), ("to_user_id", to_id)];
        let body = json!({"message": message});
        self.send(Post, "whispers", &query, Some(body), &ERRORS)
            .await?;
        Ok(())
    }

    /// The users in a chat, as many pages of 1000 as it takes to get `max` of them.
    pub async fn get_chatters(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        max: usize,
    ) -> Result<Chatters> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
            ("first", CHATTERS_PER_PAGE),
        ];
        let mut logins = HashSet::new();
        let mut total = 0;
        self.paginate("chat/chatters", &query, &CHANNEL_USERS, |page, _| {
            let chatters: Vec<ChannelUser> = Vec::from_json(&page["data"]);
            logins.extend(chatters.into_iter().map(|user| user.user_login));
            total = i64::from_json(&page["total"]);
            logins.len() < max
        })
        .await?;
        Ok(Chatters { logins, total })
    }

    /// The channels in a shared chat with this one, by ID. Empty if there is none.
    pub async fn get_shared_chat_session(&self, broadcaster_id: &str) -> Result<Vec<String>> {
        const ERRORS: Errors = Errors::new(&[
            (400, Any, Kind::InvalidBroadcasterId),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::UserNotAuthorized),
            (500, Any, Kind::Unknown),
        ])
        .other(Kind::Forwarded)
        .wording(Wording::TwitchOrBroken500);
        let query = [("broadcaster_id", broadcaster_id)];
        let answer = self.get("shared_chat/session", &query, &ERRORS).await?;
        let participants = answer["data"][0]["participants"].as_array();
        let participants = participants.into_iter().flatten();
        Ok(participants
            .map(|user| String::from_json(&user["broadcaster_id"]))
            .collect())
    }

    /// Pins a message, until it is unpinned if there is no duration.
    pub async fn pin_chat_message(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        message_id: &str,
        duration: Option<Duration>,
    ) -> Result<()> {
        let body = pin_body(broadcaster_id, moderator_id, message_id, duration);
        self.send(Put, "chat/pins", &[], Some(body), &PIN).await?;
        Ok(())
    }

    /// Changes how long a message stays pinned.
    pub async fn update_pinned_chat_message(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        message_id: &str,
        duration: Option<Duration>,
    ) -> Result<()> {
        let body = pin_body(broadcaster_id, moderator_id, message_id, duration);
        self.send(Patch, "chat/pins", &[], Some(body), &PIN).await?;
        Ok(())
    }

    /// The pinned message.
    pub async fn get_pinned_chat_message(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
    ) -> Result<Option<PinnedChatMessage>> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let answer = self.get("chat/pins", &query, &Errors::PLAIN).await?;
        Ok(Option::from_json(&answer["data"][0]))
    }

    /// Unpins a message.
    pub async fn unpin_chat_message(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        message_id: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (401, Any, Kind::UserMissingScope),
            (403, Any, Kind::Forbidden),
            (404, Any, Kind::NotFound),
        ])
        .other(Kind::Forwarded)
        .wording(Wording::TwitchOrNetwork);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
            ("message_id", message_id),
        ];
        self.send(Delete, "chat/pins", &query, None, &ERRORS)
            .await?;
        Ok(())
    }
}

fn pin_body(
    broadcaster_id: &str,
    moderator_id: &str,
    message_id: &str,
    duration: Option<Duration>,
) -> Value {
    let mut body = json!({
        "broadcaster_id": broadcaster_id,
        "moderator_id": moderator_id,
        "message_id": message_id,
    });
    if let Some(duration) = duration {
        body["duration_seconds"] = duration.as_secs().into();
    }
    body
}

/// Chat modes. `None` turns a mode off.
impl Helix {
    /// Allows only emotes.
    pub async fn update_emote_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        on: bool,
    ) -> Result<ChatSettings> {
        let body = json!({"emote_mode": on});
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    /// Allows only those who follow for so many minutes.
    pub async fn update_follower_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        minutes: Option<u32>,
    ) -> Result<ChatSettings> {
        let body = timed_mode("follower_mode", "follower_mode_duration", minutes);
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    /// Holds messages back for moderators, for so many seconds.
    pub async fn update_non_moderator_chat_delay(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        seconds: Option<u32>,
    ) -> Result<ChatSettings> {
        let duration = "non_moderator_chat_delay_duration";
        let body = timed_mode("non_moderator_chat_delay", duration, seconds);
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    /// Makes users wait so many seconds between messages.
    pub async fn update_slow_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        seconds: Option<u32>,
    ) -> Result<ChatSettings> {
        let body = timed_mode("slow_mode", "slow_mode_wait_time", seconds);
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    /// Allows only subscribers.
    pub async fn update_subscriber_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        on: bool,
    ) -> Result<ChatSettings> {
        let body = json!({"subscriber_mode": on});
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    /// Allows no repeated messages.
    pub async fn update_unique_chat_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        on: bool,
    ) -> Result<ChatSettings> {
        let body = json!({"unique_chat_mode": on});
        self.update_chat_settings(broadcaster_id, moderator_id, body)
            .await
    }

    async fn update_chat_settings(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        body: Value,
    ) -> Result<ChatSettings> {
        const ERRORS: Errors = Errors::new(&[
            (400, Has("must be in the range"), Kind::OutOfRange),
            (400, Any, Kind::Forwarded),
            (409, Any, Kind::Forwarded),
            (422, Any, Kind::Forwarded),
            (425, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::UserNotAuthorized),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let answer = self
            .send(Patch, "chat/settings", &query, Some(body), &ERRORS)
            .await?;
        Ok(ChatSettings::from_json(&answer["data"][0]))
    }

    /// Turns shield mode on or off.
    pub async fn update_shield_mode(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        on: bool,
    ) -> Result<ShieldModeStatus> {
        const ERRORS: Errors = Errors::new(&[
            (400, MISSING_SCOPE, Kind::UserMissingScope),
            (400, Any, Kind::Forwarded),
            (401, Any, Kind::Forwarded),
            (
                403,
                Starts("Requester does not have permissions"),
                Kind::MissingPermission,
            ),
        ]);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let body = json!({"is_active": on});
        let path = "moderation/shield_mode";
        let answer = self.send(Put, path, &query, Some(body), &ERRORS).await?;
        Ok(ShieldModeStatus::from_json(&answer["data"][0]))
    }
}

fn timed_mode(mode: &str, duration: &str, value: Option<u32>) -> Value {
    let mut body = json!({mode: value.is_some()});
    if let Some(value) = value {
        body[duration] = value.into();
    }
    body
}

/// Moderation.
impl Helix {
    /// Allows or denies a message that AutoMod held. `action` is `ALLOW` or `DENY`.
    pub async fn manage_automod_message(
        &self,
        user_id: &str,
        message_id: &str,
        action: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (400, Any, Kind::MessageAlreadyProcessed),
            (401, Any, Kind::UserNotAuthenticated),
            (403, Any, Kind::UserNotAuthorized),
            (404, Any, Kind::MessageNotFound),
        ]);
        let body = json!({"user_id": user_id, "msg_id": message_id, "action": action});
        let path = "moderation/automod/message";
        self.send(Post, path, &[], Some(body), &ERRORS).await?;
        Ok(())
    }

    /// Deletes a message, or all if `message_id` is empty.
    pub async fn delete_chat_messages(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        message_id: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (404, Any, Kind::MessageUnavailable),
            (400, Any, Kind::Forwarded),
            (403, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::Forwarded),
        ]);
        let mut query = vec![
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        if !message_id.is_empty() {
            query.push(("message_id", message_id));
        }
        self.send(Delete, "moderation/chat", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Bans a user, or times them out for `duration` seconds.
    pub async fn ban_user(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        user_id: &str,
        duration: Option<u32>,
        reason: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("The user specified in the user_id field is already banned"),
                Kind::TargetBanned,
            ),
            (
                400,
                Starts("The user specified in the user_id field may not be banned"),
                Kind::CannotBanUser,
            ),
            (400, Any, Kind::Forwarded),
            (409, Any, Kind::ConflictingOperation),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::UserNotAuthorized),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let mut data = json!({"reason": reason, "user_id": user_id});
        if let Some(duration) = duration {
            data["duration"] = duration.into();
        }
        let body = json!({"data": data});
        self.send(Post, "moderation/bans", &query, Some(body), &ERRORS)
            .await?;
        Ok(())
    }

    /// Ends a ban or timeout.
    pub async fn unban_user(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        user_id: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("The user in the user_id query parameter is not banned"),
                Kind::TargetNotBanned,
            ),
            (400, Any, Kind::Forwarded),
            (409, Any, Kind::ConflictingOperation),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, WRONG_USER, Kind::UserNotAuthorized),
            (401, NOT_THE_BROADCASTER, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::UserNotAuthorized),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
            ("user_id", user_id),
        ];
        self.send(Delete, "moderation/bans", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Warns a user.
    pub async fn warn_user(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        user_id: &str,
        reason: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("The user specified in the user_id field may not be warned"),
                Kind::CannotWarnUser,
            ),
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::UserNotAuthorized),
            (409, Any, Kind::ConflictingOperation),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let body = json!({"data": {"reason": reason, "user_id": user_id}});
        let path = "moderation/warnings";
        self.send(Post, path, &query, Some(body), &ERRORS).await?;
        Ok(())
    }

    /// Monitors a user, or restricts them so that only moderators see their messages.
    pub async fn add_suspicious_user(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        user_id: &str,
        restricted: bool,
    ) -> Result<()> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
        ];
        let status = if restricted {
            "RESTRICTED"
        } else {
            "ACTIVE_MONITORING"
        };
        let body = json!({"user_id": user_id, "status": status});
        let path = "moderation/suspicious_users";
        self.send(Post, path, &query, Some(body), &Errors::PLAIN)
            .await?;
        Ok(())
    }

    /// Ends the treatment as a suspicious user.
    pub async fn remove_suspicious_user(
        &self,
        broadcaster_id: &str,
        moderator_id: &str,
        user_id: &str,
    ) -> Result<()> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("moderator_id", moderator_id),
            ("user_id", user_id),
        ];
        let path = "moderation/suspicious_users";
        self.send(Delete, path, &query, None, &Errors::PLAIN)
            .await?;
        Ok(())
    }

    /// Makes a user a moderator.
    pub async fn add_channel_moderator(&self, broadcaster_id: &str, user_id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, WRONG_USER, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (400, Is("user is already a mod"), Kind::TargetAlreadyModded),
            (400, Any, Kind::Forwarded),
            (422, Any, Kind::TargetIsVip),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id), ("user_id", user_id)];
        self.send(Post, "moderation/moderators", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Makes a user no longer a moderator.
    pub async fn remove_channel_moderator(
        &self,
        broadcaster_id: &str,
        user_id: &str,
    ) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (400, Is("user is not a mod"), Kind::TargetNotModded),
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, WRONG_USER, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id), ("user_id", user_id)];
        self.send(Delete, "moderation/moderators", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Makes a user a VIP.
    pub async fn add_channel_vip(&self, broadcaster_id: &str, user_id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (400, Any, Kind::Forwarded),
            (409, Any, Kind::Forwarded),
            (422, Any, Kind::Forwarded),
            (425, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, WRONG_USER, Kind::UserNotAuthorized),
            (401, NOT_THE_BROADCASTER, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id), ("user_id", user_id)];
        self.send(Post, "channels/vips", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// Makes a user no longer a VIP.
    pub async fn remove_channel_vip(&self, broadcaster_id: &str, user_id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[
            (400, Any, Kind::Forwarded),
            (409, Any, Kind::Forwarded),
            (422, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, WRONG_USER, Kind::UserNotAuthorized),
            (401, NOT_THE_BROADCASTER, Kind::UserNotAuthorized),
            (401, Any, Kind::Forwarded),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id), ("user_id", user_id)];
        self.send(Delete, "channels/vips", &query, None, &ERRORS)
            .await?;
        Ok(())
    }

    /// The moderators of the user's channel, as many pages of 100 as it takes to get `max`.
    pub async fn get_moderators(
        &self,
        broadcaster_id: &str,
        max: usize,
    ) -> Result<Vec<ChannelUser>> {
        let query = [
            ("broadcaster_id", broadcaster_id),
            ("first", MODERATORS_PER_PAGE),
        ];
        let mut moderators = Vec::new();
        let path = "moderation/moderators";
        self.paginate(path, &query, &CHANNEL_USERS, |page, _| {
            moderators.extend(Vec::<ChannelUser>::from_json(&page["data"]));
            moderators.len() < max
        })
        .await?;
        Ok(moderators)
    }

    /// The first 100 VIPs of the user's channel.
    pub async fn get_channel_vips(&self, broadcaster_id: &str) -> Result<Vec<ChannelUser>> {
        const ERRORS: Errors = Errors::new(&[
            (400, Any, Kind::Forwarded),
            (401, MISSING_SCOPE, Kind::UserMissingScope),
            (401, NOT_YOUR_CHANNEL, Kind::UserNotBroadcaster),
            (401, Any, Kind::Forwarded),
            (403, Any, Kind::UserNotAuthorized),
            (429, Any, Kind::Ratelimited),
        ]);
        let query = [("broadcaster_id", broadcaster_id), ("first", "100")];
        let answer = self.get("channels/vips", &query, &ERRORS).await?;
        Ok(Vec::from_json(&answer["data"]))
    }

    /// The names of the channels that the user moderates.
    pub async fn get_moderated_channels(&self, user_id: &str) -> Result<HashSet<String>> {
        const ERRORS: Errors = Errors::new(&[]).wording(Wording::Network);
        let query = [("first", "100"), ("user_id", user_id)];
        let mut logins = HashSet::new();
        self.paginate("moderation/channels", &query, &ERRORS, |page, _| {
            let channels: Vec<FollowedChannel> = Vec::from_json(&page["data"]);
            let names = channels
                .into_iter()
                .map(|channel| channel.broadcaster_login);
            logins.extend(names.filter(|login| !login.is_empty()));
            true
        })
        .await?;
        Ok(logins)
    }
}

/// Polls and predictions.
impl Helix {
    /// Starts a poll. `points_per_vote` of 0 allows no extra votes.
    pub async fn create_poll(
        &self,
        broadcaster_id: &str,
        title: &str,
        choices: &[&str],
        duration: Duration,
        points_per_vote: u32,
    ) -> Result<()> {
        let mut body = json!({
            "broadcaster_id": broadcaster_id,
            "title": title,
            "duration": duration.as_secs(),
            "choices": titles(choices),
        });
        if points_per_vote > 0 {
            body["channel_points_voting_enabled"] = true.into();
            body["channel_points_per_vote"] = points_per_vote.into();
        }
        self.send(Post, "polls", &[], Some(body), &Errors::PLAIN)
            .await?;
        Ok(())
    }

    /// A page of `count` polls after the cursor `after`, or only those with the given IDs.
    pub async fn get_polls(
        &self,
        broadcaster_id: &str,
        ids: &[&str],
        count: u32,
        after: &str,
    ) -> Result<Vec<Poll>> {
        let count = count.to_string();
        let query = page_query(broadcaster_id, &count, after, ids);
        let answer = self.get("polls", &query, &Errors::PLAIN).await?;
        Ok(Vec::from_json(&answer["data"]))
    }

    /// Ends a poll.
    pub async fn end_poll(&self, broadcaster_id: &str, id: &str, hide: bool) -> Result<Poll> {
        let status = if hide { "ARCHIVED" } else { "TERMINATED" };
        let body = json!({"broadcaster_id": broadcaster_id, "id": id, "status": status});
        first(
            &self
                .send(Patch, "polls", &[], Some(body), &Errors::PLAIN)
                .await?,
        )
    }

    /// Starts a prediction.
    pub async fn create_prediction(
        &self,
        broadcaster_id: &str,
        title: &str,
        outcomes: &[&str],
        duration: Duration,
    ) -> Result<()> {
        let body = json!({
            "broadcaster_id": broadcaster_id,
            "title": title,
            "prediction_window": duration.as_secs(),
            "outcomes": titles(outcomes),
        });
        self.send(Post, "predictions", &[], Some(body), &Errors::PLAIN)
            .await?;
        Ok(())
    }

    /// A page of `count` predictions after the cursor `after`, or only those with the given IDs.
    pub async fn get_predictions(
        &self,
        broadcaster_id: &str,
        ids: &[&str],
        count: u32,
        after: &str,
    ) -> Result<Vec<Prediction>> {
        let count = count.to_string();
        let query = page_query(broadcaster_id, &count, after, ids);
        let answer = self.get("predictions", &query, &Errors::PLAIN).await?;
        Ok(Vec::from_json(&answer["data"]))
    }

    /// Ends a prediction. It is cancelled with `refund`, and only locked without a winner.
    pub async fn end_prediction(
        &self,
        broadcaster_id: &str,
        id: &str,
        refund: bool,
        winning_outcome_id: &str,
    ) -> Result<Prediction> {
        let mut body = json!({"broadcaster_id": broadcaster_id, "id": id});
        if refund {
            body["status"] = "CANCELED".into();
        } else if winning_outcome_id.is_empty() {
            body["status"] = "LOCKED".into();
        } else {
            body["status"] = "RESOLVED".into();
            body["winning_outcome_id"] = winning_outcome_id.into();
        }
        first(
            &self
                .send(Patch, "predictions", &[], Some(body), &Errors::PLAIN)
                .await?,
        )
    }
}

fn titles(titles: &[&str]) -> Vec<Value> {
    titles
        .iter()
        .map(|title| json!({ "title": title }))
        .collect()
}

/// EventSub.
impl Helix {
    /// Asks for events of `kind`, such as `channel.ban`, on the session.
    pub async fn create_eventsub_subscription(
        &self,
        kind: &str,
        version: &str,
        condition: &[(&str, &str)],
        session_id: &str,
    ) -> Result<CreatedSubscription> {
        const ERRORS: Errors = Errors::new(&[
            (
                400,
                Starts("websocket transport session does not exist"),
                Kind::NoSession,
            ),
            (400, Any, Kind::BadRequest),
            (401, Any, Kind::Unauthorized),
            (403, Any, Kind::Forbidden),
            (409, Any, Kind::Conflict),
            (429, Any, Kind::Ratelimited),
        ])
        .other(Kind::Forwarded)
        .no_answer(Kind::Forwarded)
        .wording(Wording::TwitchOrBroken500);
        let condition = condition.iter();
        let condition: Map<String, Value> = condition
            .map(|(key, value)| ((*key).to_owned(), (*value).into()))
            .collect();
        let body = json!({
            "type": kind,
            "version": version,
            "condition": condition,
            "transport": {"method": "websocket", "session_id": session_id},
        });
        let path = "eventsub/subscriptions";
        let answer = self.send(Post, path, &[], Some(body), &ERRORS).await?;
        Ok(CreatedSubscription::from_json(&answer))
    }

    /// Ends a subscription.
    pub async fn delete_eventsub_subscription(&self, id: &str) -> Result<()> {
        const ERRORS: Errors = Errors::new(&[]).wording(Wording::TwitchOrBroken);
        let path = "eventsub/subscriptions";
        self.send(Delete, path, &[("id", id)], None, &ERRORS)
            .await?;
        Ok(())
    }
}
