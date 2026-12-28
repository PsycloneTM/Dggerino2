// SPDX-License-Identifier: MIT
//! A whole session against a stand-in for the chat server on localhost: history, chat both ways,
//! a dropped connection and the login check.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use chat_net::NetworkClient;
use dgg::account::DggAccountData;
use dgg::socket::DggWebSocketConfig;
use dgg::{DggAccount, DggChannelEvent, DggEndpoints, verify_login_key};
use dgg_cli::{Banners, Output, banner_events, create_server};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use url::Url;

const WAIT: Duration = Duration::from_secs(20);
const KEY: &str = "0123456789abcdef";

async fn listen() -> (TcpListener, Url) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/ws", listener.local_addr().unwrap());
    (listener, Url::parse(&url).unwrap())
}

async fn accept(listener: &TcpListener) -> WebSocketStream<TcpStream> {
    let (stream, _) = tokio::time::timeout(WAIT, listener.accept())
        .await
        .expect("no connection")
        .unwrap();
    tokio_tungstenite::accept_async(stream).await.unwrap()
}

async fn say(peer: &mut WebSocketStream<TcpStream>, frame: String) {
    peer.send(Message::text(frame)).await.unwrap();
}

async fn heard(peer: &mut WebSocketStream<TcpStream>) -> String {
    loop {
        let message = tokio::time::timeout(WAIT, peer.next())
            .await
            .expect("nothing was sent")
            .expect("connection closed")
            .unwrap();
        if let Message::Text(text) = message {
            return text.to_string();
        }
    }
}

/// The lines printed up to and including the first that contains `marker`.
async fn lines_until(output: &mut UnboundedReceiver<Output>, marker: &str) -> Vec<String> {
    let mut lines = Vec::new();
    loop {
        let next = tokio::time::timeout(WAIT, output.recv()).await;
        let Ok(Some(Output::Line(line))) = next else {
            panic!("no line with {marker:?} after {lines:#?}");
        };
        let found = line.contains(marker);
        lines.push(line);
        if found {
            return lines;
        }
    }
}

fn chat(nick: &str, text: &str, timestamp: i64) -> String {
    let message = json!({ "id": 1, "nick": nick, "data": text, "timestamp": timestamp });
    format!("MSG {message}")
}

fn history() -> String {
    format!(
        "HISTORY {}",
        json!([chat("Alice", "from before", 1_700_000_000_000)])
    )
}

fn count(lines: &[String], text: &str) -> usize {
    lines.iter().filter(|line| line.contains(text)).count()
}

#[tokio::test]
async fn logged_in_session_with_a_reconnect() {
    let (listener, chat_url) = listen().await;
    // nothing listens for the stream status
    let (_, live_url) = listen().await;
    let account = DggAccount::new(&DggAccountData {
        username: "Tester".to_owned(),
        user_id: 7,
        login_key: KEY.to_owned(),
    });
    let (server, mut output) = create_server(account, NetworkClient::new_without_proxy().unwrap());
    let mut events = banner_events(&server);
    let mut banners = Banners::default();
    let (socket, live) = server.start_with(DggEndpoints {
        chat: DggWebSocketConfig::new(chat_url),
        live: live_url,
        stream_info: None,
        load_assets: false,
    });

    let mut peer = accept(&listener).await;
    say(&mut peer, r#"ME {"nick":"Tester","id":7}"#.to_owned()).await;
    say(&mut peer, history()).await;
    say(
        &mut peer,
        r#"PIN {"nick":"Mod","data":"read me","uuid":"p1"}"#.to_owned(),
    )
    .await;
    say(&mut peer, chat("Bob", "hello there", 1_700_000_001_000)).await;
    let lines = lines_until(&mut output, "Bob: hello there").await;
    assert_eq!(count(&lines, "Connecting to destiny.gg chat..."), 1);
    assert_eq!(count(&lines, "Connected to destiny.gg chat as Tester."), 1);
    assert_eq!(count(&lines, "|Alice: from before"), 1, "{lines:#?}");
    let event = events.recv().await.unwrap();
    assert_eq!(event, DggChannelEvent::PinnedMessageChanged);
    assert_eq!(banners.line(&server, event).unwrap(), "PINNED: read me");

    server.channel().send_message("hi all");
    assert_eq!(heard(&mut peer).await, r#"MSG {"data":"hi all"}"#);
    server.channel().send_message("/w Bob psst");
    assert_eq!(
        heard(&mut peer).await,
        r#"PRIVMSG {"data":"psst","nick":"Bob"}"#
    );
    lines_until(&mut output, "Tester -> Bob: psst").await;
    say(&mut peer, "PING {}".to_owned()).await;
    assert_eq!(heard(&mut peer).await, "PONG {}");

    // the connection drops; the server comes back with its backlog
    peer.close(None).await.unwrap();
    drop(peer);
    lines_until(
        &mut output,
        "Disconnected from destiny.gg chat. Reconnecting in",
    )
    .await;
    let mut peer = accept(&listener).await;
    say(&mut peer, r#"ME {"nick":"Tester","id":7}"#.to_owned()).await;
    say(&mut peer, history()).await;
    say(&mut peer, chat("Carol", "after", 1_700_000_002_000)).await;
    let lines = lines_until(&mut output, "Carol: after").await;
    assert_eq!(count(&lines, "from before"), 0, "replayed: {lines:#?}");

    // asked for by the user: no backoff
    server.channel().reconnect();
    lines_until(&mut output, "Reconnecting to destiny.gg chat...").await;
    let _peer = accept(&listener).await;

    server.channel().send_message("/quit");
    assert_eq!(output.recv().await, Some(Output::Quit));
    socket.stop();
    live.stop();
}

#[tokio::test]
async fn login_key_check_reads_me() {
    for (answer, expected) in [
        (r#"ME {"nick":"Tester","id":7}"#, Some("Tester")),
        ("ME null", None),
        (r#"ERR {"description":"banned"}"#, None),
    ] {
        let (listener, url) = listen().await;
        let server = tokio::spawn(async move {
            let mut peer = accept(&listener).await;
            say(&mut peer, answer.to_owned()).await;
            // stay connected until the client is done
            let _ = peer.next().await;
        });
        let checked = verify_login_key(DggWebSocketConfig::new(url), KEY, WAIT).await;
        assert_eq!(
            checked.as_ref().ok().map(|a| a.username.as_str()),
            expected,
            "{answer}: {checked:?}"
        );
        server.abort();
    }
}
