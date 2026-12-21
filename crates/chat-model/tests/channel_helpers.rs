// SPDX-License-Identifier: MIT
//! from tests/src/ChannelHelpers.cpp
//!
//! The C++ passes the live vector and mutates it from the callbacks; here the helper gets a copy
//! of the buffer (as `Channel` and `VectorMessageSink` do) and the callbacks change a `RefCell`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::sync::Arc;

use chat_model::channel_helpers::{add_or_replace_channel_timeout, deduplicate_messages};
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_sink::{ModerationMessages, TimeoutStackStyle};

type Msg = Message<(), ()>;

fn count(messages: &[Arc<Msg>], needle: &Arc<Msg>) -> usize {
    messages.iter().filter(|m| Arc::ptr_eq(m, needle)).count()
}

// TEST(ChannelHelpers, DeduplicateMessages)
#[test]
fn channel_helpers_deduplicate_messages() {
    let whisper_without_id = Msg::new();
    whisper_without_id.flags.insert(MessageFlags::WHISPER);
    let whisper_without_id = Arc::new(whisper_without_id);

    let mut system = Msg::new();
    system.flags.insert(MessageFlags::SYSTEM);
    system.message_text = "connected".into();
    let system_message_without_id = Arc::new(system);
    let cloned_system_message_without_id = Arc::new(system_message_without_id.clone_message());

    let mut with_id = Msg::new();
    with_id.id = "message-id".into();
    let message_with_id = Arc::new(with_id);
    let cloned_message_with_id = Arc::new(message_with_id.clone_message());

    let mut messages = vec![
        Arc::clone(&whisper_without_id),
        Arc::clone(&message_with_id),
        Arc::clone(&system_message_without_id),
        Arc::clone(&whisper_without_id),
        Arc::clone(&cloned_system_message_without_id),
        Arc::clone(&cloned_message_with_id),
        Arc::clone(&system_message_without_id),
        Arc::clone(&whisper_without_id),
    ];

    deduplicate_messages(&mut messages);

    assert_eq!(messages.len(), 4);
    // The same Message object should only be kept once
    assert_eq!(count(&messages, &whisper_without_id), 1);
    assert_eq!(count(&messages, &system_message_without_id), 1);
    // Different Message objects without IDs should be kept even if they have the same content
    assert_eq!(count(&messages, &cloned_system_message_without_id), 1);
    // Different Message objects with the same ID should be deduplicated
    assert_eq!(
        count(&messages, &message_with_id) + count(&messages, &cloned_message_with_id),
        1
    );
}

/// `app.settings.timeoutStackStyle = DontStack`
struct DontStack;

impl ModerationMessages<(), ()> for DontStack {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStack
    }
    fn timeout_message(&self, _original: &Msg, _count: u32) -> Msg {
        panic!("stacking is disabled, no merged message may be built");
    }
    fn clear_chat_message(&self, _original: &Msg, _count: u32) -> Msg {
        panic!("stacking is disabled, no merged message may be built");
    }
}

// TEST(ChannelHelpers, DontStackTimeouts)
#[test]
fn channel_helpers_dont_stack_timeouts() {
    // 1984-04-20T21:37:00Z
    let time: i64 = 451_258_620_000;

    struct Case {
        name: &'static str,
        first_event_sub: bool,
        second_event_sub: bool,
    }
    let cases = [
        Case {
            name: "IRC then IRC",
            first_event_sub: false,
            second_event_sub: false,
        },
        Case {
            name: "EventSub then EventSub",
            first_event_sub: true,
            second_event_sub: true,
        },
        Case {
            name: "IRC then EventSub",
            first_event_sub: false,
            second_event_sub: true,
        },
        Case {
            name: "EventSub then IRC",
            first_event_sub: true,
            second_event_sub: false,
        },
    ];

    for case in &cases {
        let mut user = Msg::new();
        user.login_name = "user".into();
        user.timestamp_ms = time;
        let user_message = Arc::new(user);
        let messages = RefCell::new(vec![Arc::clone(&user_message)]);

        let add_timeout = |event_sub: bool| {
            let mut timeout = Msg::new();
            timeout.timeout_user = "user".into();
            timeout.timestamp_ms = time;
            timeout
                .flags
                .insert(MessageFlags::TIMEOUT | MessageFlags::MODERATION_ACTION);
            if event_sub {
                timeout.flags.insert(MessageFlags::PUB_SUB);
            }
            let timeout = Arc::new(timeout);

            let snapshot = messages.borrow().clone();
            add_or_replace_channel_timeout(
                &snapshot,
                Arc::clone(&timeout),
                time,
                &DontStack,
                |index, _old, replacement| messages.borrow_mut()[index] = replacement,
                |added| messages.borrow_mut().push(added),
                true,
            );
            timeout
        };

        let first = add_timeout(case.first_event_sub);
        let second = add_timeout(case.second_event_sub);

        // The user's messages are still disabled when stacking is disabled.
        assert!(
            user_message
                .flags
                .contains(MessageFlags::DISABLED | MessageFlags::INVALID_REPLY_TARGET),
            "{}",
            case.name
        );

        let messages = messages.borrow();
        if case.first_event_sub == case.second_event_sub {
            // IRC then IRC and EventSub then EventSub don't stack when stacking is disabled.
            assert_eq!(messages.len(), 3, "{}", case.name);
            assert!(Arc::ptr_eq(&messages[1], &first), "{}", case.name);
            assert!(Arc::ptr_eq(&messages[2], &second), "{}", case.name);
        } else {
            // The same timeout received through IRC and EventSub is deduplicated.
            // Both arrival orders keep the EventSub message.
            assert_eq!(messages.len(), 2, "{}", case.name);
            let expected = if case.first_event_sub {
                &first
            } else {
                &second
            };
            assert!(Arc::ptr_eq(&messages[1], expected), "{}", case.name);
        }
    }
}
