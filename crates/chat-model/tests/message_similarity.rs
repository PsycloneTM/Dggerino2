// SPDX-License-Identifier: MIT
//! from tests/src/MessageSimilarity.cpp
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use chat_model::message_similarity::{SimilarityConfig, set_similarity_flags};

type Msg = Message<(), ()>;

fn make_message(timestamp_ms: i64) -> Arc<Msg> {
    let mut message = Msg::new();
    message.login_name = "forsen".into();
    message.message_text = "i'm chicken".into();
    message.timestamp_ms = timestamp_ms;
    Arc::new(message)
}

// TEST(MessageSimilarity, R9KUsesMessageTimestamps)
#[test]
fn message_similarity_r9k_uses_message_timestamps() {
    let cfg = SimilarityConfig {
        enabled: true,
        hide_myself: true,
        by_same_user: true,
        max_delay_secs: 5,
        max_messages_to_check: 10,
        percentage: 0.9,
        color_disabled: false,
    };

    // 1984-04-20T23:59:58Z: far from "now", so only the messages' own timestamps can matter
    let time: i64 = 451_267_198_000;
    let previous = make_message(time);
    let history = vec![previous];

    let within_delay = make_message(time + 4_000);
    let mut flags = within_delay.flags.get();
    set_similarity_flags(&mut flags, &within_delay, &history, &cfg, "");
    assert!(flags.contains(MessageFlags::SIMILAR));

    let beyond_delay = make_message(time + 6_000);
    let mut flags = beyond_delay.flags.get();
    set_similarity_flags(&mut flags, &beyond_delay, &history, &cfg, "");
    assert!(!flags.contains(MessageFlags::SIMILAR));
}
