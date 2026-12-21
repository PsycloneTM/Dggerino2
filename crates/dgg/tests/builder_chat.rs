// SPDX-License-Identifier: MIT
//! `makeChatMessage`. The C++ has no tests of its own for it.

use std::sync::Arc;

use chat_model::color::Rgba;
use chat_model::element::{ElementKind, TimeOfDay};
use chat_model::emote::{Emote, EmotePtr};
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use dgg::account::DggAccount;
use dgg::assets::{BadgeAsset, DggAssets, EmoteAsset};
use dgg::builder::chat::{
    ChatContext, ChatHost, Highlight, HighlightAlert, HighlightArgs, make_chat_message,
};
use dgg::builder::words::{EmoteFactory, WordContext, WordPart};
use dgg::message::DggChatMessage;
use dgg::user::DggUser;

struct Factory;

impl EmoteFactory<()> for Factory {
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

/// Highlights everything.
struct Host;

impl ChatHost<(), ()> for Host {
    fn time_of_day(&self, _: i64) -> TimeOfDay {
        TimeOfDay::default()
    }

    fn nickname(&self, _: &str) -> Option<String> {
        None
    }

    fn check_highlights(&self, _: &Message<(), ()>, _: HighlightArgs) -> Option<Highlight> {
        Some(Highlight {
            color: Some(Rgba::new(1, 2, 3, 4)),
            show_in_mentions: true,
            alert: HighlightAlert {
                sound: None,
                window_alert: true,
            },
        })
    }
}

fn build(msg: &DggChatMessage, backlog: bool) -> (Message<(), ()>, HighlightAlert) {
    let assets = DggAssets::new();
    let account = DggAccount::anonymous();
    make_chat_message(
        msg,
        backlog,
        &ChatContext {
            words: WordContext {
                users: None,
                assets: &assets,
            },
            account: &account,
            factory: &Factory,
            host: &Host,
        },
    )
}

fn texts(message: &Message<(), ()>) -> Vec<String> {
    message
        .elements
        .iter()
        .filter_map(|element| match &element.kind {
            ElementKind::Text(data) => Some(data.words.join(" ")),
            _ => None,
        })
        .collect()
}

fn line() -> DggChatMessage {
    DggChatMessage {
        user: DggUser {
            nick: "Alice".to_owned(),
            ..DggUser::default()
        },
        text: "  hello   there ".to_owned(),
        ..DggChatMessage::default()
    }
}

#[test]
fn a_chat_line() {
    let (message, alert) = build(&line(), false);
    assert_eq!(texts(&message)[1..], ["Alice:", "hello there"]);
    assert_eq!(message.message_text, "hello there");
    assert_eq!(message.search_text, "alice Alice: hello there");
    assert!(message.flags.contains(MessageFlags::HIGHLIGHTED));
    assert!(message.flags.contains(MessageFlags::SHOW_IN_MENTIONS));
    assert!(alert.window_alert);
}

#[test]
fn backlog_is_coloured_but_silent() {
    let (message, alert) = build(&line(), true);
    assert!(message.flags.contains(MessageFlags::RECENT_MESSAGE));
    assert!(message.flags.contains(MessageFlags::HIGHLIGHTED));
    assert_eq!(alert, HighlightAlert::default());
}

#[test]
fn a_sent_whisper_is_private_and_not_highlighted() {
    let msg = DggChatMessage {
        is_whisper: true,
        whisper_target: "Bob".to_owned(),
        ..line()
    };
    let (message, _) = build(&msg, false);
    assert_eq!(texts(&message)[1..], ["Alice", "->", "Bob:", "hello there"]);
    assert!(message.flags.contains(MessageFlags::DO_NOT_LOG));
    assert!(!message.flags.contains(MessageFlags::HIGHLIGHTED));
}
