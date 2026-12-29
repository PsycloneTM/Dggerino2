// SPDX-License-Identifier: MIT
//! The lines of what is not chat, and predictions. The gift and the reward are as recorded on
//! 2026-12-28 with the names replaced; the rest is written after what the C++ reads.

#![allow(clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use chat_model::element::TimeOfDay;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::flags::MessageFlags;
use kick::api::{ChannelInfo, RoomModes, parse_channel, parse_emotes};
use kick::builder::{KickHost, Said};
use kick::events::event_lines;
use kick::prediction::{Prediction, State, countdown};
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

    fn site_badge(&self, file: &str, _title: &str) -> EmotePtr<()> {
        Arc::new(Emote::new(file, ()))
    }

    fn said(&self, id: &str) -> Option<Said> {
        (id == "known").then(|| Said {
            name: "Bob".to_owned(),
            text: "a".repeat(60),
        })
    }
}

fn channel() -> ChannelInfo {
    let described = r#"{"id":11,"user_id":33,"slug":"streamer","user":{"username":"Streamer"},
        "chatroom":{"id":22,"slow_mode":true,"message_interval":5,"followers_mode":false,
        "following_min_duration":0,"subscribers_mode":false,"emotes_mode":false}}"#;
    parse_channel(described).expect("channel")
}

fn lines(name: &str, data: &Value) -> Vec<String> {
    let lines = event_lines(name, data, &channel(), 0, &Host).expect("known");
    lines
        .into_iter()
        .map(|line| line.message_text.clone())
        .collect()
}

#[test]
fn unbans() {
    let by_mod = json!({"user": {"username": "Bob"}, "unbanned_by": {"username": "Mod"},
                        "permanent": true});
    assert_eq!(lines("UserUnbannedEvent", &by_mod), ["Mod unbanned Bob."]);
    let alone = json!({"user": {"username": "Bob"}, "permanent": false});
    assert_eq!(lines("UserUnbannedEvent", &alone), ["Bob was untimed out."]);
}

#[test]
fn subscriptions_and_gifts() {
    let sub = json!({"username": "Bob", "months": 3, "custom_message": "hi [emote:1:wow]"});
    assert_eq!(
        lines("SubscriptionEvent", &sub),
        ["hi wow", "Bob subscribed for 3 months."]
    );
    let gifted = |names: &[&str]| {
        let data = json!({"gifter_username": "Ann", "gifted_usernames": names, "gifter_total": 7});
        lines("GiftedSubscriptionsEvent", &data).concat()
    };
    assert_eq!(gifted(&[]), "");
    assert_eq!(
        gifted(&["a"]),
        "Ann gifted 1 subscription to a. They gifted 7 subs in total."
    );
    assert_eq!(
        gifted(&["a", "b"]),
        "Ann gifted 2 subscriptions to a and b. They gifted 7 subs in total."
    );
    assert_eq!(
        gifted(&["a", "b", "c"]),
        "Ann gifted 3 subscriptions to a, b, and c. They gifted 7 subs in total."
    );
    let kicks = json!({"message": "", "sender": {"id": 1, "username": "Bob"},
                       "gift": {"gift_id": "hype", "name": "Hype", "amount": 1000}});
    assert_eq!(
        lines("KicksGifted", &kicks),
        ["Bob gifted Hype (1,000 Kicks)"]
    );
}

#[test]
fn rewards_hosts_pins_and_deletions() {
    let mut reward = json!({"reward_title": "Hydrate", "username": "Bob", "user_input": ""});
    assert_eq!(
        lines("RewardRedeemedEvent", &reward),
        ["Bob redeemed Hydrate"]
    );
    reward["user_input"] = "now".into();
    let line = event_lines("RewardRedeemedEvent", &reward, &channel(), 0, &Host).expect("known");
    assert_eq!(line[0].message_text, "Redeemed Hydrate");
    assert_eq!(line[0].search_text, "Redeemed Hydrate Bob: now");
    assert!(
        line[0]
            .flags
            .contains(MessageFlags::REDEEMED_CHANNEL_POINT_REWARD)
    );

    let host = json!({"host_username": "Ann", "number_viewers": 1});
    assert_eq!(
        lines("StreamHostEvent", &host),
        ["Ann hosted the stream with 1 viewer."]
    );
    let pin = json!({"pinnedBy": {"username": "Mod"}, "message": {"id": "x", "content": "rules"}});
    assert_eq!(
        lines("PinnedMessageCreatedEvent", &pin),
        ["Mod pinned rules"]
    );
    let deleted = |id: &str| lines("MessageDeletedEvent", &json!({"message": {"id": id}}));
    assert!(deleted("unknown").is_empty());
    assert_eq!(
        deleted("known"),
        [format!(
            "A message from Bob was deleted: {}…",
            "a".repeat(50)
        )]
    );
    assert!(event_lines("GiftsLeaderboardUpdated", &pin, &channel(), 0, &Host).is_none());
}

#[test]
fn changed_modes_only() {
    let same = json!({"slow_mode": {"enabled": true, "message_interval": 5}});
    assert_eq!(RoomModes::from_event(&same), channel().modes);
    assert!(lines("ChatroomUpdatedEvent", &same).is_empty());
    let other = json!({"slow_mode": {"enabled": true, "message_interval": 10},
                       "followers_mode": {"enabled": true, "min_duration": 60},
                       "emotes_mode": {"enabled": true}});
    assert_eq!(
        lines("ChatroomUpdatedEvent", &other),
        [
            "Emote-only mode has been enabled.",
            "Slow mode (10s) has been enabled.",
            "Followers-only mode (1h) has been enabled.",
        ]
    );
    assert_eq!(
        lines("ChatroomUpdatedEvent", &json!({})),
        ["Slow mode has been disabled."]
    );
}

#[test]
fn predictions() {
    let mut data = json!({"prediction": {
    "id": "p", "title": "Win?", "state": "ACTIVE", "duration": 60,
    "created_at": "1970-01-01T00:01:00.5Z", "updated_at": "1970-01-01T00:05:00Z",
    "locked_at": null, "winning_outcome_id": null,
    "outcomes": [
        {"id": "y", "title": "Yes", "total_vote_amount": 300, "vote_count": 2, "return_rate": 1.5},
        {"id": "n", "title": "No", "total_vote_amount": 100, "vote_count": 1, "return_rate": 3.0},
    ]}});
    let running = Prediction::from_event(&data).expect("prediction");
    let points = running.points();
    assert_eq!(running.heading(), "Prediction");
    assert_eq!(running.outcomes[0].summary(points), "75% · 2 voters · 1.5x");
    assert_eq!(running.outcomes[1].summary(points), "25% · 1 voter · 3x");
    let ends = running.voting_ends_ms.expect("an end");
    assert_eq!(running.expires_ms(), Some(ends + 15 * 60_000));

    data["prediction"]["state"] = "RESOLVED".into();
    data["prediction"]["winning_outcome_id"] = "n".into();
    let over = Prediction::from_event(&data).expect("prediction");
    assert_eq!(over.state, State::Resolved);
    assert_eq!(over.heading(), "Prediction · No won");
    assert_eq!(over.expires_ms(), Some(330_000));

    data["prediction"]["outcomes"] = json!([]);
    assert_eq!(Prediction::from_event(&data), None);
    assert_eq!(countdown(61_001), "01:02");
    assert_eq!(countdown(3_600_000), "1:00:00");
}

#[test]
fn emotes_for_everybody() {
    let list = r#"[{"name":"Global","id":"Global","emotes":[
        {"id":1,"name":"wow","subscribers_only":false},
        {"id":2,"name":"mine","subscribers_only":true}]},
        {"id":5,"user_id":9,"emotes":[{"id":3,"name":"theirs","subscribers_only":false}]}]"#;
    assert_eq!(
        parse_emotes(list),
        Some(vec![("1".to_owned(), "wow".to_owned())])
    );
}
