// SPDX-License-Identifier: MIT
//! Requests to a local server that stands in for Twitch.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use chat_net::NetworkClient;
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use twitch_helix::{AnnouncementColor, ErrorKind, Helix, HelixError, SendMessage};

/// Gives these answers, one after another, and returns the requests that it got.
async fn server(answers: Vec<(u16, Value)>) -> (Helix, JoinHandle<Vec<Request>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}/", listener.local_addr().unwrap());
    let helix = Helix::new(NetworkClient::new_without_proxy().unwrap()).with_base_url(&base_url);
    helix.update("client", "token");
    let requests = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (status, body) in answers {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut received = Vec::new();
            let request = loop {
                assert_ne!(stream.read_buf(&mut received).await.unwrap(), 0);
                if let Some(request) = Request::read(&received) {
                    break request;
                }
            };
            requests.push(request);
            let body = if body.is_null() {
                String::new()
            } else {
                body.to_string()
            };
            let length = body.len();
            let answer = format!(
                "HTTP/1.1 {status} X\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
        requests
    });
    (helix, requests)
}

#[derive(Debug)]
struct Request {
    /// Such as `GET /users`.
    line: String,
    head: String,
    body: Value,
}

impl Request {
    /// `None` until it is complete.
    fn read(received: &[u8]) -> Option<Self> {
        let text = std::str::from_utf8(received).ok()?;
        let (head, body) = text.split_once("\r\n\r\n")?;
        let head = head.to_lowercase();
        let length = head.split("content-length: ").nth(1);
        let length = length.map_or(0, |rest| rest.lines().next().unwrap().parse().unwrap());
        (body.len() >= length).then(|| Self {
            line: text.split(" HTTP/").next().unwrap().to_owned(),
            head,
            body: serde_json::from_str(body).unwrap_or_default(),
        })
    }
}

fn error(kind: ErrorKind, message: &str, status: u16) -> HelixError {
    HelixError {
        kind,
        message: message.into(),
        status: Some(status),
    }
}

#[tokio::test]
async fn sends_the_login_and_reads_users() {
    let (helix, requests) = server(vec![
        (
            200,
            json!({"data": [{"id": "11148817", "login": "pajlada"}]}),
        ),
        (200, json!({"data": []})),
        (200, json!({"unexpected": true})),
    ])
    .await;
    let users = helix.fetch_users(&["1", "2"], &["a b"]).await.unwrap();
    assert_eq!(users[0].login, "pajlada");
    assert!(helix.get_user_by_name("nobody").await.is_err());
    assert!(helix.fetch_users(&["1"], &[]).await.is_err());

    let requests = requests.await.unwrap();
    assert_eq!(requests[0].line, "GET /users?id=1&id=2&login=a+b");
    assert!(requests[0].head.contains("client-id: client"));
    assert!(requests[0].head.contains("authorization: bearer token"));
}

#[tokio::test]
async fn expired_login() {
    let (helix, requests) = server(vec![
        (401, json!({"message": "Invalid OAuth token"})),
        (401, json!({"message": "invalid access token"})),
    ])
    .await;
    let streams = helix.get_stream_by_name("forsen").await.unwrap_err();
    assert_eq!(streams.status, Some(401));
    assert_eq!(helix.validate_token().await.unwrap_err().status, Some(401));
    let requests = requests.await.unwrap();
    assert!(requests[1].head.contains("authorization: oauth token"));
}

#[tokio::test]
async fn pages() {
    let (helix, requests) = server(vec![
        (
            200,
            json!({"data": [{"user_id": "1"}], "pagination": {"cursor": "x"}}),
        ),
        (200, json!({"data": [{"user_id": "2"}], "pagination": {}})),
        (
            200,
            json!({
                "data": [{"user_login": "a"}, {"user_login": "b"}],
                "total": 9, "pagination": {"cursor": "y"},
            }),
        ),
    ])
    .await;
    let mut blocks = Vec::new();
    let load = helix.load_blocks("7", |page| blocks.extend(page));
    load.await.unwrap();
    let ids: Vec<_> = blocks.iter().map(|block| block.user_id.as_str()).collect();
    assert_eq!(ids, ["1", "2"]);
    let chatters = helix.get_chatters("7", "8", 2).await.unwrap();
    assert_eq!((chatters.logins.len(), chatters.total), (2, 9));

    let lines: Vec<_> = requests.await.unwrap();
    let lines: Vec<_> = lines.iter().map(|request| request.line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "GET /users/blocks?broadcaster_id=7&first=100",
            "GET /users/blocks?broadcaster_id=7&first=100&after=x",
            "GET /chat/chatters?broadcaster_id=7&moderator_id=8&first=1000",
        ]
    );
}

#[tokio::test]
async fn bodies() {
    let (helix, requests) = server(vec![
        (200, json!({})),
        (204, Value::Null),
        (
            200,
            json!({"data": [{"slow_mode": true, "slow_mode_wait_time": 5}]}),
        ),
        (200, json!({"data": [{"message_id": "m", "is_sent": true}]})),
        (204, Value::Null),
        (202, json!({"data": [{"id": "s"}], "total_cost": 3})),
    ])
    .await;
    helix
        .ban_user("1", "2", "3", Some(60), "spam")
        .await
        .unwrap();
    helix
        .send_chat_announcement("1", "2", "hi", AnnouncementColor::Primary)
        .await
        .unwrap();
    let settings = helix.update_slow_mode("1", "2", Some(5)).await.unwrap();
    assert_eq!(settings.slow_mode_wait_time, Some(5));
    let message = SendMessage {
        broadcaster_id: "1".into(),
        sender_id: "2".into(),
        message: "hi".into(),
        ..SendMessage::default()
    };
    let sent = helix.send_chat_message(&message).await.unwrap();
    assert!(sent.is_sent && sent.drop_reason.is_none());
    let duration = Some(Duration::from_secs(30));
    helix
        .pin_chat_message("1", "2", "m", duration)
        .await
        .unwrap();
    let condition = [("broadcaster_user_id", "1")];
    let created = helix
        .create_eventsub_subscription("channel.ban", "1", &condition, "session")
        .await
        .unwrap();
    assert_eq!((created.id.as_str(), created.total_cost), ("s", 3));

    let requests = requests.await.unwrap();
    let query = "?broadcaster_id=1&moderator_id=2";
    let expected = [
        (
            format!("POST /moderation/bans{query}"),
            json!({"data": {"reason": "spam", "user_id": "3", "duration": 60}}),
        ),
        (
            format!("POST /chat/announcements{query}"),
            json!({"message": "hi", "color": "primary"}),
        ),
        (
            format!("PATCH /chat/settings{query}"),
            json!({"slow_mode": true, "slow_mode_wait_time": 5}),
        ),
        (
            "POST /chat/messages".into(),
            json!({"broadcaster_id": "1", "sender_id": "2", "message": "hi"}),
        ),
        (
            "PUT /chat/pins".into(),
            json!({
                "broadcaster_id": "1", "moderator_id": "2",
                "message_id": "m", "duration_seconds": 30,
            }),
        ),
        (
            "POST /eventsub/subscriptions".into(),
            json!({
                "type": "channel.ban", "version": "1",
                "condition": {"broadcaster_user_id": "1"},
                "transport": {"method": "websocket", "session_id": "session"},
            }),
        ),
    ];
    for (request, (line, body)) in requests.iter().zip(expected) {
        assert_eq!((&request.line, &request.body), (&line, &body));
    }
}

#[tokio::test]
async fn error_kinds() {
    let banned = "The user specified in the user_id field is already banned.";
    let (helix, _requests) = server(vec![
        (400, json!({"message": banned})),
        (401, json!({"message": "missing scope: x"})),
        (
            401,
            json!({"message": "The ID in broadcaster_id must match the user ID in the token"}),
        ),
        (500, Value::Null),
        (418, json!({"message": "teapot"})),
        (503, Value::Null),
        (401, json!({"message": "Missing scope: user:read:emotes"})),
        (403, json!({"message": "nope"})),
    ])
    .await;
    let ban = async || helix.ban_user("1", "2", "3", None, "").await.unwrap_err();
    assert_eq!(ban().await, error(ErrorKind::TargetBanned, banned, 400));
    let scope = error(ErrorKind::UserMissingScope, "missing scope: x", 401);
    assert_eq!(ban().await, scope);
    let vip = helix.add_channel_vip("1", "2").await.unwrap_err();
    assert_eq!(vip.kind, ErrorKind::UserNotAuthorized);
    let shoutout = helix.send_shoutout("1", "2", "3").await.unwrap_err();
    let broken = "Twitch internal server error";
    assert_eq!(shoutout, error(ErrorKind::Unknown, broken, 500));
    let subscription = helix.create_eventsub_subscription("a", "1", &[], "s").await;
    let expected = error(ErrorKind::Forwarded, "teapot", 418);
    assert_eq!(subscription.unwrap_err(), expected);
    let unsubscribed = helix.delete_eventsub_subscription("a").await;
    assert_eq!(unsubscribed.unwrap_err().message, broken);
    let emotes = helix.get_user_emotes("1", "", |_, _| {}).await;
    let message = "Missing required scope. Re-login with your account and try again.";
    assert_eq!(emotes.unwrap_err().message, message);
    let shield = helix.update_shield_mode("1", "2", true).await.unwrap_err();
    assert_eq!(shield, error(ErrorKind::Unknown, "nope", 403));
}

#[tokio::test]
async fn no_answer() {
    let (helix, requests) = server(vec![]).await;
    requests.await.unwrap();
    let error = helix.cancel_raid("1").await.unwrap_err();
    assert_eq!((error.kind, error.status), (ErrorKind::Unknown, None));
    assert!(!error.message.is_empty());
}

#[tokio::test]
async fn nothing_to_change() {
    let (helix, requests) = server(vec![]).await;
    requests.await.unwrap();
    helix.update_channel("1", "", "", "").await.unwrap();
}
