// SPDX-License-Identifier: MIT
//! The X post and Vestaboard cards. The C++ has no tests of its own for them.

use std::sync::Arc;

use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::emote::{Emote, EmotePtr};
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use dgg::account::DggAccount;
use dgg::assets::{BadgeAsset, DggAssets, EmoteAsset};
use dgg::builder::chat::{ChatContext, ChatHost, Highlight, HighlightArgs};
use dgg::builder::combo::{ImageFactory, LineImage};
use dgg::builder::vestaboard::make_vestaboard_message;
use dgg::builder::words::{EmoteFactory, WordContext, WordPart};
use dgg::builder::xpost::make_xpost_message;
use dgg::message::{parse_vestaboard, parse_xpost};
use serde_json::json;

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

/// The words of every text, mention, image and line break.
fn pieces(message: &Message<(), ()>) -> Vec<String> {
    message
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Text(data) | ElementKind::Mention { text: data, .. } => {
                Some(data.words.join(" "))
            }
            ElementKind::Linebreak => Some("\n".to_owned()),
            ElementKind::Image { .. } => Some("(board)".to_owned()),
            _ => None,
        })
        .collect()
}

#[allow(clippy::unwrap_used)]
fn vestaboard(name: &str, payload: serde_json::Value) -> Message<(), ()> {
    let board = parse_vestaboard(name, &payload, 0).unwrap();
    with_context(|ctx| make_vestaboard_message(&board, false, ctx, &App)).0
}

#[test]
fn a_new_design_in_the_lead() {
    let message = vestaboard(
        "VESTABOARD_LEAD",
        json!({
            "submitter": "Bob",
            "total": 123_450,
            "isNewDesign": true,
            "characters": [[8, 9]],
            "contributors": [
                {"name": "Bob", "amountCents": 100},
                {"name": "Al", "amountCents": 50},
            ],
        }),
    );
    assert_eq!(
        pieces(&message),
        [
            "Bob",
            "took the lead with a new design · $1,234.50",
            "\n",
            "\n",
            "(board)",
            "\n",
            "Top contributors:",
            "Bob",
            "$1.00",
            "·",
            "Al",
            "$0.50",
            "\n",
            "Think you can top it? Fund a challenger or submit your own.",
            "Visit the Auction",
        ]
    );
    assert_eq!(
        message.message_text,
        "Bob took the lead with a new design · $1,234.50"
    );
    assert!(message.flags.contains(MessageFlags::DGG_VESTABOARD));
    assert!(!message.flags.contains(MessageFlags::SYSTEM));
}

#[test]
fn a_contribution_and_an_empty_hour() {
    let funded = vestaboard(
        "VESTABOARD_LEAD",
        json!({"submitter": "Bob", "artist": "Al", "total": 500, "isNewDesign": false}),
    );
    assert_eq!(
        funded.message_text,
        "Bob funded Al 's design into the lead · $5.00"
    );
    let empty = vestaboard("VESTABOARD_HOURLY", json!({}));
    assert_eq!(empty.message_text, "No designs on the Vestaboard yet");
    assert!(
        pieces(&empty).contains(&"Be the first. Submit a design to claim the board.".to_owned())
    );
}

#[allow(clippy::unwrap_used)]
fn xpost(payload: serde_json::Value) -> Message<(), ()> {
    let post = parse_xpost(&payload, 0).unwrap();
    with_context(|ctx| make_xpost_message(&post, false, ctx)).0
}

#[test]
fn a_post_with_text_and_a_link() {
    let message = xpost(json!({
        "handle": "destiny",
        "text": "hello  there",
        "url": "https://x.com/destiny/status/1",
    }));
    assert_eq!(
        pieces(&message),
        [
            "@destiny",
            "posted on X",
            "\n",
            "hello there",
            "View Post on X"
        ]
    );
    assert_eq!(message.message_text, "hello there");
    assert_eq!(message.search_text, "@destiny posted on X hello there");
    assert!(message.flags.contains(MessageFlags::DGG_X_POST));
}
