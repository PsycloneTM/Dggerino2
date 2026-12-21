// SPDX-License-Identifier: MIT
//! Message buffer helpers (port of `util/ChannelHelpers.hpp`).

use std::sync::Arc;

use crate::flags::MessageFlags;
use crate::message::Message;
use crate::message_sink::{ModerationMessages, TimeoutStackStyle};

/// How far back (in messages) a timeout or clear is merged.
const MERGE_WINDOW: usize = 20;
/// How far back (in milliseconds) a timeout or clear is merged.
const MERGE_MILLIS: i64 = 5000;

fn has_id<Img, Set>(message: &Arc<Message<Img, Set>>) -> bool {
    // The C++ tests `id != nullptr`; Rust strings have no null state, so empty means "no id".
    !message.id.is_empty()
}

/// Removes duplicate messages by pointer equality or id. Does not preserve order.
pub fn deduplicate_messages<Img, Set>(messages: &mut Vec<Arc<Message<Img, Set>>>) {
    messages.sort_by(|a, b| {
        let (a_has, b_has) = (has_id(a), has_id(b));
        if a_has != b_has {
            // messages with an id first
            return b_has.cmp(&a_has);
        }
        if a_has {
            // ids descending
            return b.id.cmp(&a.id);
        }
        (Arc::as_ptr(a) as usize).cmp(&(Arc::as_ptr(b) as usize))
    });
    messages.dedup_by(|a, b| {
        // a message can appear in several splits and may not have an id, so check the pointer
        Arc::ptr_eq(a, b) || (has_id(a) && has_id(b) && a.id == b.id)
    });
}

/// Adds a timeout, or replaces a previous one from the last 20 messages and last 5 seconds.
///
/// - `replace_message(index, to_replace, replacement)` replaces `buffer[index]`.
/// - `add_message(message)` adds the message.
/// - `disable_user_messages` also disables all messages of the timed-out user.
///
/// Uses each message's *parse* time, as the C++ does, so it works for live messages and not for
/// historic ones.
pub fn add_or_replace_channel_timeout<Img, Set>(
    buffer: &[Arc<Message<Img, Set>>],
    message: Arc<Message<Img, Set>>,
    now_ms: i64,
    moderation: &dyn ModerationMessages<Img, Set>,
    mut replace_message: impl FnMut(usize, &Arc<Message<Img, Set>>, Arc<Message<Img, Set>>),
    mut add_message: impl FnMut(Arc<Message<Img, Set>>),
    disable_user_messages: bool,
) {
    let end = buffer.len().saturating_sub(MERGE_WINDOW);
    let mut should_add_message = true;
    let minimum_time = now_ms - MERGE_MILLIS;
    let stack_style = moderation.timeout_stack_style();

    for i in (end..buffer.len()).rev() {
        let s = &buffer[i];
        if s.timestamp_ms < minimum_time {
            break;
        }
        if s.flags.contains(MessageFlags::UNTIMEOUT) && s.timeout_user == message.timeout_user {
            break;
        }
        if stack_style == TimeoutStackStyle::DontStackBeyondUserMessage
            && s.login_name == message.timeout_user
            && !s
                .flags
                .intersects(MessageFlags::DISABLED | MessageFlags::MODERATION_ACTION)
        {
            break;
        }

        let new_is_shared = message.flags.contains(MessageFlags::SHARED_MESSAGE);
        let old_is_shared = s.flags.contains(MessageFlags::SHARED_MESSAGE);
        if new_is_shared != old_is_shared
            || (new_is_shared && message.channel_name != s.channel_name)
        {
            continue;
        }

        if s.flags.contains(MessageFlags::TIMEOUT) && s.timeout_user == message.timeout_user {
            let new_pubsub = message.flags.contains(MessageFlags::PUB_SUB);
            let old_pubsub = s.flags.contains(MessageFlags::PUB_SUB);
            if new_pubsub && !old_pubsub {
                replace_message(i, s, Arc::clone(&message));
                should_add_message = false;
                break;
            }
            if !new_pubsub && old_pubsub {
                should_add_message = false;
                break;
            }
            if stack_style == TimeoutStackStyle::DontStack {
                // Break here rather than at the start so that deduplication can run first.
                break;
            }

            let count = s.count + 1;
            let mut replacement = moderation.timeout_message(&message, count);
            replacement.timeout_user.clone_from(&message.timeout_user);
            replacement.channel_name.clone_from(&message.channel_name);
            replacement.count = count;
            replacement.flags.set(message.flags.get());
            replace_message(i, s, Arc::new(replacement));
            should_add_message = false;
            break;
        }
    }

    if disable_user_messages {
        for s in buffer {
            if s.login_name == message.timeout_user
                && !s
                    .flags
                    .intersects(MessageFlags::MODERATION_ACTION | MessageFlags::WHISPER)
            {
                s.flags
                    .insert(MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET);
            }
        }
    }

    if should_add_message {
        add_message(message);
    }
}

/// Adds a clear-chat message, or replaces a previous one from the last 20 messages and last
/// 5 seconds. Arguments as in [`add_or_replace_channel_timeout`].
pub fn add_or_replace_channel_clear<Img, Set>(
    buffer: &[Arc<Message<Img, Set>>],
    message: Arc<Message<Img, Set>>,
    now_ms: i64,
    moderation: &dyn ModerationMessages<Img, Set>,
    mut replace_message: impl FnMut(usize, &Arc<Message<Img, Set>>, Arc<Message<Img, Set>>),
    mut add_message: impl FnMut(Arc<Message<Img, Set>>),
) {
    let end = buffer.len().saturating_sub(MERGE_WINDOW);
    let minimum_time = now_ms - MERGE_MILLIS;
    let stack_style = moderation.timeout_stack_style();

    if stack_style == TimeoutStackStyle::DontStack {
        add_message(message);
        return;
    }

    for i in (end..buffer.len()).rev() {
        let s = &buffer[i];
        if s.timestamp_ms < minimum_time {
            break;
        }
        let is_clear_chat = s.flags.contains(MessageFlags::CLEAR_CHAT);
        if stack_style == TimeoutStackStyle::DontStackBeyondUserMessage && !is_clear_chat {
            break;
        }
        if !is_clear_chat
            || message.flags.contains(MessageFlags::PUB_SUB)
                != s.flags.contains(MessageFlags::PUB_SUB)
        {
            continue;
        }
        if stack_style == TimeoutStackStyle::DontStackBeyondUserMessage
            && s.flags.contains(MessageFlags::PUB_SUB)
            && s.timeout_user != message.timeout_user
        {
            break;
        }

        let count = s.count + 1;
        let replacement = moderation.clear_chat_message(&message, count);
        replacement.flags.set(message.flags.get());
        replace_message(i, s, Arc::new(replacement));
        return;
    }

    add_message(message);
}
