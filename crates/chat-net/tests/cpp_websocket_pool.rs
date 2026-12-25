// SPDX-License-Identifier: MIT
//! What C++ `tests/src/WebSocketPool.cpp` checks beyond the echo tests in `src/websocket.rs`:
//! the handshake headers and query, the default `User-Agent`, and messages (one of them large)
//! queued before the connection opens. Binary sending is only used by the plugin API.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use chat_net::{WebSocketListener, WebSocketOptions, WebSocketPool};
use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use url::Url;

struct Echoes(mpsc::UnboundedSender<Vec<u8>>);

impl WebSocketListener for Echoes {
    fn on_open(&self) {}
    fn on_text_message(&self, data: &[u8]) {
        let _ = self.0.send(data.to_vec());
    }
    fn on_binary_message(&self, _data: &[u8]) {}
    fn on_close(&self) {}
}

/// Connects with `headers`, sends `messages` at once, and returns the handshake the server saw
/// and what it echoed.
async fn round_trip(headers: &[(&str, &str)], messages: &[Vec<u8>]) -> (Request, Vec<Vec<u8>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let (request_tx, mut request_rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        #[allow(clippy::result_large_err)]
        let keep =
            move |request: &Request, response: Response| -> Result<Response, ErrorResponse> {
                let _ = request_tx.send(request.clone());
                Ok(response)
            };
        let mut socket = tokio_tungstenite::accept_hdr_async(stream, keep)
            .await
            .unwrap();
        while let Some(Ok(message)) = socket.next().await {
            if message.is_text() {
                socket.send(message).await.unwrap();
            }
        }
    });

    let (tx, mut rx) = mpsc::unbounded_channel();
    let options = WebSocketOptions {
        url: Url::parse(&format!("ws://{address}/echo?query=123&xd=wow")).unwrap(),
        headers: headers
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
    };
    let handle = WebSocketPool::new("t")
        .without_proxy()
        .create_socket(options, Arc::new(Echoes(tx)));
    for message in messages {
        handle.send_text(message).unwrap();
    }
    let mut echoed = Vec::new();
    for _ in messages {
        let next = timeout(Duration::from_secs(5), rx.recv()).await;
        echoed.push(next.expect("timed out").expect("closed"));
    }
    handle.close();
    (request_rx.recv().await.unwrap(), echoed)
}

#[tokio::test]
async fn sends_headers_query_and_queued_messages() {
    let headers = [
        ("My-Header", "my-header-VALUE"),
        ("Another-Header", "other-header"),
        ("Cookie", "xd"),
        ("User-Agent", "MyUserAgent"),
    ];
    let messages = [b"message1".to_vec(), vec![b'A'; 1 << 15], b"foo".to_vec()];
    let (request, echoed) = round_trip(&headers, &messages).await;
    assert_eq!(echoed, messages);
    for (name, value) in headers {
        assert_eq!(request.headers()[name], value);
    }
    let target = request.uri().path_and_query().unwrap().as_str();
    assert_eq!(target, "/echo?query=123&xd=wow");
}

#[tokio::test]
async fn names_itself_without_a_user_agent() {
    let (request, _) = round_trip(&[], &[b"hi".to_vec()]).await;
    let agent = request.headers()["user-agent"].to_str().unwrap();
    assert!(agent.starts_with("chatterino"), "{agent}");
}
