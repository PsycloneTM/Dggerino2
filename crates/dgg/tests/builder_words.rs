// SPDX-License-Identifier: MIT
//! `appendWord` and `collectElements`. The C++ has no tests of its own for them.

use std::sync::Arc;

use chat_model::element::ElementKind;
use chat_model::element_flags::MessageElementFlags;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::font_style::FontStyle;
use chat_model::message_builder::MessageBuilder;
use dgg::assets::{BadgeAsset, DggAssets, EmoteAsset, FetchedAssets};
use dgg::builder::words::{
    EmoteFactory, EmoteUse, WordContext, WordPart, append_word, collect_elements,
};
use dgg::user::DggUser;
use emote_css::{DGG_CHAT_USER_ELEMENT, DggEmoteContext};

/// Knows one emoji; an emote is its name.
struct Factory;

impl EmoteFactory<()> for Factory {
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.as_str(), ()))
    }

    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.as_str(), ()))
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ()>> {
        let mut parts = Vec::new();
        for (i, piece) in text.split('🙂').enumerate() {
            if i != 0 {
                parts.push(WordPart::Emoji(Arc::new(Emote::new("🙂", ()))));
            }
            if !piece.is_empty() {
                parts.push(WordPart::Text(piece));
            }
        }
        parts
    }
}

fn assets() -> DggAssets {
    let mut assets = DggAssets::new();
    assets.apply(&FetchedAssets {
        emotes: Some(vec![serde_json::json!({
            "prefix": "PepeLaugh",
            "image": [{"url": "https://cdn.destiny.gg/emotes/a.png", "name": "a.png",
                       "mime": "image/png", "height": 32, "width": 32}],
        })]),
        ..FetchedAssets::default()
    });
    assets
}

/// (flags, text) of every element.
fn build(word: &str) -> Vec<(MessageElementFlags, String)> {
    let assets = assets();
    let user = DggUser::default();
    let ctx = WordContext {
        users: None,
        assets: &assets,
    };
    let emotes = EmoteUse {
        user: &user,
        context: DggEmoteContext::default(),
        factory: &Factory,
    };
    let mut builder = MessageBuilder::<(), ()>::new();
    append_word(
        &mut builder,
        word,
        false,
        &ctx,
        &emotes,
        FontStyle::ChatMedium,
        false,
    );
    builder
        .message()
        .elements
        .iter()
        .map(|element| {
            let text = match &element.kind {
                ElementKind::Emote { emote, .. } => emote.name.as_str().to_owned(),
                ElementKind::Text(data) => data.words.join(" "),
                ElementKind::Link { original, .. } => original.join(" "),
                other => format!("unexpected element {other:?}"),
            };
            (element.flags, text)
        })
        .collect()
}

#[test]
fn an_emote_word_is_an_emote() {
    assert_eq!(
        build("PepeLaugh"),
        [(MessageElementFlags::EMOTE, "PepeLaugh".to_owned())]
    );
}

#[test]
fn emoji_are_split_out_of_text() {
    assert_eq!(
        build("hi🙂"),
        [
            (MessageElementFlags::TEXT, "hi".to_owned()),
            (MessageElementFlags::EMOJI_ALL, "🙂".to_owned()),
        ]
    );
}

#[test]
fn a_link_with_an_emoji_stays_whole() {
    assert_eq!(build("https://destiny.gg/🙂").len(), 1);
}

#[test]
fn elements_are_emotes_links_and_chat_users() {
    let assets = assets();
    let ctx = WordContext {
        users: None,
        assets: &assets,
    };
    let elements = collect_elements(
        &["a", "PepeLaugh", "@abc.>@def", "destiny.gg", "b"],
        &DggUser::default(),
        &ctx,
    );
    assert_eq!(
        elements.names,
        [
            "PepeLaugh",
            DGG_CHAT_USER_ELEMENT,
            DGG_CHAT_USER_ELEMENT,
            ""
        ]
    );
    assert_eq!(elements.index_of_word, [-1, 0, 1, 3, -1]);
}
