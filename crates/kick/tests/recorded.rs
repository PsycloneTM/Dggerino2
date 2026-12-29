// SPDX-License-Identifier: MIT
//! Frames recorded from Kick's chat socket on 2026-12-28, with names and ids replaced. C++ has no
//! Kick tests.

#![allow(clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::emote::{Emote, EmotePtr};
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use kick::api::parse_channel;
use kick::builder::{KickHost, ban_message, chat_message};
use kick::socket::{Frame, Source, parse};
use serde_json::{Value, json};

struct Host;

impl KickHost<(), ()> for Host {
    fn time_of_day(&self, _timestamp_ms: i64) -> TimeOfDay {
        TimeOfDay {
            hour: 2,
            minute: 5,
            second: 38,
        }
    }

    fn emote(&self, id: &str, name: &str) -> EmotePtr<()> {
        Arc::new(Emote::new(format!("{id}:{name}"), ()))
    }

    fn badge(&self, url: &str, _title: &str) -> EmotePtr<()> {
        Arc::new(Emote::new(url, ()))
    }

    fn site_badge(&self, file: &str, title: &str) -> EmotePtr<()> {
        Arc::new(Emote::new(format!("{file}/{title}"), ()))
    }
}

const MESSAGE: &str = r##"{"event":"App\\Events\\ChatMessageEvent","data":"{\"id\":\"5dbee9b9-0000\",\"chatroom_id\":22,\"content\":\"hi [emote:37226:KEKW]\",\"type\":\"message\",\"created_at\":\"2026-12-29T02:05:38+00:00\",\"sender\":{\"id\":7,\"username\":\"Some_User\",\"slug\":\"some-user\",\"identity\":{\"color\":\"#FF9D00\",\"badges\":[{\"type\":\"subscriber\",\"text\":\"Subscriber\",\"count\":3,\"sort_order\":9}],\"badges_v2\":[{\"name\":\"level\",\"badge_type\":\"global\",\"image_url\":\"https://example.test/level.png\",\"selected\":true}]}},\"metadata\":{\"message_ref\":\"1\"}}","channel":"chatrooms.22.v2"}"##;

const REPLY: &str = r##"{"event":"App\\Events\\ChatMessageEvent","data":"{\"id\":\"4e0e928a-0000\",\"chatroom_id\":22,\"content\":\"yes\",\"type\":\"reply\",\"created_at\":\"2026-12-29T02:05:40+00:00\",\"sender\":{\"id\":8,\"username\":\"Other\",\"identity\":{\"color\":\"#E5FFAB\",\"badges\":[],\"badges_v2\":[]}},\"metadata\":{\"original_sender\":{\"id\":7,\"username\":\"Some_User\"},\"original_message\":{\"id\":\"28fda7f3-0000\",\"content\":\"look [emote:1:wow]\"}}}","channel":"chatrooms.22.v2"}"##;

const BAN: &str = r#"{"event":"App\\Events\\UserBannedEvent","data":"{\"id\":\"cf9fc9db-0000\",\"user\":{\"id\":9,\"username\":\"Spammer\",\"slug\":\"spammer\"},\"banned_by\":{\"id\":0,\"username\":\"Mod\",\"slug\":\"mod\"},\"permanent\":true}","channel":"chatrooms.22.v2"}"#;

const CHANNEL: &str = r#"{"id":11,"user_id":33,"slug":"streamer","user":{"username":"Streamer"},
    "chatroom":{"id":22},"subscriber_badges":[
    {"months":6,"badge_image":{"src":"https://example.test/6.png"}},
    {"months":1,"badge_image":{"src":"https://example.test/1.png"}}]}"#;

fn data(frame: &str, expected: &str) -> Value {
    let Frame::Event { source, name, data } = parse(frame) else {
        panic!("not an event: {frame}");
    };
    assert_eq!((source, name.as_str()), (Source::Chatroom(22), expected));
    data
}

fn shown(message: &Message<(), ()>) -> Vec<String> {
    message
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Text(text) => Some(text.words.join(" ")),
            ElementKind::Emote { emote, .. } | ElementKind::Badge { emote, .. } => {
                Some(emote.name.as_str().to_owned())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_chat_message() {
    let channel = parse_channel(CHANNEL).expect("channel");
    let message = chat_message(&data(MESSAGE, "ChatMessageEvent"), &channel, &Host).expect("line");
    assert_eq!(message.message_text, "hi KEKW");
    assert_eq!(message.search_text, "some_user Some_User: hi KEKW");
    assert_eq!(message.user_id, "7");
    assert_eq!(message.timestamp_ms, 1_798_509_938_000);
    assert_eq!(
        shown(&message),
        [
            "#streamer",
            "https://example.test/level.png",
            "https://example.test/1.png",
            "Some_User:",
            "hi",
            "37226:KEKW",
        ]
    );
}

#[test]
fn a_reply_quotes_what_it_answers() {
    let channel = parse_channel(CHANNEL).expect("channel");
    let message = chat_message(&data(REPLY, "ChatMessageEvent"), &channel, &Host).expect("line");
    assert!(message.flags.contains(MessageFlags::REPLY_MESSAGE));
    assert_eq!(message.message_text, "yes");
    let shown = shown(&message);
    assert_eq!(shown[..2], ["Replying to", "@Some_User:"]);
}

#[test]
fn the_sites_badges_in_their_order() {
    let channel = parse_channel(CHANNEL).expect("channel");
    let mut said = data(MESSAGE, "ChatMessageEvent");
    said["sender"]["identity"]["badges"] = json!([
        {"type": "sub_gifter", "text": "Sub Gifter", "count": 7, "sort_order": 3},
        {"type": "unknown", "text": "New", "sort_order": 2},
        {"type": "moderator", "text": "Moderator", "sort_order": 1},
    ]);
    let message = chat_message(&said, &channel, &Host).expect("line");
    assert_eq!(
        shown(&message)[1..4],
        [
            "https://example.test/level.png",
            "moderator/Moderator",
            "gift-5/Gifted 7 subs",
        ]
    );
}

#[test]
fn a_stream_that_is_on() {
    let described = |live: bool| {
        format!(
            r#"{{"id":11,"user_id":33,"slug":"streamer","user":{{"username":"Streamer"}},
            "chatroom":{{"id":22}},"livestream":{{"is_live":{live},"session_title":"Title",
            "viewer_count":12,"start_time":"2026-12-29 02:05:38",
            "categories":[{{"name":"Chess"}}]}}}}"#
        )
    };
    let channel = parse_channel(&described(true)).expect("channel");
    let stream = channel.stream.expect("live");
    assert_eq!(
        (stream.title.as_str(), stream.category.as_str()),
        ("Title", "Chess")
    );
    assert_eq!(
        (stream.viewers, stream.started_at_ms),
        (12, Some(1_798_509_938_000))
    );
    assert_eq!(
        parse_channel(&described(false)).expect("channel").stream,
        None
    );
}

#[test]
fn bans_and_timeouts() {
    let ban = ban_message(&data(BAN, "UserBannedEvent"), 0, &Host).expect("line");
    assert_eq!(ban.message_text, "Mod permanently banned Spammer.");
    assert_eq!(ban.timeout_user, "spammer");

    let timeout = json!({"user": {"username": "Spammer"}, "permanent": false, "duration": 10});
    let timeout = ban_message(&timeout, 0, &Host).expect("line");
    assert_eq!(timeout.message_text, "Spammer has been timed out for 10m.");
}

#[test]
fn other_frames() {
    let established = r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"1.2\",\"activity_timeout\":120}"}"#;
    assert_eq!(
        parse(established),
        Frame::Established {
            activity_timeout_secs: Some(120)
        }
    );
    let joined = r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"chatrooms.22.v2"}"#;
    assert_eq!(parse(joined), Frame::Joined { chatroom_id: 22 });
    assert_eq!(parse("not json"), Frame::Other);
}

#[test]
fn channel_lookup() {
    let channel = parse_channel(CHANNEL).expect("channel");
    assert_eq!((channel.channel_id, channel.chatroom_id), (11, 22));
    assert_eq!(channel.subscriber_badge(0), None);
    assert_eq!(
        channel.subscriber_badge(7).map(|badge| badge.months),
        Some(6)
    );
}
