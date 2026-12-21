// SPDX-License-Identifier: MIT
//! Death lines, site events and broadcasts. The C++ has no tests of its own for them.

use std::sync::Arc;

use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::emote::{Emote, EmotePtr};
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use dgg::account::DggAccount;
use dgg::assets::{BadgeAsset, DggAssets, EmoteAsset};
use dgg::builder::chat::{ChatContext, ChatHost, Highlight, HighlightArgs};
use dgg::builder::combo::{ImageFactory, LineImage};
use dgg::builder::death::make_death_message;
use dgg::builder::event::{make_broadcast_message, make_event_message};
use dgg::builder::words::{EmoteFactory, WordContext, WordPart};
use dgg::message::{DggDeath, DggSiteEvent, parse_site_event};
use dgg::site_images::SiteImages;
use dgg::user::DggUser;

struct App;

impl EmoteFactory<()> for App {
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.as_str(), ()))
    }

    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.as_str(), ()))
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ()>> {
        vec![WordPart::Text(text)]
    }
}

impl ImageFactory<()> for App {
    fn image(&self, _: &LineImage) {}
}

impl ChatHost<(), ()> for App {
    fn time_of_day(&self, _: i64) -> TimeOfDay {
        TimeOfDay::default()
    }

    fn nickname(&self, _: &str) -> Option<String> {
        None
    }

    fn check_highlights(&self, _: &Message<(), ()>, _: HighlightArgs) -> Option<Highlight> {
        None
    }
}

fn with_context<T>(run: impl FnOnce(&ChatContext<'_, (), ()>) -> T) -> T {
    let assets = DggAssets::new();
    let account = DggAccount::anonymous();
    run(&ChatContext {
        words: WordContext {
            users: None,
            assets: &assets,
        },
        account: &account,
        factory: &App,
        host: &App,
    })
}

/// The words of every text, mention and line break.
fn texts(message: &Message<(), ()>) -> Vec<String> {
    message
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Text(data) | ElementKind::Mention { text: data, .. } => {
                Some(data.words.join(" "))
            }
            ElementKind::Linebreak => Some("\n".to_owned()),
            _ => None,
        })
        .collect()
}

#[allow(clippy::unwrap_used)]
fn event(name: &str, json: serde_json::Value) -> DggSiteEvent {
    parse_site_event(name, &json, 0).unwrap()
}

#[test]
fn a_death_line() {
    let death = DggDeath {
        user: DggUser {
            nick: "Bob".to_owned(),
            ..DggUser::default()
        },
        cause: "fell over".to_owned(),
        ..DggDeath::default()
    };
    let message =
        with_context(|ctx| make_death_message(&death, false, ctx, &SiteImages::default(), &App));
    assert_eq!(texts(&message), ["Bob", "fell", "over"]);
    assert_eq!(message.message_text, "Bob fell over");
    assert!(
        message
            .flags
            .contains(MessageFlags::SYSTEM | MessageFlags::MODERATION_ACTION)
    );
}

#[test]
fn a_donation_without_a_message_is_a_system_line() {
    let donation = event(
        "DONATION",
        serde_json::json!({"user": {"nick": "Bob"}, "amount": 123456}),
    );
    let (message, _) = with_context(|ctx| make_event_message(&donation, false, ctx));
    assert_eq!(message.message_text, "Bob donated $1,234.56");
    assert!(
        message
            .flags
            .contains(MessageFlags::SYSTEM | MessageFlags::DGG_DONATION)
    );
}

#[test]
fn a_spotlight_has_a_header_above_the_message() {
    let spotlight = event(
        "SPOTLIGHT",
        serde_json::json!({"user": {"nick": "Bob"}, "data": "hi", "spotlightedBy": "Mod"}),
    );
    let (message, _) = with_context(|ctx| make_event_message(&spotlight, false, ctx));
    assert_eq!(texts(&message), ["Spotlighted", "\n", "Bob:", "hi"]);
    assert_eq!(message.search_text, "Bob spotlighted by Mod bob: hi");
}

#[test]
fn a_broadcast_names_its_sender() {
    let user = DggUser {
        nick: "Alice".to_owned(),
        ..DggUser::default()
    };
    let (message, _) = with_context(|ctx| make_broadcast_message(0, &user, "hello all", true, ctx));
    assert_eq!(texts(&message), ["Broadcast", "\n", "Alice:", "hello all"]);
    assert_eq!(message.search_text, "Alice: hello all");
    assert!(message.flags.contains(MessageFlags::DGG_BROADCAST));
}
