// SPDX-License-Identifier: MIT
//! What BetterTTV reports. Ported from `src/providers/bttv/BttvLiveUpdates.cpp` and
//! `src/providers/bttv/liveupdates/`.

use chat_net::Subscription;
use serde_json::{Value, json};

use crate::images::text;

/// A message of the server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BttvMessage {
    /// A channel got an emote.
    Added { channel_id: String, emote: Value },
    /// An emote was changed.
    Updated { channel_id: String, emote: Value },
    /// A channel lost the emote with this ID.
    Removed {
        channel_id: String,
        emote_id: String,
    },
    /// A user has a badge.
    Badge { user_id: String, badge: Value },
}

impl BttvMessage {
    /// Reads a message. None for those of no interest.
    pub(crate) fn parse(message: &[u8]) -> Option<Self> {
        let message: Value = serde_json::from_slice(message).ok()?;
        let data = &message["data"];
        let channel_id = || {
            let id = text(&data["channel"]).strip_prefix("twitch:")?;
            Some(id.to_owned()).filter(|id| !id.is_empty())
        };
        let emote = || {
            let emote = &data["emote"];
            let is_complete = !text(&emote["id"]).is_empty() && !text(&emote["code"]).is_empty();
            is_complete.then(|| emote.clone())
        };
        match text(&message["name"]) {
            "emote_create" => Some(Self::Added {
                channel_id: channel_id()?,
                emote: emote()?,
            }),
            "emote_update" => Some(Self::Updated {
                channel_id: channel_id()?,
                emote: emote()?,
            }),
            "emote_delete" => Some(Self::Removed {
                channel_id: channel_id()?,
                emote_id: Some(text(&data["emoteId"]).to_owned()).filter(|id| !id.is_empty())?,
            }),
            "lookup_user" => {
                let user_id = text(&data["providerId"]);
                let badge = &data["badge"];
                let has_badge = badge.as_object().is_some_and(|badge| !badge.is_empty());
                (has_badge && !user_id.is_empty()).then(|| Self::Badge {
                    user_id: user_id.to_owned(),
                    badge: badge.clone(),
                })
            }
            _ => None,
        }
    }
}

/// Tells BetterTTV that the user is in a channel, so that others see their badge.
pub(crate) fn broadcast_me(channel_id: &str, user_id: &str) -> Vec<u8> {
    let message = json!({
        "name": "broadcast_me",
        "data": {
            "provider": "twitch",
            "providerId": user_id,
            "channel": format!("twitch:{channel_id}"),
        },
    });
    message.to_string().into_bytes()
}

/// Something that is said on a connection when it opens.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum BttvTopic {
    /// The events of the channel with this ID.
    Channel(String),
    /// The user is in a channel.
    Me { channel_id: String, user_id: String },
}

impl BttvTopic {
    fn encode_channel(name: &str, channel_id: &str) -> Vec<u8> {
        let message = json!({"name": name, "data": {"name": format!("twitch:{channel_id}")}});
        message.to_string().into_bytes()
    }
}

impl Subscription for BttvTopic {
    fn encode_subscribe(&self) -> Vec<u8> {
        match self {
            Self::Channel(id) => Self::encode_channel("join_channel", id),
            Self::Me {
                channel_id,
                user_id,
            } => broadcast_me(channel_id, user_id),
        }
    }

    fn encode_unsubscribe(&self) -> Vec<u8> {
        match self {
            Self::Channel(id) => Self::encode_channel("part_channel", id),
            Self::Me { .. } => Vec::new(),
        }
    }
}
