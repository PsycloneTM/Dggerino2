// SPDX-License-Identifier: MIT
//! What is loaded for an account, from a local server that stands in for Twitch.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use chat_net::{HttpResponse, HttpServer, NetworkClient};
use twitch_chat::blocks::Blocks;
use twitch_chat::users::TwitchUsers;
use twitch_helix::Helix;

async fn helix(
    answer: impl Fn(&str) -> HttpResponse + Send + Sync + 'static,
) -> (Helix, HttpServer) {
    let server = HttpServer::bind(0).await.unwrap();
    server.set_handler(answer);
    let base_url = format!("http://{}/", server.local_addr());
    let network = NetworkClient::new_without_proxy().unwrap();
    (Helix::new(network).with_base_url(&base_url), server)
}

#[tokio::test]
async fn blocks() {
    let (helix, _server) = helix(|target| match target {
        "/users/blocks?broadcaster_id=1&first=100" => {
            HttpResponse::text(200, r#"{"data":[{"user_id":"2","user_login":"two"}]}"#)
        }
        _ => HttpResponse::text(204, ""),
    })
    .await;
    let blocks = Blocks::default();
    blocks.block(&helix, "3", "three").await.unwrap();
    assert!(blocks.has_id("3") && blocks.has_login("three"));
    blocks.load(&helix, "1").await;
    assert!(blocks.has_id("2") && blocks.has_login("two"));
    assert!(!blocks.has_id("3"));
    blocks.unblock(&helix, "2", "two").await.unwrap();
    assert!(!blocks.has_id("2") && !blocks.has_login("two"));
}

#[tokio::test]
async fn users_are_asked_for_together() {
    static REQUESTS: AtomicU32 = AtomicU32::new(0);
    let (helix, _server) = helix(|target| {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        assert_eq!(target, "/users?id=1&id=2");
        HttpResponse::text(
            200,
            r#"{"data":[{"id":"2","login":"two","display_name":"Two"}]}"#,
        )
    })
    .await;
    let users = TwitchUsers::default();
    for id in ["1", "2", "1", ""] {
        assert_eq!(users.get(id).name, "");
    }
    let loaded = async {
        while users.get("2").name.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        () = users.run(&helix) => {}
        () = loaded => {}
    }
    assert_eq!(users.get("2").display_name, "Two");
    assert_eq!(users.get("1").name, "");
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 1);
}
