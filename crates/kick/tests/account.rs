// SPDX-License-Identifier: MIT
//! Signing in, renewing and sending, against a server on this machine that plays Kick. All the
//! tokens and secrets here are made up.

#![allow(clippy::expect_used, clippy::panic)]

use std::sync::{Arc, Mutex};

use chat_net::{HttpResponse, HttpServer, NetworkClient};
use kick::account::{Account, Endpoints, Method, refresh, send_message, sign_in};

/// Kick, noting which addresses it was asked for.
async fn kick() -> (HttpServer, Endpoints, Arc<Mutex<Vec<String>>>) {
    let server = HttpServer::bind(0).await.expect("bind");
    let asked = Arc::new(Mutex::new(Vec::new()));
    let noted = asked.clone();
    server.set_handler(move |target| {
        noted.lock().expect("lock").push(target.to_owned());
        let body = match target {
            "/proxy/oauth/token" | "/token" => {
                r#"{"access_token":"made-up","refresh_token":"made-up-too","expires_in":"7200"}"#
            }
            "/api/users" => r#"{"data":[{"name":"Somebody","user_id":5}]}"#,
            "/channels/bob" => {
                r#"{"id":1,"user_id":9,"slug":"bob","user":{"username":"Bob"},"chatroom":{"id":2}}"#
            }
            "/api/moderation/bans" | "/api/chat/some-message" => "",
            "/api/chat" => r#"{"data":{"is_sent":true}}"#,
            _ => return HttpResponse::text(401, r#"{"message":"Unauthorized"}"#),
        };
        HttpResponse::new(200, "application/json", body)
    });
    let base = format!("http://{}", server.local_addr());
    let endpoints = Endpoints {
        authorize: format!("{base}/authorize"),
        token: format!("{base}/token"),
        proxy: format!("{base}/proxy"),
        api: format!("{base}/api"),
        channels: format!("{base}/channels"),
        port: 0,
    };
    (server, endpoints, asked)
}

/// Signs in, with a task that answers as the user's browser would.
async fn signed_in(network: &NetworkClient, endpoints: &Endpoints, method: Method) -> Account {
    let browser = network.clone();
    let open = move |page: url::Url| {
        let value = |name: &str| {
            let mut pairs = page.query_pairs();
            let found = pairs.find(|(key, _)| key == name);
            found.expect("in the address").1.into_owned()
        };
        assert_eq!(value("code_challenge_method"), "S256");
        let back = format!(
            "{}/?code=made-up-code&state={}",
            value("redirect_uri"),
            value("state")
        )
        .replace("localhost", "127.0.0.1");
        tokio::spawn(async move { browser.get(&back).await });
    };
    sign_in(network, endpoints, method, open)
        .await
        .expect("signed in")
}

#[tokio::test]
async fn through_the_proxy_and_with_an_own_application() {
    let (_server, endpoints, asked) = kick().await;
    let network = NetworkClient::new_without_proxy().expect("network");

    let account = signed_in(&network, &endpoints, Method::Proxy).await;
    assert_eq!(
        (account.username.as_str(), account.user_id),
        ("somebody", 5)
    );
    assert_eq!(account.public_proxy, endpoints.proxy);
    assert!(account.client_secret.is_empty());
    assert_eq!(
        *asked.lock().expect("lock"),
        ["/proxy/oauth/token", "/api/users"]
    );
    // kept and read again as it was
    let entry = account.to_settings().into();
    assert_eq!(Account::from_settings(&entry), Some(account.clone()));

    asked.lock().expect("lock").clear();
    let own = Method::Own {
        client_id: "made-up-id".to_owned(),
        client_secret: "made-up-secret".to_owned(),
    };
    let account = signed_in(&network, &endpoints, own).await;
    assert!(account.public_proxy.is_empty());
    assert_eq!(*asked.lock().expect("lock"), ["/token", "/api/users"]);
    assert!(!format!("{account:?}").contains("made-up"));

    asked.lock().expect("lock").clear();
    let renewed = refresh(&network, &endpoints, &account)
        .await
        .expect("renewed");
    assert!(!renewed.is_stale(0));
    send_message(&network, &endpoints, &renewed, 7, "hello")
        .await
        .expect("sent");
    assert_eq!(*asked.lock().expect("lock"), ["/token", "/api/chat"]);
}

#[tokio::test]
async fn a_refusal_is_told_in_kicks_words() {
    let (_server, mut endpoints, _) = kick().await;
    endpoints.api = endpoints.authorize.clone();
    let network = NetworkClient::new_without_proxy().expect("network");
    let account = Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: "made-up-secret".to_owned(),
        public_proxy: String::new(),
        auth_token: "made-up".to_owned(),
        refresh_token: "made-up-too".to_owned(),
        expires_at: 0,
    };
    let refused = send_message(&network, &endpoints, &account, 7, "hello").await;
    let told = refused.expect_err("refused");
    assert!(told.starts_with("Unauthorized"), "{told}");
}

#[tokio::test]
async fn a_renewed_token_is_used_from_then_on() {
    use kick::worker::{Command, Event, run};
    use tokio::sync::mpsc::unbounded_channel;

    let (_server, endpoints, asked) = kick().await;
    let network = NetworkClient::new_without_proxy().expect("network");
    let old = Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: "made-up-secret".to_owned(),
        public_proxy: String::new(),
        auth_token: "old".to_owned(),
        refresh_token: "works-once".to_owned(),
        expires_at: 0,
    };
    let (commands, received) = unbounded_channel();
    // the same old account twice, as the window may not have heard of the new tokens yet
    for content in ["one", "two"] {
        let send = Command::Send {
            account: Box::new(old.clone()),
            broadcaster: 7,
            content: content.to_owned(),
            slug: "streamer".to_owned(),
        };
        commands.send(send).expect("send");
    }
    drop(commands);
    let (report, mut events) = unbounded_channel();
    run(network, endpoints, received, move |event| {
        let _ = report.send(event);
    })
    .await;
    assert_eq!(
        *asked.lock().expect("lock"),
        ["/token", "/api/chat", "/api/chat"]
    );
    let Some(Event::Renewed(renewed)) = events.recv().await else {
        panic!("not renewed");
    };
    assert_eq!(renewed.auth_token, "made-up");
    assert!(events.recv().await.is_none());
}

#[tokio::test]
async fn a_failed_renewal_keeps_the_newest_token() {
    use kick::worker::{Command, Event, run};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::mpsc::unbounded_channel;

    let (server, endpoints, _) = kick().await;
    // every token is about to end; the second renewal fails
    let renewals = AtomicUsize::new(0);
    server.set_handler(move |target| {
        let body = match target {
            "/token" if renewals.fetch_add(1, Ordering::SeqCst) != 1 => {
                r#"{"access_token":"made-up","refresh_token":"made-up-too","expires_in":"1"}"#
            }
            "/api/chat" => r#"{"data":{"is_sent":true}}"#,
            _ => return HttpResponse::text(401, r#"{"message":"Unauthorized"}"#),
        };
        HttpResponse::new(200, "application/json", body)
    });
    let network = NetworkClient::new_without_proxy().expect("network");
    let old = Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: "made-up-secret".to_owned(),
        public_proxy: String::new(),
        auth_token: "old".to_owned(),
        refresh_token: "works-once".to_owned(),
        expires_at: 0,
    };
    // the later copies are as old, under a name that tells them from the one kept
    let older = Account {
        username: "older-copy".to_owned(),
        ..old.clone()
    };
    let (commands, received) = unbounded_channel();
    for account in [old, older.clone(), older] {
        let send = Command::Send {
            account: Box::new(account),
            broadcaster: 7,
            content: "hi".to_owned(),
            slug: "streamer".to_owned(),
        };
        commands.send(send).expect("send");
    }
    drop(commands);
    let (report, mut events) = unbounded_channel();
    run(network, endpoints, received, move |event| {
        let _ = report.send(event);
    })
    .await;
    let mut renewed = Vec::new();
    while let Some(event) = events.recv().await {
        if let Event::Renewed(account) = event {
            renewed.push(account.username);
        }
    }
    assert_eq!(renewed, ["somebody", "somebody"]);
}

#[tokio::test]
async fn moderating() {
    use kick::moderation::{moderate, parse};

    let (_server, endpoints, asked) = kick().await;
    let network = NetworkClient::new_without_proxy().expect("network");
    let account = Account {
        username: "somebody".to_owned(),
        user_id: 5,
        client_id: "made-up-id".to_owned(),
        client_secret: "made-up-secret".to_owned(),
        public_proxy: String::new(),
        auth_token: "made-up".to_owned(),
        refresh_token: "made-up-too".to_owned(),
        expires_at: 0,
    };
    let run = async |line: &str| {
        let action = parse(line).expect("a command").expect("an action");
        let done = moderate(&network, &endpoints, &account, 7, &action).await;
        (done, std::mem::take(&mut *asked.lock().expect("lock")))
    };
    // a name is looked up first
    let bans = "/api/moderation/bans".to_owned();
    for line in ["/ban Bob rude", "/timeout Bob 5m", "/unban Bob"] {
        let looked_up = vec!["/channels/bob".to_owned(), bans.clone()];
        assert_eq!(run(line).await, (Ok(()), looked_up));
    }
    assert_eq!(run("/ban id:9").await, (Ok(()), vec![bans]));
    let (deleted, asked) = run("/delete some-message").await;
    assert_eq!(
        (deleted, asked),
        (Ok(()), vec!["/api/chat/some-message".to_owned()])
    );
    let told = run("/ban nobody").await.0.expect_err("refused");
    assert!(told.starts_with("Failed to find user nobody: "), "{told}");
    let told = run("/delete other").await.0.expect_err("refused");
    assert!(
        told.starts_with("Failed to delete message: Unauthorized"),
        "{told}"
    );
}
