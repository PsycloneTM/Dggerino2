// SPDX-License-Identifier: MIT
//! Sending messages. Ported from `src/providers/twitch/TwitchIrcServer.cpp`.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chat_model::message_sink::MessageContext;
use chat_util::helpers::now_ms;
use twitch_helix::{ErrorKind, HelixError, SendMessage};
use twitch_irc::IrcMessage;

use super::{TwitchServer, lock};
use crate::channel::{TwitchChannel, is_unknown_command};
use crate::channel_messages::login_message;
use crate::handler::channel_name;

/// Twitch counts the messages in this time, and a little is added.
const WINDOW: Duration = Duration::from_secs(32);
/// The same warning isn't shown again for this time.
const WARNING_INTERVAL: Duration = Duration::from_secs(30);

/// How many messages the user sent lately, so that they don't send too many and get banned.
#[derive(Debug, Default)]
pub(super) struct SendLimits {
    /// In channels where the user has no role.
    usual: VecDeque<Instant>,
    /// In channels where the user is a moderator or VIP.
    high: VecDeque<Instant>,
    warned_of_speed: Option<Instant>,
    warned_of_amount: Option<Instant>,
}

impl SendLimits {
    /// Counts a message that is to be sent now. If it can't be, returns the warning to show,
    /// which is empty if it was shown just before.
    fn count(&mut self, has_high_limit: bool, now: Instant) -> Result<(), &'static str> {
        let (sent, max, interval) = if has_high_limit {
            (&mut self.high, 99, Duration::from_millis(100))
        } else {
            (&mut self.usual, 19, Duration::from_millis(1100))
        };
        let warn = |warned: &mut Option<Instant>, text| {
            if warned.is_some_and(|warned| warned + WARNING_INTERVAL >= now) {
                return Err("");
            }
            *warned = Some(now);
            Err(text)
        };
        if sent.back().is_some_and(|last| *last + interval > now) {
            let text = "You are sending messages too quickly.";
            return warn(&mut self.warned_of_speed, text);
        }
        while sent.front().is_some_and(|first| *first + WINDOW < now) {
            sent.pop_front();
        }
        if sent.len() >= max {
            let text = "You are sending too many messages.";
            return warn(&mut self.warned_of_amount, text);
        }
        sent.push_back(now);
        Ok(())
    }
}

fn error_text(error: &HelixError) -> String {
    let message = match error.message.as_str() {
        "" => "(empty message)",
        message => message,
    };
    let text = match error.kind {
        ErrorKind::Forbidden => "You are not allowed to send messages in this channel.",
        ErrorKind::MessageTooLarge => "Your message was too long.",
        ErrorKind::UserMissingScope => {
            "Missing required scope. Re-login with your account and try again."
        }
        ErrorKind::Forwarded => message,
        _ => return format!("Unknown error: {message}"),
    };
    text.to_owned()
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Sends what the user wrote, unless a command should have handled it. `reply_to` is the ID of
    /// the message that it answers.
    pub fn send_message(&self, channel: &str, message: &str, reply_to: Option<&str>) {
        let Some(channel) = self.channel(channel) else {
            return;
        };
        if !self.is_logged_in() {
            if !message.is_empty() {
                let line = login_message(self.host.time_of_day(now_ms()));
                channel.add_message(Arc::new(line), MessageContext::Original, None);
            }
            return;
        }
        let settings = self.settings();
        let message = self.host.replace_short_codes(message);
        let message = channel.prepare_message(&message, settings.allow_duplicate_messages);
        if message.is_empty() {
            return;
        }
        if settings.send_with_api && is_unknown_command(&message) {
            let command = message.split(' ').next().unwrap_or_default();
            channel.add_system_message(&format!("{command} is not a known command."));
            return;
        }
        self.send_provider_activity(&channel);
        let limit = lock(&self.send_limits).count(channel.has_high_rate_limit(), Instant::now());
        if let Err(warning) = limit {
            if !warning.is_empty() {
                channel.add_system_message(warning);
            }
            return;
        }
        if settings.send_with_api {
            self.send_with_api(&channel, &message, reply_to);
        } else {
            let tags = reply_to.map(|id| format!("@reply-parent-msg-id={id} "));
            let tags = tags.unwrap_or_default();
            let line = format!("{tags}PRIVMSG #{} :{message}", channel.name());
            // Dropped while reconnecting. C++ says nothing then.
            if !self.send_raw(&line) {
                channel.add_system_message("Your message was not sent: not connected to Twitch.");
                return;
            }
        }
        channel.set_last_sent_message(message);
    }

    /// Says so in the chat if a message was lost with the connection. It isn't sent again, as
    /// Twitch may have received it.
    pub(super) fn report_unsent(&self, line: &str) {
        let Ok(line) = IrcMessage::parse(line) else {
            return;
        };
        if line.command == "PRIVMSG"
            && let Some(channel) = channel_name(&line).and_then(|name| self.channel(name))
        {
            channel.add_system_message(
                "Your message may not have been sent: the connection to Twitch was lost.",
            );
        }
    }

    /// Sends a line to the IRC server. Returns `false` if it was dropped for want of a connection.
    pub fn send_raw(&self, line: &str) -> bool {
        let connections = self.connections.get();
        connections.is_some_and(|connections| connections.write.send_raw(line))
    }

    fn send_with_api(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        message: &str,
        reply_to: Option<&str>,
    ) {
        let broadcaster_id = channel.room_id();
        if broadcaster_id.is_empty() {
            channel.add_system_message("Sending messages in this channel isn't possible.");
            return;
        }
        let message = SendMessage {
            broadcaster_id,
            sender_id: self.user().user_id.clone(),
            message: message.to_owned(),
            reply_parent_message_id: reply_to.unwrap_or_default().to_owned(),
            pin: false,
        };
        let channel = channel.clone();
        self.spawn(|server| async move {
            let problem = match server.helix.send_chat_message(&message).await {
                Ok(sent) if sent.is_sent => return,
                Ok(sent) => sent.drop_reason.map_or_else(
                    || "Your message was not sent.".to_owned(),
                    |reason| reason.message,
                ),
                Err(error) => error_text(&error),
            };
            channel.add_system_message(&problem);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits() {
        let mut limits = SendLimits::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(limits.count(false, at(0)), Ok(()));
        let too_quick = "You are sending messages too quickly.";
        assert_eq!(limits.count(false, at(1000)), Err(too_quick));
        assert_eq!(limits.count(false, at(1050)), Err(""));
        // Channels where the user is a moderator count for themselves.
        assert_eq!(limits.count(true, at(1050)), Ok(()));
        for index in 1..19 {
            assert_eq!(limits.count(false, at(1100 * index)), Ok(()));
        }
        let too_many = "You are sending too many messages.";
        assert_eq!(limits.count(false, at(1100 * 19)), Err(too_many));
        // The first message no longer counts.
        assert_eq!(limits.count(false, at(32_001)), Ok(()));
        assert_eq!(limits.count(false, at(33_200)), Ok(()));
    }
}
