// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/MessageElement` has no C++ tests. These cover the data side; layout and painting
//! belong to `chat-layout`.

use std::sync::Arc;

use chat_model::color::{MessageColor, Rgba};
use chat_model::element::{BadgeVariant, ElementKind, LayeredEmote, MessageElement, TimeOfDay};
use chat_model::element_flags::MessageElementFlags as F;
use chat_model::emote::{Emote, EmotePtr};
use chat_model::font_style::FontStyle;
use chat_model::link::{Link, LinkType};

type El = MessageElement<u8, u32>;

fn emote(name: &str, tooltip: &str) -> EmotePtr<u32> {
    let mut e = Emote::new(name, 0u32);
    e.tooltip = tooltip.into();
    Arc::new(e)
}

fn text(s: &str) -> El {
    El::text(s, F::TEXT, MessageColor::Text, FontStyle::ChatMedium)
}

fn words(el: &El) -> Vec<String> {
    match &el.kind {
        ElementKind::Text(d) | ElementKind::SingleLineText(d) => d.words.clone(),
        ElementKind::Mention { text, .. } | ElementKind::Link { text, .. } => text.words.clone(),
        other => panic!("not a text element: {other:?}"),
    }
}

#[test]
fn text_is_split_on_single_spaces_keeping_empty_words() {
    assert_eq!(words(&text("a b c")), ["a", "b", "c"]);
    assert_eq!(words(&text("a  b")), ["a", "", "b"]);
    assert_eq!(words(&text("")), [""]);
    assert_eq!(words(&text(" a")), ["", "a"]);
}

#[test]
fn text_from_words_keeps_the_words_as_given() {
    let el = El::text_from_words(vec![], F::TEXT, MessageColor::Text, FontStyle::ChatMedium);
    assert!(words(&el).is_empty());
    let el = El::text_from_words(
        vec!["x".into(), "y".into()],
        F::TEXT,
        MessageColor::Text,
        FontStyle::ChatMedium,
    );
    assert_eq!(words(&el), ["x", "y"]);
}

#[test]
fn new_elements_have_the_c_plus_plus_defaults() {
    let el = text("hi");
    assert!(el.trailing_space);
    assert!(!el.exhaustive_flags);
    assert!(el.tooltip.is_empty());
    assert_eq!(el.link, Link::default());
    assert_eq!(el.flags, F::TEXT);
}

#[test]
fn matches_flags_any_or_all() {
    let mut el = El::image(0, F::BADGE_VANITY | F::MODERATOR_TOOLS);
    assert!(el.matches_flags(F::BADGE_VANITY));
    assert!(el.matches_flags(F::MODERATOR_TOOLS | F::TEXT));
    assert!(!el.matches_flags(F::TEXT));
    assert!(!el.matches_flags(F::empty()));

    el.exhaustive_flags = true;
    assert!(el.matches_flags(F::BADGE_VANITY | F::MODERATOR_TOOLS));
    assert!(el.matches_flags(F::all()));
    assert!(!el.matches_flags(F::BADGE_VANITY));
}

#[test]
fn builders_chain_and_set_fields() {
    let mut el = text("hi");
    el.set_tooltip("tip")
        .set_trailing_space(false)
        .add_flags(F::MENTION)
        .set_link(Link::new(LinkType::InsertText, "x"));
    assert_eq!(el.tooltip, "tip");
    assert!(!el.trailing_space);
    assert_eq!(el.flags, F::TEXT | F::MENTION);
    assert_eq!(el.link(), Link::new(LinkType::InsertText, "x"));
}

#[test]
fn append_text_extends_text_like_elements_only() {
    let mut el = text("a b");
    el.append_text("c d");
    assert_eq!(words(&el), ["a", "b", "c", "d"]);

    let mut single = El::single_line_text("a", F::TEXT, MessageColor::Text, FontStyle::ChatMedium);
    single.append_text("b");
    assert_eq!(words(&single), ["a", "b"]);

    let mut image = El::image(1, F::MISC);
    let before = image.clone();
    image.append_text("ignored");
    assert_eq!(image, before);
}

#[test]
fn image_opacity_defaults_to_one_and_only_applies_to_images() {
    let mut image = El::image(1, F::MISC);
    assert!(
        matches!(image.kind, ElementKind::Image { opacity, .. } if (opacity - 1.0).abs() < f64::EPSILON)
    );
    image.set_opacity(0.25);
    assert!(
        matches!(image.kind, ElementKind::Image { opacity, .. } if (opacity - 0.25).abs() < f64::EPSILON)
    );

    let mut t = text("a");
    let before = t.clone();
    t.set_opacity(0.5);
    assert_eq!(t, before);
}

#[test]
fn link_element_defaults() {
    let el = El::link_text(
        "example.com",
        "Example.com",
        "https://Example.com",
        F::TEXT,
        MessageColor::Link,
        FontStyle::ChatMedium,
    );
    // the words start as one empty word, like the C++
    assert_eq!(words(&el), [""]);
    assert_eq!(el.tooltip, "Example.com");
    assert_eq!(el.link(), Link::new(LinkType::Url, "https://Example.com"));
    let ElementKind::Link {
        lowercase,
        original,
        full_url,
        ..
    } = &el.kind
    else {
        panic!("not a link");
    };
    assert_eq!(lowercase, &["example.com"]);
    assert_eq!(original, &["Example.com"]);
    assert_eq!(full_url, "https://Example.com");
}

#[test]
fn open_url_overrides_the_link_target_of_link_elements_only() {
    let mut el = El::link_text(
        "a",
        "a",
        "https://a.example",
        F::TEXT,
        MessageColor::Link,
        FontStyle::ChatMedium,
    );
    el.set_open_url("https://b.example");
    assert_eq!(el.link(), Link::new(LinkType::Url, "https://b.example"));

    let mut t = text("a");
    let before = t.clone();
    t.set_open_url("https://b.example");
    assert_eq!(t, before);
}

#[test]
fn set_link_does_not_override_a_link_elements_url() {
    let mut el = El::link_text(
        "a",
        "a",
        "https://a.example",
        F::TEXT,
        MessageColor::Link,
        FontStyle::ChatMedium,
    );
    el.set_link(Link::new(LinkType::InsertText, "x"));
    assert_eq!(el.link(), Link::new(LinkType::Url, "https://a.example"));
}

#[test]
fn mention_links_to_the_user_info() {
    let el = El::mention(
        "Forsen",
        "forsen",
        MessageColor::Text,
        MessageColor::Text,
        F::TEXT | F::MENTION,
        FontStyle::ChatMedium,
    );
    assert_eq!(el.link(), Link::new(LinkType::UserInfo, "forsen"));
    assert_eq!(words(&el), ["Forsen"]);
}

#[test]
fn mention_without_a_login_has_no_link() {
    let el = El::mention(
        "Forsen",
        "",
        MessageColor::Text,
        MessageColor::Text,
        F::TEXT | F::MENTION,
        FontStyle::ChatMedium,
    );
    assert!(!el.link().is_valid());
}

#[test]
fn mention_colour_falls_back_when_the_user_has_none() {
    let fallback = MessageColor::System;
    let el = El::mention_with_optional_color("A", "a", fallback, None);
    let ElementKind::Mention {
        fallback_color,
        user_color,
        ..
    } = &el.kind
    else {
        panic!("not a mention");
    };
    assert_eq!(*fallback_color, fallback);
    assert_eq!(*user_color, fallback);
    assert_eq!(el.flags, F::TEXT | F::MENTION);

    let rgba = Rgba::new(1, 2, 3, 4);
    let el = El::mention_with_optional_color("A", "a", fallback, Some(rgba));
    let ElementKind::Mention { user_color, .. } = &el.kind else {
        panic!("not a mention");
    };
    assert_eq!(*user_color, MessageColor::Custom(rgba));
}

#[test]
fn emote_and_badge_take_the_emotes_tooltip() {
    let e = emote("Kappa", "Kappa tip");
    let el = El::emote(Arc::clone(&e), F::EMOTE, MessageColor::Text);
    assert_eq!(el.tooltip, "Kappa tip");
    assert!(matches!(
        el.kind,
        ElementKind::Emote {
            gigantified: false,
            ..
        }
    ));

    let badge = El::badge(e, F::BADGE_VANITY, BadgeVariant::Mod);
    assert_eq!(badge.tooltip, "Kappa tip");
}

#[test]
fn gigantified_only_applies_to_emotes() {
    let mut el = El::emote(emote("A", ""), F::EMOTE, MessageColor::Text);
    el.set_gigantified(true);
    assert!(matches!(
        el.kind,
        ElementKind::Emote {
            gigantified: true,
            ..
        }
    ));
    el.set_gigantified(false);
    assert!(matches!(
        el.kind,
        ElementKind::Emote {
            gigantified: false,
            ..
        }
    ));

    let mut t = text("a");
    let before = t.clone();
    t.set_gigantified(true);
    assert_eq!(t, before);
}

#[test]
fn timestamp_always_has_the_timestamp_flag() {
    let time = TimeOfDay {
        hour: 13,
        minute: 37,
        second: 0,
    };
    assert_eq!(El::timestamp(time, F::empty()).flags, F::TIMESTAMP);
    assert_eq!(
        El::timestamp(time, F::HEADER_TIMESTAMP).flags,
        F::TIMESTAMP | F::HEADER_TIMESTAMP
    );
}

#[test]
fn fixed_flag_constructors() {
    assert_eq!(El::twitch_moderation().flags, F::MODERATOR_TOOLS);
    assert_eq!(El::reply_curve().flags, F::REPLIED_MESSAGE);
    assert_eq!(El::twitch_gif(0, String::new()).flags, F::TWITCH_GIF);
    assert_eq!(El::linebreak(F::MISC).flags, F::MISC);
    assert_eq!(El::scaling_image(0, F::MISC, "c".into()).flags, F::MISC);
}

#[test]
fn type_names_match_the_cpp_constants() {
    let e = emote("A", "");
    let cases: Vec<(El, &str)> = vec![
        (El::image(0, F::MISC), "image"),
        (
            El::circular_image(0, 1, Rgba::default(), F::MISC),
            "circular-image",
        ),
        (text("a"), "text"),
        (
            El::single_line_text("a", F::TEXT, MessageColor::Text, FontStyle::ChatMedium),
            "single-line-text",
        ),
        (
            El::link_text(
                "a",
                "a",
                "a",
                F::TEXT,
                MessageColor::Link,
                FontStyle::ChatMedium,
            ),
            "link",
        ),
        (
            El::mention(
                "a",
                "a",
                MessageColor::Text,
                MessageColor::Text,
                F::TEXT,
                FontStyle::ChatMedium,
            ),
            "mention",
        ),
        (
            El::emote(Arc::clone(&e), F::EMOTE, MessageColor::Text),
            "emote",
        ),
        (
            El::layered_emote(vec![], F::EMOTE, MessageColor::Text),
            "layered-emote",
        ),
        (
            El::badge(Arc::clone(&e), F::BADGES, BadgeVariant::Plain),
            "badge",
        ),
        (
            El::badge(Arc::clone(&e), F::BADGES, BadgeVariant::Mod),
            "mod-badge",
        ),
        (
            El::badge(Arc::clone(&e), F::BADGES, BadgeVariant::Vip),
            "vip-badge",
        ),
        (
            El::badge(e, F::BADGES, BadgeVariant::Ffz(Rgba::default())),
            "ffz-badge",
        ),
        (El::timestamp(TimeOfDay::default(), F::empty()), "timestamp"),
        (El::twitch_moderation(), "twitch-moderation"),
        (El::linebreak(F::MISC), "linebreak"),
        (
            El::scaling_image(0, F::MISC, String::new()),
            "scaling-image",
        ),
        (El::twitch_gif(0, String::new()), "scaling-image"),
        (El::reply_curve(), "reply-curve"),
    ];
    for (el, name) in cases {
        assert_eq!(el.type_name(), name);
    }
}

fn layer(e: &EmotePtr<u32>) -> LayeredEmote<u32> {
    LayeredEmote {
        ptr: Arc::clone(e),
        flags: F::EMOTE,
    }
}

#[test]
fn layered_tooltip_joins_the_distinct_tooltips() {
    let a = emote("A", "tip A");
    let b = emote("B", "tip B");
    let same_tip = emote("C", "tip A");

    let el = El::layered_emote(
        vec![layer(&a), layer(&b), layer(&same_tip)],
        F::EMOTE,
        MessageColor::Text,
    );
    assert_eq!(el.tooltip, "tip A\ntip B");
}

#[test]
fn adding_a_layer_refreshes_the_tooltip() {
    let a = emote("A", "tip A");
    let b = emote("B", "tip B");
    let mut el = El::layered_emote(vec![layer(&a)], F::EMOTE, MessageColor::Text);
    assert_eq!(el.tooltip, "tip A");
    el.add_emote_layer(layer(&b));
    assert_eq!(el.tooltip, "tip A\ntip B");

    let ElementKind::LayeredEmote { emotes, .. } = &el.kind else {
        panic!("not layered");
    };
    assert_eq!(emotes.len(), 2);

    // no effect on other kinds
    let mut t = text("a");
    let before = t.clone();
    t.add_emote_layer(layer(&a));
    assert_eq!(t, before);
}

#[test]
fn layered_helpers_copy_string_and_unique() {
    let a = emote("A", "x");
    let b = emote("B", "x");
    let layers = vec![layer(&a), layer(&b), layer(&a)];

    assert_eq!(LayeredEmote::copy_string_of(&layers), "A B A");
    assert_eq!(LayeredEmote::<u32>::copy_string_of(&[]), "");

    let unique = LayeredEmote::unique(&layers);
    assert_eq!(unique.len(), 2, "same shared emote is kept once");
    assert!(Arc::ptr_eq(&unique[0].ptr, &a));
    assert!(Arc::ptr_eq(&unique[1].ptr, &b));

    // equal but separately allocated emotes are different layers, as in the C++ pointer compare
    let twin = Arc::new((*a).clone());
    assert_eq!(LayeredEmote::unique(&[layer(&a), layer(&twin)]).len(), 2);
}

#[test]
fn clone_is_equal_and_independent() {
    let mut el = text("a b");
    el.set_tooltip("tip");
    let mut copy = el.clone();
    assert_eq!(copy, el);
    copy.append_text("c");
    assert_ne!(copy, el);
    assert_eq!(words(&el), ["a", "b"]);
}
