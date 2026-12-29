// SPDX-License-Identifier: MIT
//! The site's channel lookup (`KickApi::privateChannelInfo`). It needs no login.

use chat_util::format_time::format_duration_exact;
use chat_util::helpers::grouped;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::time::parse_iso8601_ms;

/// Where the emotes that everybody may use are listed.
pub const EMOTES: &str = "https://kick.com/emotes/kick";

/// The emotes of [`EMOTES`] that everybody may use, as id and name
/// (`KickChatServer::loadGlobalEmotesIfNeeded`).
#[must_use]
pub fn parse_emotes(json: &str) -> Option<Vec<(String, String)>> {
    let sets: Vec<Value> = serde_json::from_str(json).ok()?;
    let emotes = sets
        .iter()
        // a set with a user is a channel's
        .filter(|set| set["user_id"].is_null())
        .filter_map(|set| set["emotes"].as_array())
        .flatten()
        .filter(|emote| emote["subscribers_only"].as_bool() != Some(true))
        .filter_map(|emote| {
            Some((
                emote["id"].as_u64()?.to_string(),
                emote["name"].as_str()?.to_owned(),
            ))
        })
        .collect();
    Some(emotes)
}

/// Where channels are described: add `/` and a [`clean_slug`].
pub const CHANNELS: &str = "https://kick.com/api/v2/channels";

/// The page of the channel `slug`.
#[must_use]
pub fn page_url(slug: &str) -> String {
    format!("https://kick.com/{slug}")
}

/// A channel name as typed, made safe for a path: lower case, without anything but letters,
/// digits, `_` and `-`.
#[must_use]
pub fn clean_slug(name: &str) -> String {
    name.trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The badge of subscribers with at least `months` months.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubscriberBadge {
    /// Months needed.
    pub months: u64,
    /// The image.
    pub url: String,
}

/// A stream that is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stream {
    /// Its title.
    pub title: String,
    /// What is being streamed, empty if unsaid.
    pub category: String,
    /// How many are watching.
    pub viewers: u64,
    /// The address of a picture of it.
    pub thumbnail: String,
    /// Unix time in milliseconds.
    pub started_at_ms: Option<i64>,
}

/// Who may write, and how often (`KickChannel::RoomModes`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoomModes {
    /// Only subscribers.
    pub subscribers: bool,
    /// Only emotes.
    pub emotes: bool,
    /// The seconds between two messages of a user.
    pub slow_secs: Option<i64>,
    /// Only followers, of at least this many seconds.
    pub followers_secs: Option<i64>,
}

impl RoomModes {
    /// What the header says of them (`formatRoomModeUnclean`, `cleanRoomModeText`). Empty if
    /// anybody may write.
    #[must_use]
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if let Some(secs) = self.slow_secs.and_then(|secs| u64::try_from(secs).ok())
            && secs > 0
        {
            parts.push(format!("slow({})", grouped(secs)));
        }
        if self.emotes {
            parts.push("emote".to_owned());
        }
        if self.subscribers {
            parts.push("sub".to_owned());
        }
        match self.followers_secs {
            None => {}
            Some(0) => parts.push("follow".to_owned()),
            Some(secs) => parts.push(format!("follow({})", format_duration_exact(secs))),
        }
        // the third one starts a new line
        let second = parts.split_off(parts.len().min(2)).join(", ");
        let first = parts.join(", ");
        if second.is_empty() {
            first
        } else {
            format!("{first},\n{second}")
        }
    }

    /// Reads the data of a `ChatroomUpdatedEvent`.
    #[must_use]
    pub fn from_event(data: &Value) -> Self {
        let on = |mode: &str| data[mode]["enabled"].as_bool().unwrap_or(false);
        let length = |mode: &str, field: &str| {
            on(mode).then(|| data[mode][field].as_i64().unwrap_or_default())
        };
        Self {
            subscribers: on("subscribers_mode"),
            emotes: on("emotes_mode"),
            slow_secs: length("slow_mode", "message_interval"),
            followers_secs: length("followers_mode", "min_duration")
                .map(|minutes| minutes.saturating_mul(60)),
        }
    }

    /// Reads the chatroom of a channel description, which writes the same differently.
    fn from_chatroom(data: &Value) -> Self {
        let on = |mode: &str| data[mode].as_bool().unwrap_or(false);
        let length =
            |mode: &str, field: &str| on(mode).then(|| data[field].as_i64().unwrap_or_default());
        Self {
            subscribers: on("subscribers_mode"),
            emotes: on("emotes_mode"),
            slow_secs: length("slow_mode", "message_interval"),
            followers_secs: length("followers_mode", "following_min_duration")
                .map(|minutes| minutes.saturating_mul(60)),
        }
    }
}

/// What chat needs to know of a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChannelInfo {
    /// The channel.
    pub channel_id: u64,
    /// Its chat.
    pub chatroom_id: u64,
    /// The streamer's account.
    pub user_id: u64,
    /// The name in the address.
    pub slug: String,
    /// The name as the streamer writes it.
    pub username: String,
    /// Lowest number of months first.
    pub subscriber_badges: Vec<SubscriberBadge>,
    /// Who may write.
    pub modes: RoomModes,
    /// `None` while the channel is offline.
    pub stream: Option<Stream>,
}

impl ChannelInfo {
    /// The badge for a subscriber of `months` months.
    #[must_use]
    pub fn subscriber_badge(&self, months: u64) -> Option<&SubscriberBadge> {
        self.subscriber_badges
            .iter()
            .rev()
            .find(|badge| badge.months <= months)
    }
}

#[derive(Deserialize)]
struct RawChannel {
    id: u64,
    user_id: u64,
    slug: String,
    user: RawUser,
    chatroom: RawChatroom,
    #[serde(default)]
    subscriber_badges: Vec<RawBadge>,
    #[serde(default)]
    livestream: Option<RawStream>,
}

#[derive(Deserialize)]
struct RawStream {
    #[serde(default)]
    is_live: bool,
    #[serde(default)]
    session_title: Option<String>,
    #[serde(default)]
    viewer_count: u64,
    #[serde(default)]
    thumbnail: Value,
    #[serde(default)]
    start_time: Option<String>,
    #[serde(default)]
    created_at: Option<String>,
    #[serde(default)]
    categories: Vec<RawCategory>,
}

#[derive(Deserialize)]
struct RawCategory {
    name: String,
}

impl RawStream {
    fn into_stream(self, channel_id: u64) -> Stream {
        // written `2026-12-29 12:12:53`, in UTC
        let started = self.start_time.or(self.created_at);
        // left out here, so it is where the site's own list of streams has it
        let thumbnail = ["src", "url"]
            .iter()
            .find_map(|field| self.thumbnail[field].as_str())
            .or(self.thumbnail.as_str())
            .map_or_else(
                || format!("https://web.kick.com/api/v1/channels/{channel_id}/thumbnail.jpeg?height=720"),
                str::to_owned,
            );
        Stream {
            thumbnail,
            title: self.session_title.unwrap_or_default(),
            category: self
                .categories
                .into_iter()
                .next()
                .map_or_else(String::new, |category| category.name),
            viewers: self.viewer_count,
            started_at_ms: started.as_deref().and_then(parse_iso8601_ms),
        }
    }
}

#[derive(Deserialize)]
struct RawUser {
    username: String,
}

#[derive(Deserialize)]
struct RawChatroom {
    id: u64,
    #[serde(flatten)]
    modes: Map<String, Value>,
}

#[derive(Deserialize)]
struct RawBadge {
    months: u64,
    badge_image: RawImage,
}

#[derive(Deserialize)]
struct RawImage {
    src: String,
}

/// Reads the description of a channel.
///
/// # Errors
/// If it is not a channel.
pub fn parse_channel(json: &str) -> Result<ChannelInfo, serde_json::Error> {
    let raw: RawChannel = serde_json::from_str(json)?;
    let mut subscriber_badges: Vec<SubscriberBadge> = raw
        .subscriber_badges
        .into_iter()
        .map(|badge| SubscriberBadge {
            months: badge.months,
            url: badge.badge_image.src,
        })
        .collect();
    subscriber_badges.sort_by_key(|badge| badge.months);
    Ok(ChannelInfo {
        channel_id: raw.id,
        chatroom_id: raw.chatroom.id,
        user_id: raw.user_id,
        slug: raw.slug,
        username: raw.user.username,
        subscriber_badges,
        modes: RoomModes::from_chatroom(&Value::Object(raw.chatroom.modes)),
        stream: raw
            .livestream
            .filter(|stream| stream.is_live)
            .map(|stream| stream.into_stream(raw.id)),
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn modes_are_written_as_in_the_header() {
        let mut modes = RoomModes::default();
        assert_eq!(modes.text(), "");
        modes.followers_secs = Some(0);
        assert_eq!(modes.text(), "follow");
        modes.followers_secs = Some(600);
        modes.slow_secs = Some(5);
        assert_eq!(modes.text(), "slow(5), follow(10m)");
        modes.emotes = true;
        modes.subscribers = true;
        assert_eq!(modes.text(), "slow(5), emote,\nsub, follow(10m)");
    }

    #[test]
    fn a_stream_has_a_picture_whatever_the_site_says() {
        let picture = |thumbnail: &str| {
            let json = format!(
                r#"{{"id":1,"user_id":2,"slug":"s","user":{{"username":"S"}},"chatroom":{{"id":3}},
                    "livestream":{{"is_live":true,"thumbnail":{thumbnail}}}}}"#
            );
            parse_channel(&json).unwrap().stream.unwrap().thumbnail
        };
        let own = "https://web.kick.com/api/v1/channels/1/thumbnail.jpeg?height=720";
        assert_eq!(picture("null"), own);
        assert_eq!(picture(r#"{"src":"https://a.test/b"}"#), "https://a.test/b");
        assert_eq!(picture(r#""https://a.test/c""#), "https://a.test/c");
    }
}
