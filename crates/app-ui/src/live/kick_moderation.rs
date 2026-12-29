// SPDX-License-Identifier: MIT
//! What a moderator's action does to a Kick chat (`KickChatServer::onUserBanned` and the rest).

use std::sync::Arc;

use chat_model::channel_helpers::{add_or_replace_channel_clear, add_or_replace_channel_timeout};
use chat_model::color::MessageColor;
use chat_model::element::MessageElement;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::font_style::FontStyle;
use chat_model::message::Message;
use chat_model::message_sink::{ModerationMessages, TimeoutStackStyle};
use chat_util::format_time::format_time_secs;
use gpui::Context;

use super::{ChannelMessages, ChatMessage, ChatWindow, Messages, local_time, panes::Source};
use chat_images::{ImagePtr, ImageSet};

/// How long the signed-in user has to wait before writing, and what says so
/// (`KickChannel::setSendWait`).
#[derive(Default)]
pub(super) struct SendWait {
    until_ms: Option<i64>,
    shown: String,
}

impl SendWait {
    pub(super) fn set(&mut self, until_ms: Option<i64>, now_ms: i64) {
        self.until_ms = until_ms;
        self.tick(now_ms);
    }

    /// Moves the countdown on. Whether it reads differently now.
    pub(super) fn tick(&mut self, now_ms: i64) -> bool {
        let seconds = self.until_ms.map_or(0, |until| (until - now_ms) / 1000);
        let shown = if seconds > 0 {
            format_time_secs(seconds, 2)
        } else {
            self.until_ms = None;
            String::new()
        };
        let changed = shown != self.shown;
        self.shown = shown;
        changed
    }

    pub(super) fn shown(&self) -> Option<&str> {
        Some(self.shown.as_str()).filter(|shown| !shown.is_empty())
    }
}

/// A repeated action says how often it happened.
struct Stacking;

impl ModerationMessages<ImagePtr, ImageSet> for Stacking {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStackBeyondUserMessage
    }

    fn timeout_message(
        &self,
        original: &Message<ImagePtr, ImageSet>,
        count: u32,
    ) -> Message<ImagePtr, ImageSet> {
        times(original, count)
    }

    fn clear_chat_message(
        &self,
        original: &Message<ImagePtr, ImageSet>,
        count: u32,
    ) -> Message<ImagePtr, ImageSet> {
        times(original, count)
    }
}

fn times(original: &Message<ImagePtr, ImageSet>, count: u32) -> Message<ImagePtr, ImageSet> {
    let mut message = original.clone_message();
    let text = format!("({count} times)");
    message.elements.push(MessageElement::text(
        &text,
        MessageElementFlags::TEXT,
        MessageColor::System,
        FontStyle::ChatMedium,
    ));
    message.message_text = format!("{} {text}", original.message_text);
    message.search_text.clone_from(&message.message_text);
    message.count = count;
    message
}

/// The line that says the chat was cleared.
pub(super) fn clear_message(now_ms: i64) -> ChatMessage {
    let mut message: Message<ImagePtr, ImageSet> =
        Messages.system_message("Chat has been cleared by a moderator.");
    message.elements.insert(
        0,
        MessageElement::timestamp(local_time(now_ms), MessageElementFlags::empty()),
    );
    message.timestamp_ms = now_ms;
    message.flags.insert(
        MessageFlags::SYSTEM
            | MessageFlags::DO_NOT_TRIGGER_NOTIFICATION
            | MessageFlags::CLEAR_CHAT
            | MessageFlags::MODERATION_ACTION,
    );
    Arc::new(message)
}

impl ChatWindow {
    /// Adds a timeout or a clear-chat line to `slug`, or counts it on the one already there.
    pub(super) fn kick_merge(
        &mut self,
        slug: &str,
        message: ChatMessage,
        now_ms: i64,
        cx: &mut Context<Self>,
    ) {
        let Some(backlog) = self.kick.backlog(slug) else {
            return;
        };
        let lines: Vec<ChatMessage> = backlog.iter().cloned().collect();
        let (mut replaced, mut added) = (None, None);
        let replace = |index, old: &ChatMessage, new| replaced = Some((index, old.clone(), new));
        let add = |line| added = Some(line);
        if message.flags.get().contains(MessageFlags::CLEAR_CHAT) {
            add_or_replace_channel_clear(&lines, message, now_ms, &Stacking, replace, add);
        } else {
            add_or_replace_channel_timeout(&lines, message, now_ms, &Stacking, replace, add, true);
        }
        if let Some((index, old, new)) = replaced {
            self.kick.set_line(slug, index, Arc::clone(&new));
            self.replace_message(&Source::kick(slug), &old, new, cx);
        }
        if let Some(line) = added {
            self.kick_line(slug, line, cx);
        }
        // lines may have been greyed out
        for view in self.chat_views() {
            view.update(cx, |view, cx| view.relayout(cx));
        }
    }
}
