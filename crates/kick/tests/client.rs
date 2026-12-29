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

const OTHER: &str = r#"{"id":44,"user_id":66,"slug":"other",
    "user":{"username":"Other"},"chatroom":{"id":55}}"#;

/// Answers every lookup: `streamer` (also as `stream-er`) and `other` are channels, the rest not.
async fn site() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0; 4096];
            let length = stream.read(&mut request).await.expect("request");
            let request = String::from_utf8_lossy(&request[..length]);
            let found = ["GET /streamer ", "GET /stream-er "];
            let (status, body) = if found.iter().any(|path| request.starts_with(path)) {
                ("200 OK", CHANNEL)
            } else if request.starts_with("GET /other ") {
                ("200 OK", OTHER)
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

/// `stream_er` is found as `stream-er`, which is the same chatroom as `streamer` here.
#[tokio::test]
async fn two_names_for_one_chatroom_share_its_subscription() {
    let channels = site().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let (say, mut said) = unbounded_channel::<()>();
    let (got, mut frames) = unbounded_channel();
    // Acknowledges the subscription, and says something whenever the test asks for it.
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("handshake");
        loop {
            let frame = tokio::select! {
                Some(()) = said.recv() => {
                    r#"{"event":"App\\Events\\ChatMessageEvent","data":"{}","channel":"chatrooms.22.v2"}"#
                }
                heard = socket.next() => {
                    let Some(Ok(Message::Text(text))) = heard else { break };
                    let acknowledge = text.contains("subscribe\"") && text.contains("chatrooms.22.v2")
                        && !text.contains("unsubscribe");
                    let _ = got.send(text.to_string());
                    if !acknowledge {
                        continue;
                    }
                    r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"chatrooms.22.v2"}"#
                }
            };
            socket.send(Message::text(frame)).await.expect("send");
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
    let send = |command| commands.send(command).expect("send");
    let chat_of = |event| match event {
        Event::Chat { slug, .. } => slug,
        other => panic!("not chat: {other:?}"),
    };

    for slug in ["streamer", "stream_er"] {
        send(Command::Join(slug.into()));
        assert!(matches!(next(&mut events).await, Event::Found { .. }));
        assert_eq!(next(&mut events).await, Event::Joined { slug: slug.into() });
    }
    say.send(()).expect("say");
    let mut both = [
        chat_of(next(&mut events).await),
        chat_of(next(&mut events).await),
    ];
    both.sort();
    assert_eq!(both, ["stream_er", "streamer"]);

    // another channel keeps the socket open, and its frames come after those of the leaving
    send(Command::Leave("streamer".into()));
    send(Command::Join("other".into()));
    assert!(matches!(next(&mut events).await, Event::Found { .. }));
    let (mut subscribed, mut unsubscribed) = (0, Vec::new());
    while subscribed < 12 {
        let frame = next_frame(&mut frames).await;
        subscribed += usize::from(frame.contains("pusher:subscribe"));
        assert!(!frame.contains("pusher:unsubscribe"), "{frame}");
    }
    say.send(()).expect("say");
    assert_eq!(chat_of(next(&mut events).await), "stream_er");

    send(Command::Leave("stream_er".into()));
    while unsubscribed.len() < 6 {
        let frame = next_frame(&mut frames).await;
        assert!(frame.contains("pusher:unsubscribe"), "{frame}");
        unsubscribed.push(frame);
    }
    assert!(
        unsubscribed
            .iter()
            .any(|frame| frame.contains("chatrooms.22.v2"))
    );
}

async fn next_frame(frames: &mut UnboundedReceiver<String>) -> String {
    tokio::time::timeout(Duration::from_secs(10), frames.recv())
        .await
        .expect("a frame in time")
        .expect("still connected")
}

/// Refuses `streamer`'s messages once with a server fault, and `other`'s for good.
#[tokio::test]
async fn a_refused_subscription_is_said_and_asked_for_again() {
    let channels = site().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    let (got, mut frames) = unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("accept");
        let mut socket = tokio_tungstenite::accept_async(stream)
            .await
            .expect("handshake");
        let mut asked = 0;
        while let Some(Ok(Message::Text(text))) = socket.next().await {
            let answer = if text.contains("chatrooms.22.v2") {
                asked += 1;
                if asked == 1 {
                    r#"{"event":"pusher:subscription_error","data":{"status":500},"channel":"chatrooms.22.v2"}"#
                } else {
                    r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"chatrooms.22.v2"}"#
                }
            } else if text.contains("chatrooms.55.v2") {
                let _ = got.send(());
                r#"{"event":"pusher:subscription_error","data":{"status":401},"channel":"chatrooms.55.v2"}"#
            } else {
                continue;
            };
            socket.send(Message::text(answer)).await.expect("send");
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
    let join = |slug: &str| commands.send(Command::Join(slug.into())).expect("send");
    let refused = |slug: &str, retrying| Event::Refused {
        slug: slug.into(),
        retrying,
    };

    join("streamer");
    assert!(matches!(next(&mut events).await, Event::Found { .. }));
    assert_eq!(next(&mut events).await, refused("streamer", true));
    assert_eq!(
        next(&mut events).await,
        Event::Joined {
            slug: "streamer".into()
        }
    );

    join("other");
    assert!(matches!(next(&mut events).await, Event::Found { .. }));
    assert_eq!(next(&mut events).await, refused("other", false));
    next_frame_of(&mut frames).await;
    // longer than the first wait: it isn't asked for again
    let again = tokio::time::timeout(Duration::from_millis(1500), frames.recv()).await;
    assert!(again.is_err(), "asked again");
}

async fn next_frame_of(frames: &mut UnboundedReceiver<()>) {
    tokio::time::timeout(Duration::from_secs(10), frames.recv())
        .await
        .expect("a frame in time")
        .expect("still connected");
}

/// The first lookup of a channel that was left and joined again fails late.
#[tokio::test]
async fn an_earlier_joins_lookup_does_not_end_a_newer_one() {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    // hands each request to the test, which says when and what to answer
    let (asked, mut requests) = unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0; 4096];
            let _ = stream.read(&mut request).await.expect("request");
            let _ = asked.send(stream);
        }
    });
    let config = Config {
        socket: Url::parse("ws://127.0.0.1:1").expect("url"),
        channels: format!("http://{address}"),
        emotes: "http://127.0.0.1:1/emotes".to_owned(),
    };
    let network = NetworkClient::new().expect("network");
    let (commands, received) = unbounded_channel();
    let (report, mut events) = unbounded_channel();
    tokio::spawn(run(config, network, received, move |event| {
        let _ = report.send(event);
    }));
    let send = |command| commands.send(command).expect("send");

    send(Command::Join("streamer".into()));
    let mut first = requests.recv().await.expect("first lookup");
    send(Command::Leave("streamer".into()));
    send(Command::Join("streamer".into()));
    let mut second = requests.recv().await.expect("second lookup");

    let answer = |status: &str, body: &str| {
        format!(
            "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        )
    };
    let failed = answer("404 Not Found", "{}");
    first.write_all(failed.as_bytes()).await.expect("answer");
    let early = tokio::time::timeout(Duration::from_millis(500), events.recv()).await;
    assert!(early.is_err(), "the earlier join was heard: {early:?}");
    let found = answer("200 OK", CHANNEL);
    second.write_all(found.as_bytes()).await.expect("answer");
    assert!(matches!(next(&mut events).await, Event::Found { .. }));
}

/// A site that knows the user `some-user`, and `plain` without a picture of their own.
async fn site_with_users() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let address = listener.local_addr().expect("address");
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0; 4096];
            let length = stream.read(&mut request).await.expect("request");
            let request = String::from_utf8_lossy(&request[..length]);
            let path = request.split(' ').nth(1).unwrap_or_default();
            let body = match path {
                "/some-user" => {
                    r#"{"slug":"some-user","followers_count":"1234","user":{"id":7,
                        "username":"Some_User","profile_pic":"https://a.test/own.webp"},
                        "chatroom":{"id":3,"created_at":"2026-12-29T02:05:38.000000Z"}}"#
                }
                "/streamer/users/some-user" => {
                    r#"{"id":7,"following_since":"2026-12-29T02:05:38.000000Z","subscribed_for":4}"#
                }
                "/plain" => {
                    r#"{"slug":"plain","followers_count":2,"user":{"id":8,"username":"Plain",
                        "profile_pic":null},"chatroom":{"id":4}}"#
                }
                "/plain/info" => r#"{"user":{"id":8,"profile_pic":"https://a.test/3.webp"}}"#,
                "/streamer/users/plain" => r#"{"id":8,"following_since":null,"subscribed_for":0}"#,
                _ => "",
            };
            let status = if body.is_empty() {
                "404 Not Found"
            } else {
                "200 OK"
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

#[tokio::test]
async fn users_are_described_for_their_card() {
    use kick::user::{Fact, User};

    let channels = site_with_users().await;
    let config = Config {
        // no chat is joined, so nothing connects
        socket: Url::parse("ws://127.0.0.1:9").expect("url"),
        emotes: format!("{channels}/emotes"),
        channels,
    };
    let (commands, received) = unbounded_channel();
    let (report, mut events) = unbounded_channel();
    let network = NetworkClient::new().expect("client");
    tokio::spawn(run(config, network, received, move |event| {
        let _ = report.send(event);
    }));
    let mut described = async |card, user: &str, count| {
        let command = Command::Describe {
            card,
            user: user.to_owned(),
            slug: "streamer".to_owned(),
        };
        commands.send(command).expect("running");
        let mut facts = Vec::new();
        for _ in 0..count {
            let Event::User { card: of, fact } = next(&mut events).await else {
                panic!("something else");
            };
            assert_eq!(of, card);
            facts.push(fact);
        }
        facts
    };

    // found as `some-user` only
    let when = 1_798_509_938_000;
    let facts = described(1, "Some_User", 3).await;
    let user = User {
        user_id: 7,
        username: "Some_User".to_owned(),
        slug: "some-user".to_owned(),
        picture: "https://a.test/own.webp".to_owned(),
        created_at_ms: Some(when),
        followers: 1234,
    };
    for fact in [
        Fact::User(Some(Box::new(user))),
        Fact::Following(when),
        Fact::Subscribed(4),
    ] {
        assert!(facts.contains(&fact), "{fact:?} is not in {facts:?}");
    }

    let facts = described(2, "plain", 2).await;
    assert!(
        matches!(&facts[0], Fact::User(Some(user)) if user.picture.contains("default-avatar")
            && user.followers == 2 && user.created_at_ms.is_none())
    );
    assert_eq!(facts[1], Fact::Picture("https://a.test/3.webp".to_owned()));

    assert_eq!(described(3, "nobody", 1).await, [Fact::User(None)]);
}
