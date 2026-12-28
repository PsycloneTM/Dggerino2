// SPDX-License-Identifier: MIT
//! Subscriptions against a local websocket server.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chat_net::WebSocketPool;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use twitch_eventsub::events::EventKind;
use twitch_eventsub::{
    EventSub, Notification, SubscribeError, SubscriptionApi, SubscriptionRequest,
};
use url::Url;

/// What the API was asked, and what it answers.
#[derive(Clone)]
struct Api {
    calls: mpsc::UnboundedSender<String>,
    errors: Arc<Mutex<VecDeque<SubscribeError>>>,
}

impl SubscriptionApi for Api {
    async fn create(
        &self,
        request: &SubscriptionRequest,
        session_id: &str,
    ) -> Result<String, SubscribeError> {
        let call = format!("create {} {session_id}", request.kind);
        self.calls.send(call).unwrap();
        match self.errors.lock().unwrap().pop_front() {
            Some(error) => Err(error),
            None => Ok(format!("id of {}", request.kind)),
        }
    }

    async fn delete(&self, id: &str) {
        self.calls.send(format!("delete {id}")).unwrap();
    }
}

struct Setup {
    listener: TcpListener,
    calls: mpsc::UnboundedReceiver<String>,
    errors: Arc<Mutex<VecDeque<SubscribeError>>>,
    events: mpsc::UnboundedReceiver<Notification>,
    event_sub: EventSub,
}

async fn within<T>(what: impl Future<Output = T>) -> T {
    let limit = Duration::from_secs(10);
    tokio::time::timeout(limit, what).await.unwrap()
}

impl Setup {
    async fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let (calls_tx, calls) = mpsc::unbounded_channel();
        let (events_tx, events) = mpsc::unbounded_channel();
        let errors = Arc::<Mutex<VecDeque<_>>>::default();
        let api = Api {
            calls: calls_tx,
            errors: errors.clone(),
        };
        let pool = WebSocketPool::new("test").without_proxy();
        let on_event = move |event| events_tx.send(event).unwrap();
        let event_sub = EventSub::spawn(pool, url(&listener), api, on_event);
        Self {
            listener,
            calls,
            errors,
            events,
            event_sub,
        }
    }

    async fn call(&mut self) -> String {
        within(self.calls.recv()).await.unwrap()
    }
}

fn url(listener: &TcpListener) -> Url {
    let address = listener.local_addr().unwrap();
    Url::parse(&format!("ws://{address}/ws")).unwrap()
}

struct Connection(WebSocketStream<TcpStream>);

impl Connection {
    async fn accept(listener: &TcpListener) -> Self {
        let (stream, _) = within(listener.accept()).await.unwrap();
        Self(tokio_tungstenite::accept_async(stream).await.unwrap())
    }

    async fn send(&mut self, kind: &str, payload: Value) {
        let message = json!({
            "metadata": {
                "message_type": kind,
                "message_timestamp": "2025-02-22T17:54:04.523432776Z",
                "subscription_type": "channel.moderate",
            },
            "payload": payload,
        });
        self.0
            .send(Message::text(message.to_string()))
            .await
            .unwrap();
    }

    async fn welcome(&mut self, id: &str) {
        let session = json!({ "id": id, "keepalive_timeout_seconds": 10 });
        self.send("session_welcome", json!({ "session": session }))
            .await;
    }

    async fn ended(&mut self) {
        while let Some(Ok(message)) = within(self.0.next()).await {
            if message.is_close() {
                break;
            }
        }
    }
}

fn request(kind: &str, owner: &str) -> SubscriptionRequest {
    SubscriptionRequest {
        kind: kind.to_owned(),
        version: "1".to_owned(),
        owner_id: owner.to_owned(),
        conditions: Vec::new(),
    }
}

#[tokio::test]
async fn subscribes_and_reports() {
    let mut setup = Setup::new().await;
    let first = setup.event_sub.subscribe(request("a", "1"));
    let again = setup.event_sub.subscribe(request("a", "1"));
    let mut connection = Connection::accept(&setup.listener).await;
    setup
        .errors
        .lock()
        .unwrap()
        .push_back(SubscribeError::Retry);
    connection.welcome("s1").await;
    assert_eq!(setup.call().await, "create a s1");
    // Tried again after a while.
    assert_eq!(setup.call().await, "create a s1");

    let event = json!({ "event": {
        "broadcaster_user_login": "chan",
        "moderator_user_login": "mod",
        "action": "clear",
    }});
    connection.send("notification", event).await;
    let event = within(setup.events.recv()).await.unwrap();
    assert_eq!(event.time_ms, 1_740_246_844_523);
    assert_eq!(event.event.channel, "chan");
    assert!(matches!(event.event.kind, EventKind::Moderate { .. }));

    // Another account needs a connection of its own.
    let other = setup.event_sub.subscribe(request("b", "2"));
    let mut second = Connection::accept(&setup.listener).await;
    second.welcome("s2").await;
    assert_eq!(setup.call().await, "create b s2");

    // The subscription ends with its last handle.
    drop(first);
    drop(other);
    assert_eq!(setup.call().await, "delete id of b");
    drop(again);
    assert_eq!(setup.call().await, "delete id of a");

    // Everything ends with the last user.
    drop(setup.event_sub);
    connection.ended().await;
}

#[tokio::test]
async fn reconnects() {
    let mut setup = Setup::new().await;
    let _a = setup.event_sub.subscribe(request("a", "1"));
    let mut first = Connection::accept(&setup.listener).await;
    first.welcome("s1").await;
    assert_eq!(setup.call().await, "create a s1");

    // Twitch asks for another connection, which takes the subscriptions over.
    let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = json!({ "id": "s1", "reconnect_url": url(&elsewhere).as_str() });
    first
        .send("session_reconnect", json!({ "session": session }))
        .await;
    let mut second = Connection::accept(&elsewhere).await;
    second.welcome("s2").await;
    first.ended().await;
    let _b = setup.event_sub.subscribe(request("b", "1"));
    assert_eq!(setup.call().await, "create b s2");

    // A lost connection takes the subscriptions with it.
    drop(second);
    let mut third = Connection::accept(&setup.listener).await;
    third.welcome("s3").await;
    let mut calls = [setup.call().await, setup.call().await];
    calls.sort();
    assert_eq!(calls, ["create a s3", "create b s3"]);
}
