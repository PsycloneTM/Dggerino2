// SPDX-License-Identifier: MIT
//! Loading emotes and live updates, against local servers. Ported from
//! `tests/src/BttvLiveUpdates.cpp` and `tests/src/SeventvEventAPI.cpp`; other cases are new.
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chat_model::color::Rgba;
use chat_model::image_url::ImageUrl;
use chat_net::http_server::{HttpResponse, HttpServer};
use chat_net::{NetworkClient, SubscriptionGuard, WebSocketPool};
use emote_providers::images::MakeImages;
use emote_providers::seventv::paints::{Paint, PaintKind};
use emote_providers::seventv::{Platform, SeventvUser};
use emote_providers::{
    EmoteProviders, ProviderEvent, ProviderSettings, ProviderUrls, SeventvChannel,
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;

type Images = [ImageUrl; 3];
type Seen = mpsc::UnboundedReceiver<(usize, Value)>;
type Answers = Arc<dyn Fn(&Value) -> Vec<Value> + Send + Sync>;

/// Answers what clients say with `answers`, and passes it on.
async fn serve(answers: impl Fn(&Value) -> Vec<Value> + Send + Sync + 'static) -> (String, Seen) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}/", listener.local_addr().unwrap());
    let (sender, seen) = mpsc::unbounded_channel();
    let answers: Answers = Arc::new(answers);
    tokio::spawn(async move {
        for connection in 0..=usize::MAX {
            let (stream, _) = listener.accept().await.unwrap();
            let (sender, answers) = (sender.clone(), answers.clone());
            tokio::spawn(async move {
                let mut socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                while let Some(Ok(Message::Text(text))) = socket.next().await {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    for answer in answers(&message) {
                        let _ = socket.send(Message::text(answer.to_string())).await;
                    }
                    let _ = sender.send((connection, message));
                }
            });
        }
    });
    (url, seen)
}

async fn next<T>(seen: &mut mpsc::UnboundedReceiver<T>) -> T {
    let next = timeout(Duration::from_secs(5), seen.recv()).await;
    next.unwrap().unwrap()
}

fn urls(api: &str, bttv_events: &str, seventv_events: &str) -> ProviderUrls {
    ProviderUrls {
        bttv: format!("{api}/bttv"),
        bttv_events: bttv_events.to_owned(),
        ffz: format!("{api}/ffz"),
        seventv: format!("{api}/7tv"),
        seventv_events: seventv_events.to_owned(),
        chatterino_badges: format!("{api}/chatterino/badges"),
    }
}

type Events = mpsc::UnboundedReceiver<ProviderEvent<Images>>;

fn providers(
    urls: ProviderUrls,
    cache: Option<PathBuf>,
    settings: ProviderSettings,
) -> (Arc<EmoteProviders<Images>>, Events) {
    let network = NetworkClient::new_without_proxy().unwrap();
    let sockets = WebSocketPool::new("emotes").without_proxy();
    let make_images: MakeImages<Images> = Arc::new(|images| images);
    let runtime = Handle::current();
    let providers = EmoteProviders::new(
        network,
        &sockets,
        urls,
        cache,
        settings,
        &make_images,
        &runtime,
    );
    let (sender, events) = mpsc::unbounded_channel();
    providers.listen(move |event| {
        let _ = sender.send(event.clone());
    });
    (providers, events)
}

fn follow(providers: &EmoteProviders<Images>, user: &str, set: &str) -> Option<SubscriptionGuard> {
    providers.follow_seventv(&SeventvChannel {
        user_id: user.to_owned(),
        set_id: set.to_owned(),
        connection_index: 0,
    })
}

const UNUSED: &str = "ws://127.0.0.1:9/";

#[tokio::test]
async fn bttv_events() {
    let (url, mut seen) = serve(|message| {
        if message["name"] != "join_channel" {
            return Vec::new();
        }
        let channel = "twitch:1234567";
        let emote = json!({"id": "55898e122612142e6aaa935b", "code": "PepePls"});
        vec![
            json!({"name": "emote_create", "data": {"channel": channel, "emote": emote}}),
            json!({"name": "emote_update", "data": {"channel": channel, "emote": emote}}),
            json!({"name": "emote_update", "data": {"channel": "kick:1", "emote": emote}}),
            json!({"name": "emote_create", "data": {"channel": channel, "emote": {"id": "1"}}}),
            json!({"name": "lookup_user", "data": {
                "providerId": "77",
                "badge": {"url": "https://cdn.betterttv.net/pro.svg"},
            }}),
            json!({"name": "emote_delete",
                "data": {"channel": channel, "emoteId": "55898e122612142e6aaa935b"}}),
        ]
    })
    .await;
    let settings = ProviderSettings::default();
    let (providers, mut events) = providers(urls("", &url, UNUSED), None, settings);
    let subscription = providers.subscribe_channel(Platform::Twitch, "1234567", "Alien");
    let me = json!({"provider": "twitch", "providerId": "Alien", "channel": "twitch:1234567"});
    let broadcast = json!({"name": "broadcast_me", "data": me});
    let join = json!({"name": "join_channel", "data": {"name": "twitch:1234567"}});
    let said = [next(&mut seen).await.1, next(&mut seen).await.1];
    assert!(
        said.contains(&broadcast) && said.contains(&join),
        "{said:?}"
    );

    let mut emotes = Arc::default();
    let event = next(&mut events).await;
    let ProviderEvent::BttvAdded { channel_id, emote } = event else {
        panic!("{event:?}");
    };
    assert_eq!(channel_id, "1234567");
    let added = providers.add_bttv_emote(&mut emotes, &emote, "Streamer");
    assert_eq!(added.name.as_str(), "PepePls");
    assert_eq!(
        added.tooltip.as_str(),
        "PepePls<br>Channel BetterTTV Emote<br>By: Streamer"
    );
    let event = next(&mut events).await;
    assert!(
        matches!(event, ProviderEvent::BttvUpdated { .. }),
        "{event:?}"
    );
    let renamed = json!({"id": "55898e122612142e6aaa935b", "code": "PepePls2"});
    let (old, new) = providers
        .update_bttv_emote(&mut emotes, &renamed, "Streamer")
        .unwrap();
    assert_eq!(
        (old.name.as_str(), new.name.as_str()),
        ("PepePls", "PepePls2")
    );
    assert_eq!(emotes.0.len(), 1);
    let event = next(&mut events).await;
    let ProviderEvent::BttvRemoved { emote_id, .. } = event else {
        panic!("{event:?}");
    };
    let removed = providers.remove_bttv_emote(&mut emotes, &emote_id).unwrap();
    assert_eq!(removed.name.as_str(), "PepePls2");
    assert!(emotes.0.is_empty());

    let badges = providers.twitch_badges("77", &[]);
    assert_eq!(badges.len(), 1);
    assert_eq!(badges[0].emote.name.as_str(), "betterttv:pro");

    providers.send_bttv_activity("1234567", "Alien");
    assert_eq!(next(&mut seen).await.1, broadcast);
    drop(subscription);
    let part = json!({"name": "part_channel", "data": {"name": "twitch:1234567"}});
    assert_eq!(next(&mut seen).await, (0, part));
}

fn seventv_entry(id: &str, name: &str, state: &[&str]) -> Value {
    let file = |size: u32, format: &str| {
        json!({
            "name": format!("{size}x.{}", format.to_lowercase()),
            "static_name": format!("{size}x_static.{}", format.to_lowercase()),
            "width": 32 * size, "height": 32 * size, "format": format,
        })
    };
    let webp = [1, 2, 3, 4].map(|size| file(size, "WEBP"));
    let avif = [1, 2, 3, 4].map(|size| file(size, "AVIF"));
    let files = [webp, avif].concat();
    json!({
        "id": id, "name": name, "flags": 0,
        "data": {
            "name": "Chatterino", "flags": 0, "listed": true, "state": state,
            "owner": {"display_name": "nerixyz"},
            "tags": ["chat"],
            "host": {"url": format!("//cdn.7tv.app/emote/{id}"), "files": files},
        },
    })
}

const SET_A: &str = "60b39e943e203cc169dfc106";
const SET_B: &str = "60bca831e7ecd2f892c9b9ab";
const EMOTE: &str = "621d13967cc2d4e1953838ed";

fn dispatch(kind: &str, mut body: Value) -> Value {
    body["actor"] = json!({"display_name": "nerixyz"});
    json!({"op": 0, "d": {"type": kind, "body": body}})
}

#[tokio::test]
async fn seventv_events() {
    let (url, mut seen) = serve(|message| match message["d"]["type"].as_str() {
        Some("emote_set.update") => vec![
            json!({"op": 1, "d": {"heartbeat_interval": 1000}}),
            dispatch(
                "emote_set.update",
                json!({"id": SET_A,
                    "pushed": [{"key": "emotes", "value": seventv_entry(EMOTE, "Chatterinoge", &[])}],
                }),
            ),
            dispatch(
                "emote_set.update",
                json!({"id": SET_A, "updated": [{
                    "key": "emotes",
                    "old_value": {"id": EMOTE, "name": "Chatterinoge"},
                    "value": {"id": EMOTE, "name": "Chatterino"},
                }]}),
            ),
            dispatch(
                "emote_set.update",
                json!({"id": SET_A, "pulled": [
                    {"key": "emotes", "old_value": {"id": EMOTE, "name": "Chatterino"}},
                ]}),
            ),
        ],
        Some("user.update") => vec![dispatch(
            "user.update",
            json!({"id": SET_A, "updated": [{"key": "connections", "index": 0, "value": [
                {"key": "emote_set", "old_value": {"id": SET_A}, "value": {"id": SET_B}},
            ]}]}),
        )],
        _ => Vec::new(),
    })
    .await;
    let settings = ProviderSettings::default();
    let (providers, mut events) = providers(urls("", UNUSED, &url), None, settings);
    let set = follow(&providers, "", SET_A);
    assert_eq!(
        next(&mut seen).await.1,
        json!({"op": 35, "d": {"type": "emote_set.update", "condition": {"object_id": SET_A}}})
    );

    let mut emotes = Arc::default();
    let event = next(&mut events).await;
    let ProviderEvent::SeventvAdded(event) = event else {
        panic!("{event:?}");
    };
    assert_eq!((&*event.set_id, &*event.actor), (SET_A, "nerixyz"));
    let added = providers.add_seventv_emote(&mut emotes, &event).unwrap();
    assert_eq!(added.id.as_str(), EMOTE);
    assert_eq!(
        added.tooltip.as_str(),
        "Chatterinoge<br>Alias of Chatterino<br>Channel 7TV Emote<br>By: nerixyz"
    );
    let address = |size: u32| format!("https://cdn.7tv.app/emote/{EMOTE}/{size}x.avif");
    assert_eq!(
        added.images.clone().map(|image| image.url),
        [1, 2, 4].map(address)
    );
    assert_eq!(added.images[2].scale, 0.25);

    let event = next(&mut events).await;
    let ProviderEvent::SeventvRenamed(event) = event else {
        panic!("{event:?}");
    };
    assert_eq!(
        (&*event.old_name, &*event.name),
        ("Chatterinoge", "Chatterino")
    );
    let renamed = providers.rename_seventv_emote(&mut emotes, &event).unwrap();
    assert_eq!(renamed.base_name, None);
    assert_eq!(
        renamed.tooltip.as_str(),
        "Chatterino<br>Channel 7TV Emote<br>By: nerixyz"
    );
    let event = next(&mut events).await;
    let ProviderEvent::SeventvRemoved(event) = event else {
        panic!("{event:?}");
    };
    assert!(
        providers
            .remove_seventv_emote(&mut emotes, &event)
            .is_some()
    );
    assert!(emotes.0.is_empty());

    let user = follow(&providers, SET_A, "");
    let event = next(&mut events).await;
    let ProviderEvent::SeventvSetChanged(event) = event else {
        panic!("{event:?}");
    };
    assert_eq!((&*event.user_id, &*event.set_id), (SET_A, SET_B));
    assert_eq!((&*event.old_set_id, event.connection_index), (SET_A, 0));
    drop((set, user));
    let kinds = [
        next(&mut seen).await,
        next(&mut seen).await,
        next(&mut seen).await,
    ];
    let kinds = kinds.map(|(_, message)| message["op"].as_i64().unwrap());
    assert_eq!(kinds, [35, 36, 36]);
}

#[tokio::test]
async fn seventv_reconnects_without_heartbeats() {
    let hello = |_: &Value| vec![json!({"op": 1, "d": {"heartbeat_interval": 50}})];
    let (url, mut seen) = serve(hello).await;
    let settings = ProviderSettings::default();
    let (providers, _events) = providers(urls("", UNUSED, &url), None, settings);
    let _channel = follow(&providers, "", SET_A);
    assert_eq!(next(&mut seen).await.0, 0);
    assert_eq!(next(&mut seen).await.0, 1);
}

#[tokio::test]
async fn seventv_cosmetics_and_personal_emotes() {
    let user = json!({"username": "alien", "connections": [
        {"platform": "TWITCH", "id": "77", "username": "alien"},
        {"platform": "KICK", "id": "88", "username": "Alien"},
    ]});
    let entitle = move |kind: &str, id: &str, is_new: bool| {
        let event = if is_new {
            "entitlement.create"
        } else {
            "entitlement.delete"
        };
        dispatch(
            event,
            json!({"object": {"kind": kind, "ref_id": id, "user": user}}),
        )
    };
    let (url, _seen) = serve(move |message| {
        if message["d"]["type"] != "emote_set.*" {
            return Vec::new();
        }
        let files = seventv_entry("b1", "", &[])["data"]["host"].clone();
        let badge = json!({"id": "b1", "name": "NNYS 2024", "tooltip": "New year", "host": files});
        let paint = json!({
            "id": "p1", "name": "Paint", "function": "LINEAR_GRADIENT", "angle": 90,
            "repeat": false,
            "stops": [{"at": 0.5, "color": -16_776_961}, {"at": 0.5, "color": 65535}],
            "shadows": [{"x_offset": 1, "y_offset": 2, "radius": 0.5, "color": 255}],
        });
        let entry = seventv_entry(EMOTE, "Mine", &["PERSONAL"]);
        vec![
            dispatch(
                "cosmetic.create",
                json!({"object": {"kind": "BADGE", "data": badge}}),
            ),
            dispatch(
                "cosmetic.create",
                json!({"object": {"kind": "PAINT", "data": paint}}),
            ),
            entitle("BADGE", "b1", true),
            entitle("PAINT", "p1", true),
            dispatch(
                "emote_set.create",
                json!({"object": {"id": SET_B, "flags": 4}}),
            ),
            entitle("EMOTE_SET", SET_B, true),
            dispatch(
                "emote_set.update",
                json!({"id": SET_B,
                    "pushed": [{"key": "emotes", "value": entry}],
                }),
            ),
            entitle("BADGE", "b1", false),
            entitle("PAINT", "p1", false),
        ]
    })
    .await;
    let settings = ProviderSettings {
        animate_seventv_badges: false,
        allow_avif: false,
        ..ProviderSettings::default()
    };
    let (providers, mut events) = providers(urls("", UNUSED, &url), None, settings);
    // Looks at what is known when an event comes.
    let known = Arc::new(Mutex::new(Vec::new()));
    let (weak, log) = (Arc::downgrade(&providers), known.clone());
    providers.listen(move |_| {
        if let Some(providers) = weak.upgrade() {
            let badges = providers.twitch_badges("77", &[]);
            let paint = providers.paint(Platform::Kick, "alien");
            log.lock().unwrap().push((badges, paint));
        }
    });
    let _subscription = providers.subscribe_channel(Platform::Twitch, "1", "");
    let mut personal = None;
    for _ in 0..7 {
        match next(&mut events).await {
            ProviderEvent::PersonalEmotes { users, emotes } => personal = Some((users, emotes)),
            ProviderEvent::KickAccount { twitch_id, kick_id } => {
                assert_eq!((&*twitch_id, kick_id), ("77", 88));
            }
            ProviderEvent::PaintsChanged => {}
            event => panic!("{event:?}"),
        }
        if personal.is_some() {
            break;
        }
    }
    let (users, emotes) = personal.unwrap();
    assert_eq!(users.len(), 2);
    let id = "77".to_owned();
    let name = "alien".to_owned();
    assert_eq!(users[0], SeventvUser::Twitch { id, name });
    assert!(emotes.0.contains_key("Mine"));
    let emote = providers.twitch_personal_emote("77", "Mine").unwrap();
    assert!(emote.tooltip.as_str().contains("Personal 7TV Emote"));
    assert!(providers.kick_personal_emote(88, "Mine").is_some());
    assert!(providers.twitch_personal_emote("78", "Mine").is_none());

    // The paint is taken away last.
    assert!(matches!(
        next(&mut events).await,
        ProviderEvent::PaintsChanged
    ));
    assert!(providers.twitch_badges("77", &[]).is_empty());
    assert!(providers.paint(Platform::Twitch, "alien").is_none());
    let known = known.lock().unwrap();
    let (badges, paint) = &known[known.len() - 2];
    assert_eq!(badges[0].emote.name.as_str(), "7tv:NNYS 2024");
    assert!(badges[0].emote.images[0].url.ends_with("/1x_static.webp"));
    let paint: &Paint = paint.as_ref().unwrap();
    let PaintKind::Linear { stops, .. } = &paint.kind else {
        panic!("{paint:?}");
    };
    assert_eq!(stops[0].color, Rgba::new(255, 0, 0, 255));
    assert!(stops[1].position > stops[0].position);
    assert_eq!(stops[1].color, Rgba::new(0, 0, 255, 255));
}

fn api(target: &str) -> HttpResponse {
    let answer = match target {
        "/bttv/emotes/global" => {
            json!([{"id": "b1", "code": "SoSnowy"}, {"id": "b2", "code": "x"}])
        }
        "/bttv/users/twitch/1" => json!({
            "channelEmotes": [{"id": "b3", "code": "own"}],
            "sharedEmotes": [{"id": "b4", "code": "shared", "user": {"displayName": "Ann"}}],
        }),
        "/ffz/set/global" => json!({"default_sets": [3], "sets": {
            "3": {"id": 3, "emoticons": [{"id": 9, "name": "x", "urls": {"1": "//cdn.ffz/9/1"},
                "width": 20, "height": 30, "owner": {"display_name": "Bob"}}]},
            "4": {"id": 4, "emoticons": [{"id": 10, "name": "secret", "urls": {}}]},
        }}),
        "/ffz/badges/ids" => json!({
            "badges": [
                {"id": 1, "name": "dev", "title": "FFZ Developer", "color": "#FAAF19",
                    "urls": {"1": "http://cdn.ffz/b/1"}},
                {"id": 2, "name": "subwoofer", "title": "Subwoofer", "color": "#3B5998", "urls": {}},
            ],
            "users": {"1": [77]},
        }),
        "/ffz/room/id/1" => json!({
            "room": {
                "mod_urls": {"1": "//cdn.ffz/mod/1", "2": "//cdn.ffz/mod/2"},
                "vip_badge": null,
                "user_badge_ids": {"2": [77, "78"]},
            },
            "sets": {"5": {"id": 5, "emoticons": [{"id": 11, "name": "moves", "owner": null,
                "urls": {"1": "//cdn.ffz/11/1"}, "animated": {"1": "//cdn.ffz/11/a1"}}]}},
        }),
        "/7tv/emote-sets/global" => json!({"emotes": [seventv_entry("s1", "x", &[])]}),
        "/7tv/users/twitch/1" => json!({
            "user": {"id": "u1", "connections": [{"platform": "KICK"}, {"platform": "TWITCH"}]},
            "emote_set": {"id": SET_A, "emotes": [seventv_entry(EMOTE, "Chatterino", &[])]},
        }),
        "/7tv/users/twitch/77" => json!({"user": {
            "id": "u77", "emote_sets": [{"id": "a", "flags": 0}, {"id": "mine", "flags": 4},
                {"id": "event", "flags": 8}],
        }}),
        "/7tv/emote-sets/mine" => json!({"name": "Mine", "flags": 4, "emotes": [
            seventv_entry("s2", "approved", &["PERSONAL"]),
            seventv_entry("s3", "waiting", &[]),
        ]}),
        "/7tv/emote-sets/event" => json!({"name": "Event", "flags": 8, "emotes": [
            seventv_entry("s4", "festive", &["PERSONAL"]),
        ]}),
        "/chatterino/badges" => json!({"badges": [
            {"tooltip": "Chatterino Contributor", "image1": "https://c/1", "image2": "https://c/2",
                "image3": "https://c/3", "users": ["78"]},
        ]}),
        "/7tv/users/u77/presences" => json!({}),
        _ => return HttpResponse::new(404, "text/plain", "not found"),
    };
    HttpResponse::new(200, "application/json", answer.to_string())
}

#[tokio::test]
async fn loads_emotes_and_remembers_them() {
    let server = HttpServer::bind(0).await.unwrap();
    server.set_handler(api);
    let url = format!("http://{}", server.local_addr());
    let folder = std::env::temp_dir().join(format!("emote-providers-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let settings = ProviderSettings {
        bttv_live_updates: false,
        seventv_events: false,
        ..ProviderSettings::default()
    };
    let all = urls(&url, UNUSED, UNUSED);
    let (loaded, _) = providers(all.clone(), Some(folder.clone()), settings.clone());
    loaded.load_globals().await;
    assert!(loaded.global_emote("SoSnowy").unwrap().zero_width);
    assert!(loaded.global_emote("secret").is_none());
    // FrankerFaceZ comes first.
    let x = loaded.global_emote("x").unwrap();
    assert_eq!(x.tooltip.as_str(), "x<br>Global FFZ Emote<br>By: Bob");
    assert_eq!(
        x.home_page.as_str(),
        "https://www.frankerfacez.com/emoticon/9-x"
    );
    assert_eq!(x.images[0].url, "https://cdn.ffz/9/1");
    assert_eq!(x.images[0].expected_size, Some((20, 30)));
    assert_eq!(x.images[1].url, "");

    let got = Mutex::new(Vec::new());
    let keep = |emotes: Arc<chat_model::emote::EmoteMap<Images>>| got.lock().unwrap().push(emotes);
    let lines = loaded.load_bttv_channel("1", "Streamer", true, keep).await;
    assert_eq!(lines, ["BetterTTV channel emotes reloaded."]);
    let emotes = got.lock().unwrap().pop().unwrap();
    let tooltip = |name: &str| emotes.0[name].tooltip.as_str().to_owned();
    assert_eq!(
        tooltip("own"),
        "own<br>Channel BetterTTV Emote<br>By: Streamer"
    );
    assert_eq!(
        tooltip("shared"),
        "shared<br>Shared BetterTTV Emote<br>By: Ann"
    );

    let ffz = Mutex::new(None);
    let lines = loaded
        .load_ffz_channel("1", false, |channel| *ffz.lock().unwrap() = Some(channel))
        .await;
    assert!(lines.is_empty());
    let ffz = ffz.lock().unwrap().take().unwrap();
    assert_eq!(ffz.emotes.0["moves"].images[0].url, "https://cdn.ffz/11/a1");
    let badges = ffz.badges.unwrap();
    assert_eq!(badges.moderator.unwrap().tooltip.as_str(), "Moderator");
    assert!(badges.vip.is_none());
    let names = |user: &str| {
        let badges = loaded.twitch_badges(user, &badges.users[user]);
        let names = badges.iter().map(|badge| badge.emote.name.0.clone());
        names.collect::<Vec<_>>()
    };
    assert_eq!(names("77"), ["frankerfacez:dev", "frankerfacez:subwoofer"]);
    assert_eq!(
        names("78"),
        [
            "chatterino:Chatterino Contributor",
            "frankerfacez:subwoofer"
        ]
    );

    let seventv = Mutex::new(None);
    let keep = |emotes, channel| *seventv.lock().unwrap() = Some((emotes, channel));
    loaded
        .load_seventv_channel(Platform::Twitch, "1", false, keep)
        .await;
    let (emotes, channel) = seventv.lock().unwrap().take().unwrap();
    assert!(emotes.0.contains_key("Chatterino"));
    let channel = channel.unwrap();
    assert_eq!((&*channel.user_id, &*channel.set_id), ("u1", SET_A));
    assert_eq!(channel.connection_index, 1);

    let id = loaded.load_own_user(Platform::Twitch, "77").await;
    assert_eq!(id.as_deref(), Some("u77"));
    assert!(loaded.twitch_personal_emote("77", "approved").is_some());
    assert!(loaded.twitch_personal_emote("77", "waiting").is_none());
    assert!(loaded.twitch_personal_emote("77", "festive").is_some());
    assert!(
        loaded
            .send_seventv_activity(Platform::Twitch, "1", "u77")
            .await
            .is_ok()
    );

    // Unknown channels only matter if the user asked.
    for (manual, expected) in [
        (false, Vec::new()),
        (true, vec!["This channel has no 7TV channel emotes."]),
    ] {
        let lines = loaded
            .load_seventv_channel(Platform::Kick, "2", manual, |_, _| {})
            .await;
        assert_eq!(lines, expected);
    }

    // Without the server, the emotes from before are used.
    drop(server);
    let is_written = || folder.join("1.seventv").exists() && folder.join("1.betterttv").exists();
    while !is_written() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    let all = urls("http://127.0.0.1:9", UNUSED, UNUSED);
    let (offline, _) = providers(all, Some(folder.clone()), settings);
    offline.load_globals().await;
    assert!(offline.global_emote("SoSnowy").is_some());
    let count = Mutex::new(0);
    let lines = offline
        .load_bttv_channel("1", "Streamer", false, |emotes| {
            *count.lock().unwrap() += emotes.0.len();
        })
        .await;
    assert_eq!(*count.lock().unwrap(), 2);
    assert!(lines[0].starts_with("Failed to fetch BetterTTV channel emotes. (Error: "));
    assert_eq!(lines[1], "Using cached BetterTTV emotes as fallback.");
    std::fs::remove_dir_all(&folder).unwrap();
}
