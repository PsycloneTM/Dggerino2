// SPDX-License-Identifier: MIT
//! `tests/src/InputCompletion.cpp`: the cases that need no emoji data.

use chat_rules::completion::{
    EmoteItem, TabSettings, UserItem, classic_tab_emotes, matching_users, smart_emotes,
    smart_tab_emotes, tab_completions,
};

/// The global emotes of the C++ fixture: BetterTTV, FrankerFaceZ, then 7TV.
const NAMES: [&str; 18] = [
    "FeelsGoodMan",
    "FeelsBadMan",
    "FeelsBirthdayMan",
    "Aware",
    "Clueless",
    "SaltyCorn",
    ":)",
    ":-)",
    "B-)",
    "Clap",
    ":tf:",
    "LilZ",
    "ManChicken",
    "CatBag",
    "Clap",
    "Clap2",
    "pajaW",
    "PAJAW",
];

fn emotes() -> Vec<EmoteItem<'static>> {
    NAMES
        .iter()
        .map(|&name| EmoteItem {
            search_name: name,
            tab_name: name,
            display_name: name,
            ..EmoteItem::default()
        })
        .collect()
}

fn names<'a>(found: &[EmoteItem<'a>]) -> Vec<&'a str> {
    found.iter().map(|item| item.tab_name).collect()
}

fn classic(query: &str) -> Vec<&'static str> {
    names(&classic_tab_emotes(&emotes(), query, true))
}

fn smart(query: &str) -> Vec<&'static str> {
    names(&smart_tab_emotes(&emotes(), query, true))
}

#[test]
fn whisper_user_completion() {
    let users = ["forsen", "pajlada"].map(|name| UserItem {
        lower: name,
        display: name,
    });
    assert_eq!(matching_users(&users, "for"), [users[0]]);
    let settings = TabSettings {
        smart: false,
        prefix_only: true,
        dgg: false,
        users_only_with_at: false,
        mention_with_comma: false,
    };
    assert_eq!(
        tab_completions("for", false, &[], &users, &[], settings),
        ["forsen "]
    );
}

#[test]
fn classic_tab_completion_emote() {
    assert!(classic(":feels").is_empty());
    assert_eq!(
        classic("feels"),
        ["FeelsBadMan", "FeelsBirthdayMan", "FeelsGoodMan"]
    );
    assert_eq!(classic("cla"), ["Clap", "Clap2"]);
    assert!(classic("peepoHappy").is_empty());
    assert_eq!(classic("Aware"), ["Aware"]);
}

#[test]
fn classic_tab_completion_case() {
    for query in ["pajaw", "PA", "Pajaw"] {
        assert_eq!(classic(query), ["pajaW", "PAJAW"], "{query}");
    }
    assert!(classic("NOTHING").is_empty());
    assert!(classic("nothing").is_empty());
}

#[test]
fn smart_tab_completion_emote() {
    assert!(smart(":feels").is_empty());
    assert_eq!(
        smart("feels"),
        ["FeelsBadMan", "FeelsGoodMan", "FeelsBirthdayMan"]
    );
    assert_eq!(smart("cla"), ["Clap", "Clap", "Clap2"]);
    assert!(smart("peepoHappy").is_empty());
    assert_eq!(smart("Aware"), ["Aware"]);
}

#[test]
fn smart_tab_completion_case() {
    assert_eq!(smart("pajaw"), ["pajaW", "PAJAW"]);
    assert_eq!(smart("PA"), ["PAJAW"]);
    assert_eq!(smart("Pajaw"), ["PAJAW", "pajaW"]);
    assert!(smart("NOTHING").is_empty());
    assert!(smart("nothing").is_empty());
}

#[test]
fn smart_emote_case() {
    let found = |query| names(&smart_emotes(&emotes(), query));
    assert_eq!(found(":pajaw"), ["pajaW", "PAJAW"]);
    assert_eq!(found(":PA"), ["PAJAW"]);
    assert_eq!(found(":Pajaw"), ["PAJAW", "pajaW"]);
    assert!(found(":NOTHING").is_empty());
    assert!(found(":nothing").is_empty());
}
