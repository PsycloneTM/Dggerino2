// SPDX-License-Identifier: MIT
//! The site's channel lookup (`KickApi::privateChannelInfo`). It needs no login.

use serde::Deserialize;

/// Where channels are described: add `/` and a [`clean_slug`].
pub const CHANNELS: &str = "https://kick.com/api/v2/channels";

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
}

#[derive(Deserialize)]
struct RawUser {
    username: String,
}

#[derive(Deserialize)]
struct RawChatroom {
    id: u64,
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
    })
}
