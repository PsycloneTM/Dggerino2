// SPDX-License-Identifier: MIT
//! The Twitch server against local IRC and HTTP servers.
#![allow(clippy::unwrap_used)]

#[path = "server/commands.rs"]
mod commands;
#[path = "../../twitch-irc/tests/common/mod.rs"]
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use chat_model::channel::ChatLogger;
use chat_model::color::Rgba;
use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::flags::MessageFlags;
use chat_model::message_sink::TimeoutStackStyle;
use chat_net::{HttpResponse, HttpServer, NetworkClient, StreamConnector, WebSocketPool};
use chat_rules::highlights::Highlights;
use chat_rules::ignores::IgnorePhrase;
use common::{Client, LONG, Server, timing};
use emote_providers::images::MakeImages;
use emote_providers::{EmoteProviders, ProviderSettings, ProviderUrls};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio_tungstenite::tungstenite::Message;
use twitch_chat::accounts::{AccountManager, TwitchAccount};
use twitch_chat::channel::{TwitchChannel, UserState};
use twitch_chat::host::{LiveChange, TwitchHost, TwitchSettings};
use twitch_chat::images::ImageUrl;
use twitch_chat::message_builder::{HighlightAlert, WordPart};
use twitch_chat::server::{ServerOptions, TwitchServer};
use twitch_chat::system_messages::Moderation;
use twitch_helix::Helix;
use twitch_irc::pool::ReadConnectionMode;

#[derive(Default)]
struct Host {
    live: Mutex<Vec<LiveChange>>,
    /// The accounts whose login expired.
    expired: Mutex<Vec<String>>,
    log: Arc<Log>,
}

type Line = chat_model::message::Message<(), ()>;

/// The channel, platform and text of what was logged.
#[derive(Default)]
struct Log(Mutex<Vec<[String; 3]>>);

impl ChatLogger<(), ()> for Log {
    fn add_message(&self, channel: &str, message: &Arc<Line>, platform: &str, _: &str) {
        let line = [channel, platform, &message.message_text].map(str::to_owned);
        self.0.lock().unwrap().push(line);
    }

    fn close_channel(&self, _channel: &str, _platform: &str) {}
}

impl TwitchHost<(), ()> for Host {
    fn time_of_day(&self, _timestamp_ms: i64) -> TimeOfDay {
        TimeOfDay::default()
    }

    fn local_date(&self, timestamp_ms: i64) -> (i64, String) {
        let day = timestamp_ms / 86_400_000;
        (day, format!("day {day}"))
    }

    fn nickname(&self, _name: &str) -> Option<String> {
        None
    }

    fn custom_user_color(&self, _user_id: &str) -> Option<Rgba> {
        None
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<()>> {
        vec![WordPart::Text(word.to_owned())]
    }

    fn replace_short_codes(&self, text: &str) -> String {
        text.replace(":smile:", "🙂")
    }

    fn image_set(&self, _images: [ImageUrl; 3]) {}

    fn shared_chat_icon(&self) {}

    fn automod_icon(&self) {}

    fn gif(&self, _id: &str) {}

    fn reply_button(&self) {}

    fn reply_thread_button(&self) {}

    fn highlights(&self) -> Arc<Highlights> {
        Arc::new(Highlights::new(None, &[], Vec::new()))
    }

    fn ignored_phrases(&self) -> Arc<[IgnorePhrase]> {
        Arc::new([])
    }

    fn alert(&self, _channel: &str, _alert: &HighlightAlert) {}

    fn chat_logger(&self) -> Option<Arc<dyn ChatLogger<(), ()>>> {
        Some(self.log.clone())
    }

    fn live_changed(&self, change: &LiveChange) {
        self.live.lock().unwrap().push(change.clone());
    }

    fn login_expired(&self, account: &TwitchAccount) {
        self.expired.lock().unwrap().push(account.username.clone());
    }
}

/// What Twitch and the history service answer.
fn answer(target: &str) -> Value {
    let path = target.split('?').next().unwrap_or_default();
    match path {
        "/history/chan" if target.contains("after=") => json!({ "messages": [
            "@id=missed;rm-received-ts=86400000 :a!a@a PRIVMSG #chan :while away",
        ]}),
        "/history/chan" => json!({ "messages": [
            "@id=old;rm-received-ts=86400000;user-id=1;badges=vip/1 :me!me@me PRIVMSG #chan :from history",
        ]}),
        "/validate" => json!({ "login": "me", "scopes": [] }),
        "/streams" => json!({ "data": [{
            "id": "s", "user_id": "11", "user_name": "Chan", "title": "hi", "type": "live",
            "started_at": "2026-01-01T00:00:00Z",
        }]}),
        "/channels" => json!({ "data": [{
            "broadcaster_id": "11", "broadcaster_name": "CHAN", "title": "new title",
        }]}),
        "/bttv/users/twitch/11" => json!({
            "channelEmotes": [{ "id": "b1", "code": "bttvEmote" }], "sharedEmotes": [],
        }),
        "/ffz/set/global" => json!({ "default_sets": [1], "sets": { "1": { "id": 1, "emoticons": [
            { "id": 1, "name": "ffzEmote", "urls": {} },
        ]}}}),
        "/7tv/users/twitch/11" => json!({
            "user": { "id": "u11", "connections": [{ "platform": "TWITCH" }] },
            "emote_set": { "id": "set1", "emotes": [seventv_emote("s1", "seventvEmote")] },
        }),
        "/7tv/emote-sets/set2" => json!({
            "name": "Second", "emotes": [seventv_emote("s2", "other")],
        }),
        "/7tv/users/twitch/1" => json!({ "user": { "id": "u1", "emote_sets": [] } }),
        "/7tv/users/u1/presences" => json!({}),
        _ => json!({ "data": [] }),
    }
}

fn seventv_emote(id: &str, name: &str) -> Value {
    let files = json!([{ "name": "1x.webp", "format": "WEBP", "width": 32, "height": 32 }]);
    json!({ "id": id, "name": name, "data": {
        "name": name, "listed": true, "owner": {}, "host": { "url": "//cdn", "files": files },
    }})
}

/// The live updates of 7TV. Adds an emote to the channel's first set, then gives it another set.
async fn event_server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    let body = |id: &str| json!({ "id": id, "actor": { "display_name": "Mod" } });
    let event = |kind: &str, body: Value| json!({ "op": 0, "d": { "type": kind, "body": body } });
    let mut added = body("set1");
    added["pushed"] = json!([{ "key": "emotes", "value": seventv_emote("s3", "added") }]);
    let mut changed = body("u11");
    changed["updated"] = json!([{ "key": "connections", "index": 0, "value": [
        { "key": "emote_set", "old_value": { "id": "set1" }, "value": { "id": "set2" } },
    ]}]);
    let events = [
        event("emote_set.update", added),
        event("user.update", changed),
    ];
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let events = events.clone();
            tokio::spawn(async move {
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let mut waiting = vec!["set1", "u11"];
                while let Some(Ok(Message::Text(text))) = socket.next().await {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    let id = &message["d"]["condition"]["object_id"];
                    let is_expected = waiting.iter().any(|waiting| id == waiting);
                    waiting.retain(|waiting| id != waiting);
                    if is_expected && waiting.is_empty() {
                        for event in &events {
                            let _ = socket.send(Message::text(event.to_string())).await;
                        }
                    }
                }
            });
        }
    });
    url
}

type Chat = TwitchServer<(), ()>;

struct Setup {
    irc: Server,
    http: HttpServer,
    host: Arc<Host>,
    chat: Arc<Chat>,
}

async fn setup() -> Setup {
    setup_with_helix(None).await
}

async fn setup_with_helix(helix_url: Option<&str>) -> Setup {
    setup_with(helix_url, ReadConnectionMode::Authenticated).await
}

/// `helix_url` is where requests to Twitch go, if not to the usual test server.
async fn setup_with(helix_url: Option<&str>, read_mode: ReadConnectionMode) -> Setup {
    let irc = Server::new().await;
    let http = HttpServer::bind(0).await.unwrap();
    http.set_handler(|target| {
        HttpResponse::new(200, "application/json", answer(target).to_string())
    });
    let base = format!("http://{}/", http.local_addr());
    let network = NetworkClient::new_without_proxy().unwrap();
    let helix = Helix::new(network.clone()).with_base_url(helix_url.unwrap_or(&base));
    let host = Arc::new(Host::default());
    let builder = Moderation {
        style: TimeoutStackStyle::default(),
        time_of_day: |_| TimeOfDay::default(),
    };
    let live = event_server().await;
    let urls = ProviderUrls {
        bttv: format!("{base}bttv"),
        bttv_events: live.clone(),
        ffz: format!("{base}ffz"),
        seventv: format!("{base}7tv"),
        seventv_events: live,
        chatterino_badges: format!("{base}chatterino"),
    };
    let make_images: MakeImages<()> = Arc::new(|_| ());
    let providers = EmoteProviders::new(
        network.clone(),
        &WebSocketPool::new("emotes").without_proxy(),
        urls,
        None,
        ProviderSettings::default(),
        &make_images,
        &Handle::current(),
    );
    providers.load_globals().await;
    let settings = TwitchSettings {
        history_url: format!("{base}history/%1"),
        show_joins: true,
        ..TwitchSettings::default()
    };
    let accounts = AccountManager::load(&json!({
        "current": "me",
        "uid1": { "username": "me", "userID": "1", "clientID": "c", "oauthToken": "t" },
    }));
    let builder = Arc::new(builder);
    let chat = TwitchServer::new(
        host.clone(),
        builder,
        network,
        helix,
        providers,
        settings,
        accounts,
    );
    let connector = StreamConnector::direct();
    let mut options = ServerOptions::new(connector, read_mode, "1.0");
    options.address = irc.address();
    options.timing = timing();
    options.event_sub = None;
    options.pub_sub = None;
    chat.start(options);
    Setup {
        irc,
        http,
        host,
        chat,
    }
}

/// Lets both connections log in. The first is the one that reads.
async fn log_in(irc: &Server) -> (Client, Client) {
    let mut clients = Vec::new();
    for _ in 0..2 {
        let mut client = irc.accept().await;
        let reads = client.line().await.contains("membership");
        while !client.line().await.starts_with("USER ") {}
        client.send(":tmi.twitch.tv 001 me :Welcome, GLHF!").await;
        clients.push((reads, client));
    }
    clients.sort_by_key(|(reads, _)| !reads);
    let mut clients = clients.into_iter().map(|(_, client)| client);
    (clients.next().unwrap(), clients.next().unwrap())
}

fn texts(channel: &TwitchChannel<(), ()>) -> Vec<String> {
    let messages = channel.message_snapshot().into_iter();
    messages.map(|line| line.message_text.clone()).collect()
}

/// Waits until `check` is true.
async fn until(what: &str, check: impl Fn() -> bool) {
    let deadline = tokio::time::Instant::now() + LONG;
    while !check() {
        assert!(tokio::time::Instant::now() < deadline, "no {what}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn until_shown(channel: &TwitchChannel<(), ()>, text: &str) {
    let deadline = tokio::time::Instant::now() + LONG;
    while !texts(channel).iter().any(|line| line.contains(text)) {
        let is_late = tokio::time::Instant::now() >= deadline;
        assert!(!is_late, "no {text:?} in {:#?}", texts(channel));
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn joins_and_loads_a_channel() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("#Chan");
    assert!(Arc::ptr_eq(&channel, &setup.chat.open_channel("chan")));
    let (mut read, _write) = log_in(&setup.irc).await;
    assert_eq!(read.line().await, "JOIN #chan");
    read.send(":me!me@me JOIN #chan").await;
    read.send("@room-id=11;slow=30 :tmi.twitch.tv ROOMSTATE #chan")
        .await;
    until_shown(&channel, "from history").await;
    until_shown(&channel, "missing the following permission(s)").await;
    let lines = texts(&channel);
    assert_eq!(lines[..2], ["day 1", "from history"]);
    assert!(lines.contains(&"joined channel".to_owned()));
    assert_eq!(channel.room_modes().slow_mode, 30);
    // Old messages don't say what the user is now.
    assert!(!channel.user_state().is_vip);

    // The stream and the channel are checked soon after.
    until("new title", || channel.stream_status().title == "new title").await;
    until_shown(&channel, "is live!").await;
    assert_eq!(channel.localized_name(), "CHAN");
    let live = setup.host.live.lock().unwrap().clone();
    assert_eq!(live.len(), 1);
    assert!(live[0].is_initial && live[0].stream_id.as_deref() == Some("s"));

    // Others who join share a line.
    read.send(":b!b@b JOIN #chan").await;
    read.send(":a!a@a JOIN #chan").await;
    until_shown(&channel, "Users joined:a, b").await;

    // Nobody uses the channel any more.
    drop(channel);
    loop {
        if read.line().await == "PART #chan" {
            break;
        }
    }
    assert!(setup.chat.channel("chan").is_none());
}

/// The names of the emotes in the newest message.
fn emote_names(channel: &TwitchChannel<(), ()>) -> Vec<String> {
    let message = channel.last_message().unwrap();
    let elements = message.elements.iter();
    let names = elements.filter_map(|element| match &element.kind {
        ElementKind::Emote { emote, .. } => Some(emote.name.as_str().to_owned()),
        _ => None,
    });
    names.collect()
}

#[tokio::test]
async fn shows_emotes_of_other_providers() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    let (mut read, _write) = log_in(&setup.irc).await;
    read.send("@room-id=11 :tmi.twitch.tv ROOMSTATE #chan")
        .await;
    until("7TV user", || setup.chat.seventv_user_id() == "u1").await;
    until_shown(&channel, "added 7TV emote added.").await;
    until_shown(&channel, "switched the active 7TV Emote Set to \"Second\".").await;
    until("BetterTTV", || !channel.emotes().bttv.0.is_empty()).await;
    assert_eq!(channel.seventv().set_id, "set2");

    let line = ":a!a@a PRIVMSG #chan :bttvEmote seventvEmote other ffzEmote";
    read.send(&format!("@user-id=2;id=e {line}")).await;
    until("message", || channel.find_message_by_id("e").is_some()).await;
    assert_eq!(emote_names(&channel), ["bttvEmote", "other", "ffzEmote"]);
}

/// Twitch gives badges and cheer emotes only to someone who is logged in, which can be long after the start.
#[tokio::test]
async fn loads_badges_again_for_another_account() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    channel.set_room_id("11", 0);
    assert!(setup.chat.global_badges().get("vip", "1").is_none());
    setup.http.set_handler(|target| {
        let badges = json!({ "data": [{ "set_id": "vip", "versions": [{ "id": "1" }] }] });
        let cheers =
            json!({ "data": [{ "prefix": "Cheer", "tiers": [{ "id": "1", "min_bits": 1 }] }] });
        let answer = match target.split('?').next() {
            Some("/chat/badges/global") => badges,
            Some("/bits/cheermotes") => cheers,
            _ => answer(target),
        };
        HttpResponse::new(200, "application/json", answer.to_string())
    });
    setup.chat.with_accounts(|accounts| {
        accounts.add(TwitchAccount {
            username: "other".to_owned(),
            user_id: "2".to_owned(),
            client_id: "c".to_owned(),
            oauth_token: "t2".to_owned(),
        });
        accounts.set_current("other");
    });
    let has_badge = || setup.chat.global_badges().get("vip", "1").is_some();
    until("badges", has_badge).await;
    let has_cheer = || channel.cheer_emotes().find("Cheer100").is_some();
    until("cheer emotes", has_cheer).await;
}

#[tokio::test]
async fn sends_messages_and_waits() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    let (mut read, mut write) = log_in(&setup.irc).await;
    read.send("@room-id=11;slow=30 :tmi.twitch.tv ROOMSTATE #chan")
        .await;
    until("room", || channel.room_id() == "11").await;

    channel.send_message("  hi   :smile: ");
    assert_eq!(write.line().await, "PRIVMSG #chan :hi 🙂");
    channel.send_message("again");
    until_shown(&channel, "You are sending messages too quickly.").await;

    let own = "@badges=vip/1;user-id=1;color=#010203;id=1 :me!me@me PRIVMSG #chan :hello all";
    read.send(own).await;
    until_shown(&channel, "hello all").await;
    assert!(channel.user_state().is_vip);
    // VIPs don't wait.
    assert_eq!(channel.send_wait(), "");
    write
        .send("@badges=;mod=0 :tmi.twitch.tv USERSTATE #chan")
        .await;
    until("role", || !channel.user_state().is_vip).await;
    read.send(&own.replace("vip/1", "")).await;
    until("wait", || !channel.send_wait().is_empty()).await;
    assert_eq!(setup.chat.own_color(), Some(Rgba::new(1, 2, 3, 255)));

    // Whispers are also shown in channels.
    write
        .send("@user-id=2;display-name=Other :other!o@o WHISPER me :psst")
        .await;
    until_shown(&channel, "psst").await;
    let whispers = &setup.chat.special_channels().whispers;
    let whisper = whispers.last_message().unwrap();
    assert!(whisper.flags.contains(MessageFlags::WHISPER));
    assert_eq!(setup.chat.last_whisperer(), "other");

    write
        .send(":tmi.twitch.tv NOTICE * :Login authentication failed")
        .await;
    until_shown(&channel, "Login").await;
    assert_eq!(*setup.host.expired.lock().unwrap(), ["me"]);
}

/// `Helix.cpp` `fetchStreams` and `fetchChannels`.
#[tokio::test]
async fn notices_an_expired_login_when_it_looks_up_streams() {
    let setup = setup().await;
    setup
        .http
        .set_handler(|target| match target.split('?').next() {
            Some("/streams") => HttpResponse::new(401, "application/json", "{}".to_owned()),
            _ => HttpResponse::new(200, "application/json", answer(target).to_string()),
        });
    let channel = setup.chat.open_channel("chan");
    let (mut read, _write) = log_in(&setup.irc).await;
    read.send("@room-id=11 :tmi.twitch.tv ROOMSTATE #chan")
        .await;
    until("room", || channel.room_id() == "11").await;
    let is_expired = || {
        setup
            .host
            .expired
            .lock()
            .unwrap()
            .iter()
            .any(|name| name == "me")
    };
    until("expired login", is_expired).await;
}

#[tokio::test]
async fn says_so_when_a_message_cannot_be_sent() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    let (_read, write) = log_in(&setup.irc).await;
    drop(write);
    // The next connection is there, but Twitch has not let it in yet.
    let mut write = setup.irc.accept().await;
    channel.send_message("hi");
    until_shown(&channel, "Your message was not sent").await;

    while !write.line().await.starts_with("USER ") {}
    write.send(":tmi.twitch.tv 001 me :Welcome, GLHF!").await;
    // The wait between two messages
    tokio::time::sleep(Duration::from_millis(1200)).await;
    channel.send_message("hi");
    // Not changed as a repeat would be: the first one never went out.
    assert_eq!(write.line().await, "PRIVMSG #chan :hi");
}

#[tokio::test]
async fn says_so_when_a_message_is_lost_with_the_connection() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    let (_read, mut write) = log_in(&setup.irc).await;
    write.send("@mod=1 :tmi.twitch.tv USERSTATE #chan").await;
    until("role", || channel.user_state().is_mod).await;

    // The message is accepted while the connection is already being replaced.
    setup.chat.connect();
    channel.send_message("hi");
    until_shown(&channel, "Your message may not have been sent").await;
    assert_eq!(write.line().await, "");
}

/// The channels that the user moderates, by their ID.
fn moderated(target: &str) -> HttpResponse {
    let name = match target.split_once("user_id=") {
        Some((_, "1")) => "chan",
        Some((_, "2")) => "second",
        _ => "",
    };
    let answer = match target.split('?').next() {
        Some("/moderation/channels") => json!({ "data": [{ "broadcaster_login": name }] }),
        _ => return nameless(target),
    };
    HttpResponse::new(200, "application/json", answer.to_string())
}

/// The usual answers, but without the name of the account that is logged in: it would be the
/// first one's, and the second one be taken for renamed.
fn nameless(target: &str) -> HttpResponse {
    let answer = match target {
        "/validate" => json!({ "scopes": [] }),
        _ => answer(target),
    };
    HttpResponse::new(200, "application/json", answer.to_string())
}

/// Also when reading without an account, where only the writing connection is replaced.
#[tokio::test]
async fn forgets_the_roles_of_the_account_before() {
    let setup = setup_with(None, ReadConnectionMode::Anonymous).await;
    setup.http.set_handler(moderated);
    let chat = &setup.chat;
    let first = chat.open_channel("chan");
    let second = chat.open_channel("second");
    let (_read, mut write) = log_in(&setup.irc).await;
    chat.connect();
    until("first role", || first.user_state().is_mod).await;
    assert!(!second.user_state().is_mod);
    let mut write = {
        while !write.line().await.is_empty() {}
        log_in(&setup.irc).await.1
    };
    write
        .send("@badges=vip/1,staff/1 :tmi.twitch.tv USERSTATE #second")
        .await;
    until("badges", || second.user_state().is_vip).await;
    assert!(second.user_state().is_staff);

    chat.with_accounts(|accounts| {
        accounts.add(TwitchAccount {
            username: "other".to_owned(),
            user_id: "2".to_owned(),
            client_id: "c".to_owned(),
            oauth_token: "t2".to_owned(),
        });
        accounts.set_current("other");
    });
    assert_eq!(first.user_state(), UserState::default());
    assert_eq!(second.user_state(), UserState::default());
    // Opened before the new list is there
    drop(first);
    assert!(!chat.open_channel("chan").user_state().is_mod);
    until("second role", || second.user_state().is_mod).await;
    assert!(!chat.open_channel("chan").user_state().is_mod);

    // The last role is gone.
    setup.http.set_handler(nameless);
    chat.connect();
    until("loss of the role", || !second.user_state().is_mod).await;
}

#[tokio::test]
async fn loads_what_it_missed_after_a_reconnect() {
    let setup = setup().await;
    let channel = setup.chat.open_channel("chan");
    let (mut read, _write) = log_in(&setup.irc).await;
    assert_eq!(read.line().await, "JOIN #chan");
    read.send(":me!me@me JOIN #chan").await;
    read.send("@room-id=11 :tmi.twitch.tv ROOMSTATE #chan")
        .await;
    until_shown(&channel, "from history").await;
    // "disconnected" is only replaced as the last line, so nothing may come after it
    for late in ["missing the following", "switched the active", "is live!"] {
        until_shown(&channel, late).await;
    }

    drop(read);
    until_shown(&channel, "disconnected").await;
    let mut read = setup.irc.accept_login().await;
    assert_eq!(read.line().await, "JOIN #chan");
    until_shown(&channel, "reconnected").await;
    assert!(!texts(&channel).contains(&"disconnected".to_owned()));
    read.send(":me!me@me JOIN #chan").await;
    until_shown(&channel, "while away").await;
}

#[tokio::test]
async fn logs_all_channels() {
    let setup = setup().await;
    setup.chat.open_channel("chan").add_system_message("one");
    let special = setup.chat.special_channels();
    special.mentions.add_system_message("two");
    let logged = setup.host.log.0.lock().unwrap().clone();
    let expected = [["chan", "twitch", "one"], ["/mentions", "twitch", "two"]];
    assert_eq!(logged, expected.map(|line| line.map(str::to_owned)));
}
