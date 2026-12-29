// SPDX-License-Identifier: MIT
//! The connection, against a server on this machine that plays both the site and its socket.

#![allow(clippy::expect_used, clippy::panic)]

use std::time::Duration;

use chat_net::NetworkClient;
use futures_util::{SinkExt, StreamExt};
use kick::client::{Command, Config, Event, run};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_tungstenite::tungstenite::Message;
use url::Url;

const CHANNEL: &str = r#"{"id":11,"user_id":33,"slug":"streamer",
    "user":{"username":"Streamer"},"chatroom":{"id":22}}"#;

/// Answers every lookup: `streamer` is a channel, the rest are not.
async fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0; 4096];
            let length = stream.read(&mut request).await.expect("request");
            let request = String::from_utf8_lossy(&request[..length]);
            let (status, body) = if request.starts_with("GET /streamer ") {
                ("200 OK", CHANNEL)
            } else {
                ("404 Not Found", "{}")
            };
            let answer = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(answer.as_bytes()).await;
        }
    });
    format!("http://{address}")
}

async fn next(events: &mut UnboundedReceiver<Event>) -> Event {
    tokio::time::timeout(Duration::from_secs(10), events.recv())
        .await
        .expect("an event in time")
        .expect("still connected")
}

#[tokio::test]
async fn joins_reads_and_connects_again() {
    let channels = site().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    // Acknowledges a subscription and says one thing; the first connection then drops.
    tokio::spawn(async move {
        let mut connections = 0;
        while let Ok((stream, _)) = listener.accept().await {
            connections += 1;
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .expect("handshake");
            while let Some(Ok(Message::Text(text))) = socket.next().await {
                if !text.contains("chatrooms.22.v2") {
                    continue;
                }
                for frame in [
                    r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"chatrooms.22.v2"}"#,
                    r#"{"event":"App\\Events\\ChatMessageEvent","data":"{\"id\":\"a\"}","channel":"chatrooms.22.v2"}"#,
                ] {
                    socket.send(Message::text(frame)).await.expect("send");
                }
                if connections == 1 {
                    break;
                }
            }
        }
    });

    let config = Config {
        socket: Url::parse(&format!("ws://{address}")).expect("url"),
        emotes: format!("{channels}/emotes"),
        channels,
    };
    let network = NetworkClient::new().expect("network");
    let (commands, received) = unbounded_channel();
    let (report, mut events) = unbounded_channel();
    tokio::spawn(run(config, network, received, move |event| {
        let _ = report.send(event);
    }));

    commands.send(Command::Join("nobody".into())).expect("send");
    assert_eq!(
        next(&mut events).await,
        Event::NotFound {
            slug: "nobody".into(),
            reason: "No such Kick channel.".into()
        }
    );

    commands
        .send(Command::Join("streamer".into()))
        .expect("send");
    assert!(matches!(next(&mut events).await, Event::Found { .. }));
    let joined = Event::Joined {
        slug: "streamer".into(),
    };
    for connection in 0..2 {
        assert_eq!(next(&mut events).await, joined);
        let Event::Chat { slug, name, data } = next(&mut events).await else {
            panic!("no chat");
        };
        assert_eq!(
            (slug.as_str(), name.as_str()),
            ("streamer", "ChatMessageEvent")
        );
        assert_eq!(data["id"], "a");
        if connection == 0 {
            assert_eq!(next(&mut events).await, Event::Lost);
        }
    }
    commands
        .send(Command::Leave("streamer".into()))
        .expect("send");
}
