// SPDX-License-Identifier: MIT
//! Pronouns, subscriptions and link info, against a local server. The `LinkInfo` cases are
//! ported from `tests/src/LinkInfo.cpp`; the others are new.
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chat_net::NetworkClient;
use chat_net::http_server::{HttpResponse, HttpServer};
use emote_providers::ivr;
use emote_providers::links::{LinkInfo, LinkResolver, LinkSettings, LinkState};
use emote_providers::pronouns::Pronouns;
use serde_json::json;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::time::timeout;

const URL: &str = "https://chatterino.com";

#[test]
fn link_initial_state() {
    let info = LinkInfo::new(URL);
    assert_eq!((&*info.url, info.original_url()), (URL, URL));
    assert_eq!(info.state(), LinkState::Created);
    assert_eq!(info.thumbnail, "");
    assert_eq!(info.tooltip, URL);
}

#[test]
fn link_states() {
    let mut info = LinkInfo::new(URL);
    for (state, is_new, is_loaded) in [
        (LinkState::Created, false, false),
        (LinkState::Loading, true, false),
        (LinkState::Loading, false, false),
        (LinkState::Resolved, true, true),
        (LinkState::Errored, true, true),
    ] {
        assert_eq!(info.set_state(state), is_new);
        assert_eq!(info.state(), state);
        assert_eq!(info.is_loaded(), is_loaded);
    }
    assert!(!info.set_state(LinkState::Loading));
    assert_eq!(info.state(), LinkState::Errored);
}

#[test]
fn link_setters() {
    let mut info = LinkInfo::new(URL);
    info.tooltip = "tooltip".to_owned();
    info.url = "https://www.chatterino.com".to_owned();
    info.thumbnail = "https://www.chatterino.com/a.png".to_owned();
    assert_eq!(info.original_url(), URL);
    assert_eq!(info.state(), LinkState::Created);
}

fn api(target: &str) -> HttpResponse {
    let answer = match target {
        "/pronouns/pronouns" => json!({
            "hehim": {"subject": "He", "object": "Him", "singular": false},
            "theythem": {"subject": "They", "object": "Them", "singular": false},
            "any": {"subject": "Any", "object": "Any", "singular": true},
            "broken": {"subject": "", "object": "x"},
        }),
        "/pronouns/users/one" => json!({"pronoun_id": "theythem", "alt_pronoun_id": null}),
        "/pronouns/users/two" => json!({"pronoun_id": "hehim", "alt_pronoun_id": "theythem"}),
        "/pronouns/users/any" => json!({"pronoun_id": "any"}),
        "/pronouns/users/odd" => json!({"pronoun_id": "broken"}),
        "/pronouns/users/down" => return HttpResponse::new(500, "text/plain", ""),
        "/ivr/twitch/subage/now/forsen" => json!({"statusHidden": false,
            "meta": {"type": "paid", "tier": "3"}, "cumulative": {"months": 14}}),
        "/ivr/twitch/subage/before/forsen" => {
            json!({"statusHidden": false, "meta": null, "cumulative": {"months": 2}})
        }
        "/ivr/twitch/subage/never/forsen" => json!({"meta": null, "cumulative": null}),
        "/ivr/twitch/subage/hidden/forsen" => json!({"statusHidden": true, "meta": null}),
        "/links/https://a.b/c%3Fd%3D%C3%A9%26e" => json!({"status": 200,
            "tooltip": "%3Cb%3ETitle%3C%2Fb%3E", "thumbnail": "https://a.b/t.png",
            "link": "https://long.example/"}),
        "/links/https://bad.example/" => json!({"status": 415, "message": "Not%20HTML"}),
        _ => return HttpResponse::new(404, "text/plain", "not found"),
    };
    HttpResponse::new(200, "application/json", answer.to_string())
}

async fn server() -> (HttpServer, String, NetworkClient) {
    let server = HttpServer::bind(0).await.unwrap();
    server.set_handler(api);
    let url = format!("http://{}", server.local_addr());
    (server, url, NetworkClient::new_without_proxy().unwrap())
}

#[tokio::test]
async fn pronouns_are_kept() {
    let (server, url, network) = server().await;
    let pronouns = Pronouns::new(network, &format!("{url}/pronouns"));
    assert_eq!(pronouns.of_user("one").await, None);
    pronouns.load().await;
    for (login, expected) in [
        ("one", Some("They/Them")),
        ("two", Some("He/They")),
        ("any", Some("Any")),
        ("odd", Some("")),
        ("nobody", Some("")),
        ("down", None),
    ] {
        assert_eq!(pronouns.of_user(login).await.as_deref(), expected);
    }
    drop(server);
    assert_eq!(pronouns.of_user("one").await.as_deref(), Some("They/Them"));
}

#[tokio::test]
async fn subscriptions() {
    let (_server, url, network) = server().await;
    let api = format!("{url}/ivr");
    for (user, expected) in [
        ("now", Some("★ Tier 3 - Subscribed for 14 months")),
        ("before", Some("★ Previously subscribed for 2 months")),
        ("never", Some("")),
        ("hidden", Some("Subscription status hidden")),
        ("unknown", None),
    ] {
        let subage = ivr::subage(&network, &api, user, "forsen").await;
        assert_eq!(subage.map(|subage| subage.line()).as_deref(), expected);
    }
}

#[tokio::test]
async fn links_are_resolved_once() {
    let (_server, url, network) = server().await;
    let (sender, mut seen) = mpsc::unbounded_channel();
    let count = Arc::new(Mutex::new(0));
    let counted = count.clone();
    let on_change = move |info: &LinkInfo| {
        *counted.lock().unwrap() += 1;
        let _ = sender.send(info.clone());
    };
    let api = format!("{url}/links/%1");
    let settings = LinkSettings::default();
    let links = LinkResolver::new(network, &api, settings, Handle::current(), on_change);
    let link = "https://a.b/c?d=é&e";
    links.resolve(link);
    assert_eq!(links.info(link), None);

    links.set_settings(LinkSettings {
        enabled: true,
        unshorten: true,
    });
    links.resolve(link);
    links.resolve(link);
    let loading = links.info(link).unwrap();
    assert_eq!(loading.tooltip, "Loading...");
    let mut next = async || {
        let next = timeout(Duration::from_secs(5), seen.recv()).await;
        next.unwrap().unwrap()
    };
    let info = next().await;
    assert_eq!(info.state(), LinkState::Resolved);
    assert_eq!(info.original_url(), link);
    assert_eq!(info.url, "https://long.example/");
    assert_eq!(info.tooltip, "<b>Title</b>");
    assert_eq!(info.thumbnail, "https://a.b/t.png");
    assert_eq!(links.info(link), Some(info));

    links.resolve("https://bad.example/");
    let info = next().await;
    assert_eq!(
        (info.state(), &*info.tooltip),
        (LinkState::Resolved, "Not HTML")
    );

    links.resolve("https://gone.example/");
    let info = next().await;
    assert_eq!(info.state(), LinkState::Errored);
    assert_eq!(info.tooltip, "No link info found (404)");
    assert_eq!(*count.lock().unwrap(), 3);
}
