// SPDX-License-Identifier: MIT
//! Port of `tests/src/EventSubMessages.cpp`.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::Arc;

use chat_images::bitmap::Bitmap;
use chat_images::image::{Image, ImagePtr};
use chat_images::image_set::ImageSet;
use chat_model::color::Rgba;
use chat_model::element::TimeOfDay;
use chat_model::enums::UsernameDisplayMode;
use chat_model::message_sink::TimeoutStackStyle;
use chat_net::{NetworkClient, WebSocketPool};
use chat_rules::highlights::Highlights;
use chat_rules::ignores::IgnorePhrase;
use common::{compare, time_of_day};
use emote_providers::images::MakeImages;
use emote_providers::{EmoteProviders, ProviderSettings, ProviderUrls};
use serde_json::{Value, json};
use tokio::runtime::Handle;
use twitch_chat::accounts::AccountManager;
use twitch_chat::host::{TwitchHost, TwitchSettings};
use twitch_chat::images::ImageUrl;
use twitch_chat::message_builder::{HighlightAlert, WordPart};
use twitch_chat::server::TwitchServer;
use twitch_chat::system_messages::Moderation;
use twitch_eventsub::Notification;
use twitch_helix::Helix;

struct Host;

impl TwitchHost<ImagePtr, ImageSet> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        time_of_day(timestamp_ms)
    }

    fn local_date(&self, _timestamp_ms: i64) -> (i64, String) {
        (0, String::new())
    }

    fn nickname(&self, _name: &str) -> Option<String> {
        None
    }

    fn custom_user_color(&self, _user_id: &str) -> Option<Rgba> {
        None
    }

    fn parse_emoji(&self, word: &str) -> Vec<WordPart<ImageSet>> {
        vec![WordPart::Text(word.to_owned())]
    }

    fn replace_short_codes(&self, text: &str) -> String {
        text.to_owned()
    }

    fn image_set(&self, _images: [ImageUrl; 3]) -> ImageSet {
        ImageSet::default()
    }

    fn shared_chat_icon(&self) -> ImageSet {
        ImageSet::default()
    }

    fn automod_icon(&self) -> ImageSet {
        let bitmap = Bitmap::new(1, 1, vec![0; 4]).unwrap();
        ImageSet::from_image(Image::from_bitmap(Arc::new(bitmap), 1.0))
    }

    fn gif(&self, _id: &str) -> ImageSet {
        ImageSet::default()
    }

    fn reply_button(&self) -> ImagePtr {
        Image::empty()
    }

    fn reply_thread_button(&self) -> ImagePtr {
        Image::empty()
    }

    fn highlights(&self) -> Arc<Highlights> {
        Arc::new(Highlights::new(None, &[], Vec::new()))
    }

    fn ignored_phrases(&self) -> Arc<[IgnorePhrase]> {
        Arc::new([])
    }

    fn alert(&self, _channel: &str, _alert: &HighlightAlert) {}
}

fn server() -> Arc<TwitchServer<ImagePtr, ImageSet>> {
    let network = NetworkClient::new_without_proxy().unwrap();
    let make_images: MakeImages<ImageSet> = Arc::new(|_| ImageSet::default());
    let providers = EmoteProviders::new(
        network.clone(),
        &WebSocketPool::new("emotes"),
        ProviderUrls::new(""),
        None,
        ProviderSettings::default(),
        &make_images,
        &Handle::current(),
    );
    let helix = Helix::new(network.clone());
    let builder = Moderation {
        style: TimeoutStackStyle::default(),
        time_of_day,
    };
    let mut settings = TwitchSettings::default();
    settings.lines.message.username_display_mode = UsernameDisplayMode::UsernameAndLocalizedName;
    let accounts = AccountManager::load(&json!({}));
    let (host, builder) = (Arc::new(Host), Arc::new(builder));
    TwitchServer::new(host, builder, network, helix, providers, settings, accounts)
}

/// `channel-moderate` as `channel.moderate`.
fn subscription(directory: &str) -> &'static str {
    match directory {
        "automod-message-hold" => "automod.message.hold",
        "automod-message-update" => "automod.message.update",
        "channel-ban" => "channel.ban",
        "channel-chat-user-message-hold" => "channel.chat.user_message_hold",
        "channel-chat-user-message-update" => "channel.chat.user_message_update",
        "channel-moderate" => "channel.moderate",
        "channel-suspicious-user-message" => "channel.suspicious_user.message",
        "channel-suspicious-user-update" => "channel.suspicious_user.update",
        other => unreachable!("{other}"),
    }
}

#[tokio::test]
async fn snapshots() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/EventSub"
    );
    let (mut passed, mut failures) = (0, Vec::new());
    for directory in std::fs::read_dir(dir).unwrap() {
        let directory = directory.unwrap();
        let kind = directory.file_name().into_string().unwrap();
        for entry in std::fs::read_dir(directory.path()).unwrap() {
            let path = entry.unwrap().path();
            let snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let events = match &snapshot["input"] {
                Value::Array(events) => events.clone(),
                event => vec![event.clone()],
            };
            let server = server();
            let channel = server.open_channel("pajlada");
            for event in events {
                let time = event["__timestamp"].as_str();
                let message = json!({
                    "metadata": {
                        "message_timestamp": time.unwrap_or("2024-05-14T12:31:47.995298776Z"),
                        "subscription_type":
                            subscription(event["__subscription"].as_str().unwrap_or(&kind)),
                    },
                    "payload": { "event": event },
                });
                // Nothing ever asks for the other events.
                match Notification::parse(&message) {
                    Some(notification) => server.handle_event(&notification),
                    None => assert_eq!(kind, "channel-ban"),
                }
            }
            match compare(&snapshot["output"], &channel.message_snapshot()) {
                None => passed += 1,
                Some(difference) => failures.push(format!("{}: {difference}", path.display())),
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert_eq!(passed, 82);
}
