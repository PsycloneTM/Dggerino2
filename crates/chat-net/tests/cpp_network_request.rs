// SPDX-License-Identifier: MIT
//! The cases of C++ `tests/src/NetworkRequest.cpp` that the crate's own tests do not cover, run
//! against a local server. Success, error status and timing out are in `src/request.rs`; the
//! `finally` callbacks have no counterpart (the request is a future), and nor has multipart.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use chat_net::NetworkClient;
use chat_net::types::{NetworkError, NetworkRequestType};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn read_request(stream: &mut TcpStream) -> String {
    let mut data = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        let read = stream.read(&mut chunk).await.unwrap();
        data.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&data);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .filter_map(|line| line.split_once(':'))
                .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
                .map_or(0, |(_, value)| value.trim().parse().unwrap());
            if body.len() >= length {
                return text.into_owned();
            }
        }
        assert_ne!(read, 0, "request cut short");
    }
}

/// Answers each request with the request itself, after `delay`. Returns the URL.
async fn echo_server(delay: Duration) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let request = read_request(&mut stream).await;
                tokio::time::sleep(delay).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{request}",
                    request.len()
                );
                // the client may have given up already
                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });
    url
}

fn client() -> NetworkClient {
    NetworkClient::new_without_proxy().unwrap()
}

#[tokio::test]
async fn http_get_headers() {
    let url = echo_server(Duration::ZERO).await;
    let result = client()
        .request(NetworkRequestType::Get, &url)
        .header("X-Test", "a:b")
        .header("X-Other", "2")
        .send()
        .await
        .unwrap();
    let seen = String::from_utf8_lossy(result.get_data()).to_lowercase();
    assert!(seen.contains("x-test: a:b\r\n"), "{seen}");
    assert!(seen.contains("x-other: 2\r\n"), "{seen}");
}

#[tokio::test]
async fn http_body() {
    let url = echo_server(Duration::ZERO).await;
    let result = client()
        .request(NetworkRequestType::Post, &url)
        .body(b"test body".to_vec())
        .send()
        .await
        .unwrap();
    assert!(result.get_data().ends_with(b"\r\n\r\ntest body"));
}

#[tokio::test]
async fn timeout_not_timing_out() {
    let url = echo_server(Duration::from_millis(20)).await;
    let result = client()
        .request(NetworkRequestType::Get, &url)
        .timeout(5_000)
        .send()
        .await
        .unwrap();
    assert!(result.is_success());
    assert_eq!(result.status(), Some(200));
}

#[tokio::test]
async fn batched_timeouts() {
    let url = echo_server(Duration::from_secs(5)).await;
    let client = client();
    let requests: Vec<_> = (0..5)
        .map(|_| {
            let request = client.request(NetworkRequestType::Get, &url).timeout(100);
            tokio::spawn(request.send())
        })
        .collect();
    for request in requests {
        assert_eq!(request.await.unwrap().unwrap_err(), NetworkError::Timeout);
    }
}
