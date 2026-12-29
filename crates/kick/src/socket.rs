// SPDX-License-Identifier: MIT
//! The frames of Kick's chat socket, which speaks the Pusher protocol
//! (`providers/kick/ws/KickPusherManager.cpp`).

use serde::Deserialize;
use serde_json::{Value, json};

/// Where the chat socket is, unless the site says otherwise.
pub const URL: &str = "wss://ws-us2.pusher.com/app/34bf7a0ff419a2a775b9\
                       ?protocol=7&client=js&version=8.4.0&flash=false";

/// The channel that carries a chatroom's messages.
#[must_use]
pub fn chatroom_channel(chatroom_id: u64) -> String {
    format!("chatrooms.{chatroom_id}.v2")
}

/// Every channel that has something of a chat (`KickLiveUpdatesPrivate::joinImpl`). The last
/// one carries the messages.
#[must_use]
pub fn channels(chatroom_id: u64, channel_id: u64) -> [String; 6] {
    [
        format!("chatroom_{chatroom_id}"),
        format!("chatrooms.{chatroom_id}"),
        format!("channel.{channel_id}"),
        format!("channel_{channel_id}"),
        format!("predictions-channel-{channel_id}"),
        chatroom_channel(chatroom_id),
    ]
}

/// The frame that asks for a channel's events.
#[must_use]
pub fn subscribe(channel: &str) -> String {
    json!({"event": "pusher:subscribe", "data": {"auth": "", "channel": channel}}).to_string()
}

/// The frame that stops a channel's events.
#[must_use]
pub fn unsubscribe(channel: &str) -> String {
    json!({"event": "pusher:unsubscribe", "data": {"channel": channel}}).to_string()
}

/// The heartbeat, answered by [`Frame::Pong`].
pub const PING: &str = r#"{"event":"pusher:ping","data":0}"#;

/// What an event is about. The two are numbered apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A chatroom.
    Chatroom(u64),
    /// A channel.
    Channel(u64),
}

/// Something the server sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// The connection is up. The server wants a ping after this many quiet seconds.
    Established {
        /// `activity_timeout`, if it sent one.
        activity_timeout_secs: Option<u64>,
    },
    /// The answer to a ping.
    Pong,
    /// A chatroom's messages now arrive.
    Joined {
        /// The chatroom.
        chatroom_id: u64,
    },
    /// The server refused a subscription.
    SubscriptionError {
        /// The channel asked for.
        channel: String,
        /// The HTTP status of the refusal, if it sent one.
        status: Option<u64>,
    },
    /// Something happened in a chatroom or channel.
    Event {
        /// Where.
        source: Source,
        /// The event's name without `App\Events\`.
        name: String,
        /// Its contents.
        data: Value,
    },
    /// Anything else, which is ignored.
    Other,
}

#[derive(Deserialize)]
struct Raw {
    event: String,
    #[serde(default)]
    channel: String,
    /// JSON, written into a string.
    #[serde(default)]
    data: Value,
}

/// What `chatrooms.1.v2`, `chatroom_1`, `channel.1` and the like stand for.
fn source(channel: &str) -> Option<Source> {
    let id = channel
        .split(['.', '_', '-'])
        .find_map(|part| part.parse().ok())
        .filter(|&id| id > 0)?;
    Some(if channel.starts_with("chatroom") {
        Source::Chatroom(id)
    } else {
        Source::Channel(id)
    })
}

/// Reads one text frame.
#[must_use]
pub fn parse(text: &str) -> Frame {
    let Ok(raw) = serde_json::from_str::<Raw>(text) else {
        return Frame::Other;
    };
    let data = match raw.data {
        Value::String(inner) => serde_json::from_str(&inner).unwrap_or(Value::Null),
        other => other,
    };
    match raw.event.as_str() {
        "pusher:pong" => Frame::Pong,
        "pusher:connection_established" => Frame::Established {
            activity_timeout_secs: data["activity_timeout"].as_u64(),
        },
        "pusher:subscription_error" => Frame::SubscriptionError {
            channel: raw.channel,
            status: data["status"].as_u64(),
        },
        "pusher_internal:subscription_succeeded" => {
            let chat = raw.channel.starts_with("chatrooms.") && raw.channel.ends_with(".v2");
            match source(&raw.channel) {
                Some(Source::Chatroom(chatroom_id)) if chat => Frame::Joined { chatroom_id },
                _ => Frame::Other,
            }
        }
        event => match source(&raw.channel) {
            Some(source) => Frame::Event {
                source,
                name: event
                    .strip_prefix("App\\Events\\")
                    .unwrap_or(event)
                    .to_owned(),
                data,
            },
            None => Frame::Other,
        },
    }
}
