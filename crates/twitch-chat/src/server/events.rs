// SPDX-License-Identifier: MIT
//! What EventSub reports, and what the server asks it for. Ported from
//! `src/providers/twitch/eventsub/Connection.cpp` and `TwitchChannel::refreshPubSub`.

use std::sync::{Arc, Weak};

use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_sink::{MessageContext, MessageSink};
use twitch_eventsub::events::{LowTrustStatus, ModerateAction};
use twitch_eventsub::{
    EventKind, Notification, SubscribeError, SubscriptionApi, SubscriptionRequest,
};
use twitch_helix::ErrorKind;
use twitch_irc::Tags;

use super::TwitchServer;
use crate::channel::TwitchChannel;
use crate::eventsub_messages::{
    EventContext, automod_badge, automod_hold_message, automod_id, moderation_message,
    own_message_message, suspicious_message, suspicious_update_message,
};
use crate::message_builder::highlight;
use crate::pubsub::PubSubEvent;
use crate::rewards::parse_redemption;
use crate::system_messages::clear_chat_message;

/// Makes subscriptions with the login of the current account.
pub(super) struct HelixSubscriptions<Img: Send + Sync + 'static, Set: Send + Sync + 'static>(
    pub(super) Weak<TwitchServer<Img, Set>>,
);

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> SubscriptionApi
    for HelixSubscriptions<Img, Set>
{
    async fn create(
        &self,
        request: &SubscriptionRequest,
        session_id: &str,
    ) -> Result<String, SubscribeError> {
        let server = self.0.upgrade().ok_or(SubscribeError::Failed)?;
        let conditions = request.conditions.iter();
        let conditions: Vec<_> = conditions.map(|(k, v)| (k.as_str(), v.as_str())).collect();
        let created = server.helix.create_eventsub_subscription(
            &request.kind,
            &request.version,
            &conditions,
            session_id,
        );
        match created.await {
            Ok(created) => Ok(created.id),
            Err(error) => {
                let kind = &request.kind;
                tracing::debug!(target: "twitch.eventsub", "can't subscribe to {kind}: {error}");
                Err(match error.kind {
                    ErrorKind::NoSession | ErrorKind::Forwarded | ErrorKind::Unknown => {
                        SubscribeError::Retry
                    }
                    _ => SubscribeError::Failed,
                })
            }
        }
    }

    async fn delete(&self, id: &str) {
        if let Some(server) = self.0.upgrade()
            && let Err(error) = server.helix.delete_eventsub_subscription(id).await
        {
            tracing::warn!(target: "twitch.eventsub", "can't unsubscribe: {error}");
        }
    }
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Asks for the channel's rewards and pins, which anyone may know about.
    pub(super) fn listen_to_pubsub(&self, channel: &TwitchChannel<Img, Set>) {
        let Some(connections) = self.connections.get() else {
            return;
        };
        if let Some(pub_sub) = &connections.pub_sub {
            channel.keep_pubsub_subscription(pub_sub.listen(&channel.room_id()));
        }
    }

    /// Handles an event of PubSub.
    pub fn handle_pubsub_event(&self, event: PubSubEvent) {
        match event {
            PubSubEvent::RewardRedeemed(redemption) => {
                let make_images = |images| self.host.image_set(images);
                self.add_reward(parse_redemption(&redemption, &make_images));
            }
            PubSubEvent::Pinned(channel) => {
                if let Some(channel) = self.channel_by_id(&channel) {
                    self.refresh_pinned_message(&channel);
                }
            }
            PubSubEvent::Unpinned(channel) => {
                if let Some(channel) = self.channel_by_id(&channel) {
                    channel.clear_pinned_message();
                }
            }
        }
    }

    /// Asks for the events that the user may know about in a channel. Moderators get all of them,
    /// others only what happens to their own messages.
    pub(super) fn refresh_subscriptions(&self, channel: &TwitchChannel<Img, Set>) {
        let Some(event_sub) = self.connections.get().and_then(|c| c.event_sub.as_ref()) else {
            return;
        };
        let room_id = channel.room_id();
        let user = self.user();
        let kinds: &[(&str, &str)] = if room_id.is_empty() || user.is_anonymous() {
            &[]
        } else if channel.has_mod_rights() {
            &[
                ("channel.moderate", "2"),
                ("automod.message.hold", "2"),
                ("automod.message.update", "2"),
                ("channel.suspicious_user.message", "1"),
                ("channel.suspicious_user.update", "1"),
            ]
        } else {
            &[
                ("channel.chat.user_message_hold", "1"),
                ("channel.chat.user_message_update", "1"),
            ]
        };
        let requests = kinds.iter().map(|(kind, version)| {
            let role = if kind.starts_with("channel.chat.") {
                "user_id"
            } else {
                "moderator_user_id"
            };
            SubscriptionRequest {
                kind: (*kind).to_owned(),
                version: (*version).to_owned(),
                owner_id: user.user_id.clone(),
                conditions: vec![
                    ("broadcaster_user_id".to_owned(), room_id.clone()),
                    (role.to_owned(), user.user_id.clone()),
                ],
            }
        });
        channel.set_subscriptions(requests, |request| event_sub.subscribe(request));
    }

    /// Handles an event as if EventSub reported it.
    pub fn handle_event(&self, notification: &Notification) {
        let Some(channel) = self.channel(&notification.event.channel) else {
            return;
        };
        let time_ms = notification.time_ms;
        let context = EventContext {
            channel: channel.name(),
            chatters: channel.chatters(),
            time_ms,
            time: self.host.time_of_day(time_ms),
        };
        let add = |message| {
            channel.add_message(Arc::new(message), MessageContext::Original, None);
        };
        let badge = || automod_badge(self.host.automod_icon());
        let settings = self.settings();
        match &notification.event.kind {
            EventKind::Moderate {
                moderator, action, ..
            } if *action == ModerateAction::Clear => {
                let time = context.time;
                let line = clear_chat_message(&moderator.login, context.channel, 1, time_ms, time);
                channel.add_or_replace_clear_chat(Arc::new(line), time_ms);
            }
            EventKind::Moderate {
                moderator,
                source,
                action,
            } => {
                let limit = settings.lines.deleted_message_length_limit;
                let source = source.as_ref();
                let line = moderation_message(&context, moderator, source, action, limit);
                let Some(line) = line else { return };
                if line.flags.contains(MessageFlags::TIMEOUT) {
                    channel.add_or_replace_timeout(Arc::new(line), time_ms);
                } else if !settings.lines.hide_deletion_actions {
                    add(line);
                }
            }
            EventKind::AutomodHold(held) => {
                let mode = settings.lines.message.username_display_mode;
                let hide_terms = self.host.hides_blocked_terms();
                let line = automod_hold_message(&context, held, badge(), mode, hide_terms);
                let line = self.highlight_event(&channel, line, &held.text);
                let automod = &self.special.automod;
                automod.add_message(line, MessageContext::Original, None);
            }
            EventKind::AutomodUpdate { message_id } => {
                channel.disable_message(&automod_id(message_id));
            }
            EventKind::SuspiciousMessage(message) => {
                // Monitored messages come over IRC.
                if message.status == LowTrustStatus::Restricted {
                    let line = suspicious_message(&context, message, badge());
                    self.highlight_event(&channel, line, &message.text);
                }
            }
            EventKind::SuspiciousUpdate {
                moderator,
                user,
                status,
            } => add(suspicious_update_message(
                &context, moderator, user, *status,
            )),
            EventKind::OwnMessageHeld { message_id } => {
                add(own_message_message(&context, message_id, None, badge()));
            }
            EventKind::OwnMessageUpdated { message_id, status } => {
                let status = Some(*status);
                add(own_message_message(&context, message_id, status, badge()));
            }
        }
    }

    /// Adds a held message to its channel, and to the mentions if it is a highlight.
    fn highlight_event(
        &self,
        channel: &TwitchChannel<Img, Set>,
        mut line: Message<Img, Set>,
        text: &str,
    ) -> Arc<Message<Img, Set>> {
        let highlights = self.host.highlights();
        let is_watching = self.host.is_watching(channel.name());
        let alert = channel.with_message_channel(is_watching, |info| {
            highlight(
                &mut line,
                &[],
                text,
                &Tags::default(),
                info,
                &highlights,
                false,
            )
        });
        self.alert(channel.name(), &alert);
        let line = Arc::new(line);
        channel.add_message(line.clone(), MessageContext::Original, None);
        if line.flags.contains(MessageFlags::SHOW_IN_MENTIONS) {
            self.add_mention(line.clone());
        }
        line
    }
}
