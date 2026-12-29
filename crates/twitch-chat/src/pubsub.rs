// SPDX-License-Identifier: MIT
//! Channel point rewards and pinned messages from Twitch's PubSub. Ported from
//! `src/providers/twitch/PubSubManager.cpp`, `PubSubClient.cpp` and `pubsubmessages/`.
//!
//! Everything else that PubSub had comes from EventSub, which has no such events for viewers.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chat_net::types::NetworkError;
use chat_net::{
    PubSubManager, SharedSubscriptions, Subscription, SubscriptionGuard, WebSocketPool,
};
use serde_json::{Value, json};
use tokio::runtime::Handle;

/// Where PubSub is.
pub const URL: &str = "wss://pubsub-edge.twitch.tv";
/// The time between pings.
pub const PING_INTERVAL: Duration = Duration::from_secs(15);

/// Twitch allows this many topics on a connection.
const MAX_TOPICS: usize = 50;
const REWARDS: &str = "community-points-channel-v1.";
const PINS: &str = "pinned-chat-updates-v1.";

/// What PubSub reports.
#[derive(Debug, Clone, PartialEq)]
pub enum PubSubEvent {
    /// A reward was redeemed, see [`crate::rewards::parse_redemption`].
    RewardRedeemed(Value),
    /// A message was pinned in the channel with this ID, or its pin was changed.
    Pinned(String),
    /// The pinned message of the channel with this ID was unpinned.
    Unpinned(String),
}

impl PubSubEvent {
    /// Reads a message of the server. None for answers and for events of no interest.
    pub fn parse(message: &[u8]) -> Option<Self> {
        let message: Value = serde_json::from_slice(message).ok()?;
        match message["type"].as_str() {
            Some("MESSAGE") => {}
            Some("RESPONSE") => {
                let error = message["error"].as_str().unwrap_or_default();
                if !error.is_empty() {
                    tracing::debug!(target: "twitch.pubsub", "can't listen: {error}");
                }
                return None;
            }
            _ => return None,
        }
        let topic = message["data"]["topic"].as_str()?;
        let event: Value = serde_json::from_str(message["data"]["message"].as_str()?).ok()?;
        let kind = event["type"].as_str()?;
        if let Some(channel) = topic.strip_prefix(PINS) {
            return match kind {
                "pin-message" | "update-message" => Some(Self::Pinned(channel.to_owned())),
                "unpin-message" => Some(Self::Unpinned(channel.to_owned())),
                _ => None,
            };
        }
        let is_reward = topic.starts_with(REWARDS)
            && matches!(kind, "reward-redeemed" | "automatic-reward-redeemed");
        is_reward.then(|| Self::RewardRedeemed(event["data"]["redemption"].clone()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Topic(String);

impl Topic {
    fn encode(&self, kind: &str) -> Vec<u8> {
        // Twitch puts it in its answer.
        static NONCE: AtomicU64 = AtomicU64::new(1);
        let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
        let message = json!({
            "type": kind,
            "nonce": format!("{nonce:032x}"),
            "data": {"topics": [self.0]},
        });
        message.to_string().into_bytes()
    }
}

impl Subscription for Topic {
    fn encode_subscribe(&self) -> Vec<u8> {
        self.encode("LISTEN")
    }

    fn encode_unsubscribe(&self) -> Vec<u8> {
        self.encode("UNLISTEN")
    }
}

/// The connections to PubSub. No login is needed.
pub struct PubSub {
    connections: Arc<SharedSubscriptions<Topic>>,
}

impl PubSub {
    /// Calls `on_event` with the events of channels. Connects on `runtime` when the first is
    /// added.
    pub fn new(
        pool: WebSocketPool,
        url: &str,
        ping_interval: Duration,
        runtime: &Handle,
        on_event: impl Fn(PubSubEvent) + Send + Sync + 'static,
    ) -> Result<Self, NetworkError> {
        let manager = PubSubManager::new(pool, url)?
            .with_max_subscriptions(MAX_TOPICS)
            .with_ping(br#"{"type":"PING"}"#, ping_interval)
            .with_message_handler(move |message| {
                if let Some(event) = PubSubEvent::parse(message) {
                    on_event(event);
                }
            });
        let connections = SharedSubscriptions::new(manager, runtime.clone());
        Ok(Self { connections })
    }

    /// Asks for the events of a channel until the guard is dropped.
    pub fn listen(&self, channel_id: &str) -> SubscriptionGuard {
        let topics = [REWARDS, PINS].map(|topic| Topic(format!("{topic}{channel_id}")));
        self.connections.subscribe(topics.into())
    }

    /// The number of connections.
    pub fn connection_count(&self) -> usize {
        self.connections.manager().client_count()
    }

    /// Closes the connections, so that they are made again.
    pub fn reconnect(&self) {
        self.connections.manager().reconnect(false);
    }
}
