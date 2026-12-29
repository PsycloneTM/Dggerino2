// SPDX-License-Identifier: MIT
//! What the lines from Twitch do. Ported from `src/providers/twitch/IrcMessageHandler.cpp`.

use std::sync::Arc;
use std::time::Duration;

use chat_model::element::TimeOfDay;
use chat_model::flags::MessageFlags;
use chat_model::message::{ChannelPointReward, Message};
use chat_model::message_sink::{MessageContext, MessageSink, MessageSinkTraits};
use chat_model::vector_message_sink::VectorMessageSink;
use chat_util::helpers::now_ms;
use twitch_irc::IrcMessage;
use twitch_irc::connection::ANONYMOUS_USERNAME;
use twitch_irc::pool::ReadConnectionMode;

use super::{TwitchServer, lock};
use crate::channel::{TwitchChannel, UserState};
use crate::channel_messages::{hosting_message, user_list_message};
use crate::handler::{Effect, LineHandler, channel_name};
use crate::history::received_ms;
use crate::host::{LineHost, hides_blocked_users};
use crate::message_builder::{
    BuiltMessage, HighlightAlert, MessageChannel, make_reward_message, make_whisper_message,
    message_time_ms,
};
use crate::system_messages::{banned_message, is_login_expired, notice_message, system_message};

/// How long joins and parts are collected into one line.
const JOIN_PART_DELAY: Duration = Duration::from_millis(500);

fn has_badge(irc: &IrcMessage, wanted: &str) -> bool {
    let badges = irc.tags.get_or_empty("badges").split(',');
    badges
        .map(|badge| badge.split('/').next().unwrap_or_default())
        .any(|name| name == wanted)
}

fn is_moderator(irc: &IrcMessage) -> bool {
    has_badge(irc, "moderator") || has_badge(irc, "lead_moderator")
}

impl<Img: Send + Sync + Clone, Set: Send + Sync + Clone + PartialEq> TwitchServer<Img, Set> {
    /// Handles a line as if it came from the connection that reads.
    pub fn handle_line(&self, irc: &IrcMessage, now_ms: i64) {
        match irc.command.as_str() {
            "NOTICE" => return self.handle_notice(irc, now_ms),
            "USERSTATE" => return self.handle_user_state(irc),
            _ => {}
        }
        let Some(channel) = channel_name(irc).and_then(|name| self.channel(name)) else {
            return;
        };
        match irc.command.as_str() {
            "JOIN" => self.handle_join(&channel, irc),
            "PART" => self.handle_part(&channel, irc, now_ms),
            "ROOMSTATE" => {
                if let Some(id) = irc.tags.get("room-id")
                    && channel.set_room_id(id, now_ms)
                {
                    self.room_id_changed(&channel);
                }
                channel.update_room_modes(&irc.tags);
            }
            "PRIVMSG" => {
                let is_own = irc.tags.get_or_empty("user-id") == self.user().user_id;
                if is_own {
                    self.update_own_state(&channel, irc);
                }
                self.add_line(&channel, irc, now_ms);
                if is_own {
                    let color = channel.chatters().user_color(&irc.prefix.nick);
                    *lock(&self.own_color) = color;
                }
            }
            "CLEARCHAT" => {
                match irc.params.get(1) {
                    None => channel.channel().disable_all_messages(),
                    Some(user) if *user == self.user().username => {
                        let duration = irc.tags.get_or_empty("ban-duration").parse();
                        if let Ok(seconds) = duration {
                            channel.set_send_wait(seconds);
                        }
                    }
                    Some(_) => {}
                }
                self.add_line(&channel, irc, now_ms);
            }
            "USERNOTICE" | "CLEARMSG" => self.add_line(&channel, irc, now_ms),
            _ => {}
        }
    }

    pub(super) fn handle_write_line(&self, irc: &IrcMessage) {
        match irc.command.as_str() {
            "USERSTATE" => self.handle_user_state(irc),
            "NOTICE" => self.handle_notice(irc, now_ms()),
            "WHISPER" => self.handle_whisper(irc, now_ms()),
            "RECONNECT" => {
                self.add_global_system_message(
                    "Twitch Servers requested us to reconnect, reconnecting",
                );
                self.connect();
            }
            _ => {}
        }
    }

    // ---- messages ----

    /// Adds what a line says to its channel.
    fn add_line(&self, channel: &Arc<TwitchChannel<Img, Set>>, irc: &IrcMessage, now_ms: i64) {
        self.add_line_to(channel, irc, channel.channel(), now_ms);
    }

    /// Adds what a line of `channel` says to `sink`.
    fn add_line_to(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        irc: &IrcMessage,
        sink: &dyn MessageSink<Img, Set>,
        now_ms: i64,
    ) {
        let source_id = irc.tags.get("source-room-id");
        let host = LineHost::new(self, Some(channel.clone()), source_id);
        let settings = self.settings();
        let mut effects = Vec::new();
        channel.with_message_channel(self.host.is_watching(channel.name()), |info| {
            let mut handler = LineHandler {
                channel: info,
                settings: &settings.lines,
                host: &host,
                on_effect: &mut |effect| effects.push(effect),
            };
            handler.handle(irc, sink, &mut channel.threads(), now_ms);
        });
        for effect in effects {
            match effect {
                Effect::Alert(alert) => self.host.alert(channel.name(), &alert),
                Effect::Mention(message) => self.add_mention(message),
                Effect::ProbeSharedChat => self.probe_shared_chat(channel),
                Effect::AwaitReward(id) => channel.await_reward(id, irc.clone()),
            }
        }
    }

    pub(super) fn add_mention(&self, message: Arc<Message<Img, Set>>) {
        let mentions = &self.special.mentions;
        mentions.add_message(message, MessageContext::Original, None);
    }

    pub(super) fn alert(&self, channel: &str, alert: &HighlightAlert) {
        if *alert != HighlightAlert::default() {
            self.host.alert(channel, alert);
        }
    }

    /// The messages in the history of a channel, with a line for each day.
    pub(super) fn build_history(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        lines: &[IrcMessage],
    ) -> Vec<Arc<Message<Img, Set>>> {
        let traits = MessageSinkTraits::empty();
        let sink =
            VectorMessageSink::new(traits, MessageFlags::RECENT_MESSAGE, self.builder.clone());
        for line in lines {
            if let Some(time) = received_ms(line) {
                let (day, date) = self.host.local_date(time);
                if day != channel.last_date_days() {
                    channel.set_last_date_days(day);
                    let date = system_message(&date, TimeOfDay::default());
                    sink.add_message(Arc::new(date), MessageContext::Original, None);
                }
            }
            if line.command == "CLEARCHAT" && line.params.len() < 2 {
                sink.disable_all_messages();
            }
            self.add_line_to(channel, line, &sink, now_ms());
        }
        sink.take_messages()
    }

    /// Adds a channel point reward that Twitch reported (`addChannelPointReward`).
    pub fn add_reward(&self, reward: ChannelPointReward<Set>) {
        let Some(channel) = self.channel_by_id(&reward.channel_id) else {
            return;
        };
        if !reward.is_user_input_required {
            let host = LineHost::new(self, Some(channel.clone()), None);
            let settings = self.settings();
            let built = channel.with_message_channel(false, |info| {
                make_reward_message(reward, info, &settings.lines.message, &host, now_ms())
            });
            let message = Arc::new(built.message);
            channel.add_message(message, MessageContext::Original, None);
            self.alert(channel.name(), &built.alert);
            return;
        }
        for line in channel.add_reward(reward) {
            let sink = VectorMessageSink::new(
                MessageSinkTraits::ADD_MENTIONS_TO_GLOBAL_CHANNEL,
                MessageFlags::empty(),
                self.builder.clone(),
            );
            self.add_line_to(&channel, &line, &sink, now_ms());
            let Some(message) = sink.take_messages().pop() else {
                continue;
            };
            match channel.find_message_by_id(&message.id) {
                Some(shown) => {
                    channel.replace_message(&shown, &message);
                }
                None => channel.add_message(message, MessageContext::Repost, None),
            }
        }
    }

    fn handle_whisper(&self, irc: &IrcMessage, now_ms: i64) {
        let whispers = &self.special.whispers;
        let host = LineHost::new(self, None, None);
        let settings = self.settings();
        let info = MessageChannel {
            name: whispers.name(),
            room_id: "",
            in_shared_chat: false,
            is_broadcaster: false,
            is_mod: false,
            user_name: &self.user().username,
            is_live: false,
            is_watching: false,
            chatters: &chat_model::channel_chatters::ChannelChatters::new(),
        };
        let built = make_whisper_message(irc, &info, &settings.lines.message, &host, now_ms);
        let Some(BuiltMessage { message, alert }) = built else {
            return;
        };
        message.flags.insert(MessageFlags::WHISPER);
        self.alert(whispers.name(), &alert);
        lock(&self.last_whisperer).clone_from(&message.login_name);
        self.add_whisper_user(&message.login_name);

        let message = Arc::new(message);
        if message.flags.contains(MessageFlags::SHOW_IN_MENTIONS) {
            self.add_mention(message.clone());
        }
        self.add_whisper(
            &message,
            MessageFlags::DO_NOT_TRIGGER_NOTIFICATION | MessageFlags::DO_NOT_LOG,
        );
    }

    /// Shows a whisper, also in channels if the user wants that, where it gets `flags` as well.
    pub(super) fn add_whisper(&self, message: &Arc<Message<Img, Set>>, flags: MessageFlags) {
        let whispers = &self.special.whispers;
        whispers.add_message(message.clone(), MessageContext::Original, None);
        if self.settings().inline_whispers && !self.host.suppresses_inline_whispers() {
            let flags = message.flags.get() | flags;
            for channel in self.channels() {
                channel.add_message(message.clone(), MessageContext::Repost, Some(flags));
            }
        }
    }

    // ---- notices ----

    fn handle_notice(&self, irc: &IrcMessage, now_ms: i64) {
        let time = self.host.time_of_day(message_time_ms(&irc.tags, now_ms));
        let now = self.host.time_of_day(now_ms);
        let user = self.user();
        let line = Arc::new(notice_message(irc, &user.username, time, now));
        if is_login_expired(irc) {
            self.host.login_expired(&user);
        }
        let Some(name) = channel_name(irc).filter(|name| *name != "jtv") else {
            self.add_to_all(&line);
            for channel in self.special.all() {
                channel.add_message(line.clone(), MessageContext::Original, None);
            }
            return;
        };
        let Some(channel) = self.channel(name) else {
            return;
        };

        let kind = irc.tags.get_or_empty("msg-id");
        let text = &line.message_text;
        let line = match kind {
            "usage_delete" => {
                channel.add_system_message(
                    "Usage: /delete <msg-id> - Deletes the specified message. Can't take more \
                     than one argument.",
                );
                return;
            }
            "bad_delete_message_error" => {
                channel.add_system_message(
                    "There was a problem deleting the message. It might be from another channel \
                     or too old to delete.",
                );
                return;
            }
            "host_on" | "host_target_went_offline" => {
                let words: Vec<_> = text.split(' ').collect();
                let hosted = match (kind, words.as_slice()) {
                    ("host_on", [_, _, name]) => name.strip_suffix('.').unwrap_or(name),
                    ("host_target_went_offline", [name, _, _, _, _, _, _]) => name,
                    _ => return,
                };
                Arc::new(hosting_message(hosted, kind == "host_on", now))
            }
            "room_mods" | "vips_success" => {
                let text = if kind == "vips_success" {
                    text.strip_suffix('.').unwrap_or(text)
                } else {
                    text
                };
                let (prefix, users) = text.split_once(':').unwrap_or((text, ""));
                let users = users.split(':').next().unwrap_or_default();
                let mut users: Vec<_> = users.trim_start().split(", ").collect();
                users.sort_by_key(|user| user.to_lowercase());
                let line = self.user_list(&channel, prefix, &users, MessageFlags::empty(), now);
                Arc::new(line)
            }
            _ => line,
        };
        channel.add_message(line, MessageContext::Original, None);

        let word = match kind {
            "msg_slowmode" => 21,
            "msg_timedout" => 5,
            _ => return,
        };
        if let Some(Ok(seconds)) = irc.content().split(' ').nth(word).map(str::parse) {
            channel.set_send_wait(seconds);
        }
    }

    /// A line that lists users of a channel in their colours.
    pub(super) fn user_list(
        &self,
        channel: &TwitchChannel<Img, Set>,
        prefix: &str,
        users: &[&str],
        flags: MessageFlags,
        time: TimeOfDay,
    ) -> Message<Img, Set> {
        let users: Vec<_> = users.iter().map(|user| (*user, *user)).collect();
        let color = |user: &str| channel.chatters().user_color(user);
        user_list_message(prefix, &users, color, flags, time)
    }

    // ---- the state of the user and others ----

    fn update_user_state(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        update: impl FnOnce(&mut UserState),
    ) {
        if channel.update_user_state(update) {
            self.refresh_pinned_message(channel);
            self.refresh_subscriptions(channel);
        }
    }

    fn handle_user_state(&self, irc: &IrcMessage) {
        let Some(channel) = channel_name(irc).and_then(|name| self.channel(name)) else {
            return;
        };
        self.update_user_state(&channel, |user| {
            let has_badges = irc.tags.get("badges").is_some();
            if has_badges {
                user.is_vip = has_badge(irc, "vip");
                user.is_staff = has_badge(irc, "staff");
            }
            if has_badges && is_moderator(irc) {
                user.is_mod = true;
            } else if let Some(is_mod) = irc.tags.get("mod") {
                user.is_mod = is_mod == "1";
            }
        });
        if channel.has_high_rate_limit() {
            channel.set_send_wait(0);
        }
    }

    /// Learns from a message of the user what the user is in the channel, and when they can write
    /// again.
    fn update_own_state(&self, channel: &Arc<TwitchChannel<Img, Set>>, irc: &IrcMessage) {
        if irc.tags.get("badges").is_some() {
            self.update_user_state(channel, |user| {
                *user = UserState {
                    is_mod: is_moderator(irc),
                    is_vip: has_badge(irc, "vip"),
                    is_staff: has_badge(irc, "staff"),
                };
            });
        }
        channel.set_send_wait(0);
        if !channel.has_high_rate_limit() {
            channel.set_send_wait(channel.room_modes().slow_mode);
        }
    }

    /// Whether a line is about the user of the connection that reads.
    fn is_reader(&self, nick: &str) -> bool {
        let is_authenticated = self
            .connections
            .get()
            .is_none_or(|connections| connections.read_mode == ReadConnectionMode::Authenticated);
        if is_authenticated {
            nick == self.user().username
        } else {
            nick == ANONYMOUS_USERNAME
        }
    }

    fn handle_join(&self, channel: &Arc<TwitchChannel<Img, Set>>, irc: &IrcMessage) {
        let nick = &irc.prefix.nick;
        if self.is_reader(nick) {
            channel.add_system_message("joined channel");
            if let Some(since) = channel.mark_joined(now_ms()) {
                self.load_missed_history(channel, since);
            }
        } else if self.settings().show_joins && !self.hides_user(channel, nick) {
            let is_first = channel.chatters().add_joined_user(nick);
            self.add_join_part_line(channel, is_first, true);
        }
    }

    fn handle_part(&self, channel: &Arc<TwitchChannel<Img, Set>>, irc: &IrcMessage, now_ms: i64) {
        let nick = &irc.prefix.nick;
        if self.is_reader(nick) {
            let line = banned_message(false, self.host.time_of_day(now_ms));
            channel.add_message(Arc::new(line), MessageContext::Original, None);
        } else if self.settings().show_parts && !self.hides_user(channel, nick) {
            let is_first = channel.chatters().add_parted_user(nick);
            self.add_join_part_line(channel, is_first, false);
        }
    }

    fn hides_user(&self, channel: &TwitchChannel<Img, Set>, login: &str) -> bool {
        self.blocks.has_login(login)
            && hides_blocked_users(
                &self.settings().lines,
                channel.is_mod(),
                channel.is_broadcaster(),
            )
    }

    /// Lists the users that joined or parted, a moment after the first of them.
    fn add_join_part_line(
        &self,
        channel: &Arc<TwitchChannel<Img, Set>>,
        is_first: bool,
        joined: bool,
    ) {
        if !is_first {
            return;
        }
        let channel = Arc::downgrade(channel);
        self.spawn(|server| async move {
            tokio::time::sleep(JOIN_PART_DELAY).await;
            let Some(channel) = channel.upgrade() else {
                return;
            };
            let (prefix, users) = if joined {
                ("Users joined:", channel.chatters().flush_joined())
            } else {
                ("Users parted:", channel.chatters().flush_parted())
            };
            let users: Vec<_> = users.iter().map(String::as_str).collect();
            let time = server.host.time_of_day(now_ms());
            let line = server.user_list(&channel, prefix, &users, MessageFlags::COLLAPSED, time);
            channel.add_message(Arc::new(line), MessageContext::Original, None);
        });
    }
}
