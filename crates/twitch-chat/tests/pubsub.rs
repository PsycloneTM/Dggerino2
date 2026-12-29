// SPDX-License-Identifier: MIT
//! PubSub against a local server. Ported from `tests/src/TwitchPubSubClient.cpp`.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use chat_net::WebSocketPool;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use twitch_chat::pubsub::{PubSub, PubSubEvent};

const PING: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, PartialEq)]
enum Server {
    Normal,
    IgnoresPings,
    ClosesFirst,
}

type Seen = mpsc::UnboundedReceiver<(usize, Value)>;

/// Sends the connection's number and what the client said.
async fn serve(server: Server, events: Vec<Value>) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    let (sender, seen) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        for connection in 0..=usize::MAX {
            let (stream, _) = listener.accept().await.unwrap();
            let (sender, events) = (sender.clone(), events.clone());
            tokio::spawn(async move {
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                while let Some(Ok(Message::Text(text))) = socket.next().await {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    let mut answers = Vec::new();
                    if message["type"] == "LISTEN" {
                        let nonce = &message["nonce"];
                        answers.push(json!({"type": "RESPONSE", "error": "", "nonce": nonce}));
                        answers.extend(events.clone());
                    } else if server != Server::IgnoresPings {
                        answers.push(json!({"type": "PONG"}));
                    }
                    let is_ping = message["type"] == "PING";
                    let _ = sender.send((connection, message));
                    if server == Server::ClosesFirst && connection == 0 && is_ping {
                        return;
                    }
                    for answer in answers {
                        let _ = socket.send(Message::text(answer.to_string())).await;
                    }
                }
            });
        }
    });
    (url, seen)
}

async fn next(seen: &mut Seen) -> (usize, Value) {
    let next = timeout(Duration::from_secs(5), seen.recv()).await;
    next.unwrap().unwrap()
}

/// The next topic that is listened to, and its connection.
async fn next_topic(seen: &mut Seen) -> (usize, String) {
    loop {
        let (connection, message) = next(seen).await;
        if message["type"] == "LISTEN" {
            let topic = message["data"]["topics"][0].as_str().unwrap();
            return (connection, topic.to_owned());
        }
    }
}

fn pub_sub(url: &str) -> (PubSub, mpsc::UnboundedReceiver<PubSubEvent>) {
    let (sender, events) = mpsc::unbounded_channel();
    let pool = WebSocketPool::new("pubsub").without_proxy();
    let pub_sub = PubSub::new(pool, url, PING, &Handle::current(), move |event| {
        let _ = sender.send(event);
    });
    (pub_sub.unwrap(), events)
}

#[tokio::test]
async fn stays_connected_while_pings_are_answered() {
    let event = |topic: &str, message: Value| json!({"type": "MESSAGE", "data": {"topic": topic, "message": message.to_string()}});
    let redemption = json!({"id": "r1", "channel_id": "1"});
    let events = vec![
        event(
            "community-points-channel-v1.1",
            json!({"type": "reward-redeemed", "data": {"redemption": redemption}}),
        ),
        event(
            "community-points-channel-v1.1",
            json!({"type": "something-else"}),
        ),
        event("pinned-chat-updates-v1.1", json!({"type": "pin-message"})),
        event("pinned-chat-updates-v1.1", json!({"type": "unpin-message"})),
    ];
    let (url, mut seen) = serve(Server::Normal, events).await;
    let (pub_sub, mut got) = pub_sub(&url);
    assert_eq!(pub_sub.connection_count(), 0);
    let subscription = pub_sub.listen("1");
    let mut topics = [next_topic(&mut seen).await.1, next_topic(&mut seen).await.1];
    topics.sort();
    assert_eq!(
        topics,
        ["community-points-channel-v1.1", "pinned-chat-updates-v1.1"]
    );
    for expected in [
        PubSubEvent::RewardRedeemed(redemption),
        PubSubEvent::Pinned("1".to_owned()),
        PubSubEvent::Unpinned("1".to_owned()),
    ] {
        let event = timeout(Duration::from_secs(5), got.recv()).await;
        assert_eq!(event.unwrap(), Some(expected));
    }
    for _ in 0..4 {
        assert_eq!(next(&mut seen).await, (0, json!({"type": "PING"})));
    }
    drop(subscription);
    loop {
        let (connection, message) = next(&mut seen).await;
        assert_eq!(connection, 0);
        if message["type"] == "UNLISTEN" {
            break;
        }
    }
}

#[tokio::test]
async fn reconnects_without_answers_and_after_disconnects() {
    for server in [Server::IgnoresPings, Server::ClosesFirst] {
        let (url, mut seen) = serve(server, Vec::new()).await;
        let (pub_sub, _events) = pub_sub(&url);
        let _subscription = pub_sub.listen("123456");
        let mut connections = Vec::new();
        for _ in 0..4 {
            connections.push(next_topic(&mut seen).await.0);
        }
        assert_eq!(connections, [0, 0, 1, 1]);
    }
}

#[tokio::test]
async fn too_many_topics_need_another_connection() {
    let (url, mut seen) = serve(Server::Normal, Vec::new()).await;
    let (pub_sub, _events) = pub_sub(&url);
    let listen = |channel: i32| pub_sub.listen(&channel.to_string());
    let _subscriptions: Vec<_> = (0..50).map(listen).collect();
    let mut topics = [0; 2];
    for _ in 0..100 {
        topics[next_topic(&mut seen).await.0] += 1;
    }
    assert_eq!(topics, [50, 50]);
    assert_eq!(pub_sub.connection_count(), 2);
}
