// SPDX-License-Identifier: MIT
//! Turns the lines of a channel into messages, for live chat and for its history. Ported from
//! `parseMessageInto` and `addMessage` in `src/providers/twitch/IrcMessageHandler.cpp`.

use std::sync::Arc;

use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_similarity::SimilarityConfig;
use chat_model::message_sink::{MessageContext, MessageSink, MessageSinkTraits};
use twitch_irc::IrcMessage;

use crate::message_builder::{
    BuiltMessage, HighlightAlert, MessageChannel, MessageSettings, TwitchMessageHost,
    make_chat_message, make_notice_message, message_time_ms,
};
use crate::replies::{ReplyContext, ReplyThreads};
use crate::rewards::reward_id;
use crate::system_messages::{
    clear_chat_message, deletion_message, notice_message, timeout_message,
};
use crate::user_notice::read_user_notice;

/// The settings that lines depend on.
#[derive(Debug, Clone)]
#[allow(clippy::struct_excessive_bools)]
pub struct HandlerSettings {
    /// Those of a single message.
    pub message: MessageSettings,
    /// `autoSubToParticipatedThreads`
    pub subscribe_to_own_threads: bool,
    /// `hideDeletionActions`
    pub hide_deletion_actions: bool,
    /// `deletedMessageLengthLimit`
    pub deleted_message_length_limit: usize,
    /// Those of similar messages.
    pub similarity: SimilarityConfig,
    /// `hideSimilar`
    pub hide_similar: bool,
    /// `shownSimilarTriggerHighlights`
    pub shown_similar_trigger_highlights: bool,
}

impl Default for HandlerSettings {
    fn default() -> Self {
        Self {
            message: MessageSettings::default(),
            subscribe_to_own_threads: true,
            hide_deletion_actions: false,
            deleted_message_length_limit: 50,
            similarity: SimilarityConfig {
                enabled: false,
                hide_myself: false,
                by_same_user: true,
                max_messages_to_check: 3,
                max_delay_secs: 5,
                percentage: 0.9,
                color_disabled: true,
            },
            hide_similar: false,
            shown_similar_trigger_highlights: false,
        }
    }
}

/// What the application does about a line, apart from showing it.
#[derive(Debug)]
pub enum Effect<Img, Set> {
    /// Play a sound or flash the window.
    Alert(HighlightAlert),
    /// List the message in mentions.
    Mention(Arc<Message<Img, Set>>),
    /// Ask Twitch whether the channel shares its chat (`probeSharedChatSession`).
    ProbeSharedChat,
    /// The message redeemed this reward, but it isn't known yet. Once it is, replace the message
    /// (`addQueuedRedemption`).
    AwaitReward(String),
}

/// Where the lines of a channel go.
pub struct LineHandler<'a, Img, Set> {
    /// The channel.
    pub channel: &'a MessageChannel<'a>,
    /// The settings.
    pub settings: &'a HandlerSettings,
    /// What the messages need from the application.
    pub host: &'a dyn TwitchMessageHost<Img, Set>,
    /// Told what else to do.
    pub on_effect: &'a mut dyn FnMut(Effect<Img, Set>),
}

impl<Img, Set> std::fmt::Debug for LineHandler<'_, Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LineHandler")
            .field("channel", &self.channel)
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

impl<Img, Set: Clone> LineHandler<'_, Img, Set> {
    /// Adds what `irc` says to `sink`. `now_ms` is the time.
    ///
    /// For live chat, disable all messages before a `CLEARCHAT` without a user.
    pub fn handle(
        &mut self,
        irc: &IrcMessage,
        sink: &dyn MessageSink<Img, Set>,
        threads: &mut ReplyThreads<Img, Set>,
        now_ms: i64,
    ) {
        match irc.command.as_str() {
            "PRIVMSG" => self.add_message(irc, sink, threads, now_ms),
            "USERNOTICE" => self.add_user_notice(irc, sink, threads, now_ms),
            "NOTICE" => {
                let time = self.host.time_of_day(message_time_ms(&irc.tags, now_ms));
                let now = self.host.time_of_day(now_ms);
                let message = notice_message(irc, self.channel.user_name, time, now);
                sink.add_message(Arc::new(message), MessageContext::Original, None);
            }
            "CLEARCHAT" => self.clear_chat(irc, sink, now_ms),
            "CLEARMSG" => self.clear_message(irc, sink, now_ms),
            _ => {}
        }
    }

    fn add_user_notice(
        &mut self,
        irc: &IrcMessage,
        sink: &dyn MessageSink<Img, Set>,
        threads: &mut ReplyThreads<Img, Set>,
        now_ms: i64,
    ) {
        let settings = &self.settings.message;
        let Some(notice) = read_user_notice(irc, self.channel, settings, self.host, now_ms) else {
            return;
        };
        if notice.has_chat_message {
            self.add_message(irc, sink, threads, now_ms);
        }
        if let Some(BuiltMessage { message, alert }) = notice.event {
            let message = Arc::new(message);
            sink.add_message(message.clone(), MessageContext::Original, None);
            self.alert(alert);
            if notice.event_can_be_mention {
                self.mention(message, sink);
            }
        }
    }

    fn add_message(
        &mut self,
        irc: &IrcMessage,
        sink: &dyn MessageSink<Img, Set>,
        threads: &mut ReplyThreads<Img, Set>,
        now_ms: i64,
    ) {
        if let Some(id) = reward_id(&irc.tags)
            && sink
                .sink_traits()
                .contains(MessageSinkTraits::REQUIRES_KNOWN_CHANNEL_POINT_REWARD)
            && self.host.channel_point_reward(id).is_none()
        {
            (self.on_effect)(Effect::AwaitReward(id.to_owned()));
        }

        let reply: ReplyContext<Img, Set> = threads.context(
            irc,
            self.channel.user_name,
            self.settings.subscribe_to_own_threads,
            |id| sink.find_message_by_id(id),
        );
        let make = if irc.command == "USERNOTICE" {
            make_notice_message
        } else {
            make_chat_message
        };
        let settings = &self.settings.message;
        let Some(BuiltMessage { message, alert }) =
            make(irc, self.channel, settings, self.host, &reply, now_ms)
        else {
            return;
        };
        let message = Arc::new(message);
        if let Some(thread) = &reply.thread {
            thread.add_to_thread(&message);
        }

        sink.apply_similarity_filters(&message, &self.settings.similarity, self.channel.user_name);
        if !message.flags.contains(MessageFlags::SIMILAR)
            || (!self.settings.hide_similar && self.settings.shown_similar_trigger_highlights)
        {
            self.alert(alert);
        }
        if message.flags.contains(MessageFlags::HIGHLIGHTED) {
            self.mention(message.clone(), sink);
        }
        if message.flags.contains(MessageFlags::SHARED_MESSAGE) {
            (self.on_effect)(Effect::ProbeSharedChat);
        }
        let sender = message.display_name.clone();
        sink.add_message(message, MessageContext::Original, None);
        self.channel.chatters.add_recent_chatter(&sender);
    }

    fn alert(&mut self, alert: HighlightAlert) {
        if alert != HighlightAlert::default() {
            (self.on_effect)(Effect::Alert(alert));
        }
    }

    fn mention(&mut self, message: Arc<Message<Img, Set>>, sink: &dyn MessageSink<Img, Set>) {
        if message.flags.contains(MessageFlags::SHOW_IN_MENTIONS)
            && sink
                .sink_traits()
                .contains(MessageSinkTraits::ADD_MENTIONS_TO_GLOBAL_CHANNEL)
        {
            (self.on_effect)(Effect::Mention(message));
        }
    }

    fn clear_chat(&self, irc: &IrcMessage, sink: &dyn MessageSink<Img, Set>, now_ms: i64) {
        let time_ms = message_time_ms(&irc.tags, now_ms);
        let time = self.host.time_of_day(time_ms);
        let channel_name = channel_name(irc).unwrap_or_default();
        match irc.params.as_slice() {
            [] => {}
            [_] => {
                let message = clear_chat_message("", channel_name, 1, time_ms, time);
                sink.add_or_replace_clear_chat(Arc::new(message), time_ms);
            }
            [_, user, ..] => {
                let seconds = irc.tags.get("ban-duration");
                let mut message = timeout_message(user, seconds, time_ms, time);
                channel_name.clone_into(&mut message.channel_name);
                sink.add_or_replace_timeout(Arc::new(message), time_ms);
            }
        }
    }

    fn clear_message(&self, irc: &IrcMessage, sink: &dyn MessageSink<Img, Set>, now_ms: i64) {
        let id = irc.tags.get_or_empty("target-msg-id");
        if channel_name(irc).is_none() {
            return;
        }
        let Some(message) = sink.find_message_by_id(id) else {
            return;
        };
        message
            .flags
            .insert(MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET);
        if !self.settings.hide_deletion_actions {
            let limit = self.settings.deleted_message_length_limit;
            let line = deletion_message(&message, limit, self.host.time_of_day(now_ms));
            sink.add_message(Arc::new(line), MessageContext::Original, None);
        }
    }
}

/// The channel that a line is for (`trimChannelName`).
pub fn channel_name(irc: &IrcMessage) -> Option<&str> {
    irc.param(0)
        .strip_prefix('#')
        .filter(|name| !name.is_empty())
}
