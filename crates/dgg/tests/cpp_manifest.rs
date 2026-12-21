// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggManifest.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::DggUser;
use dgg::manifest::{
    DggEmoteDef, can_use_emote, nick_color_flair, parse_emotes, parse_flair_css, parse_flairs,
};
use serde_json::{Value, json};

fn array(text: &str) -> Vec<Value> {
    serde_json::from_str(text).unwrap()
}

fn user(tier: i32, patreon: bool, roles: &[&str], features: &[&str]) -> DggUser {
    DggUser::from_json(
        &json!({"subscription": {"tier": tier}, "patreonMember": patreon,
"roles": roles, "features": features}),
    )
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parses_emotes() {
    let emotes = parse_emotes(&array(
        r##"[
        {"prefix":"OMEGALUL","creator":"someone","twitch":true,"theme":null,
         "minimumSubTier":0,
         "image":[{"url":"https://cdn.destiny.gg/4.68.0/emotes/a.png","name":"a.png","mime":"image/png","height":30,"width":82}]},
        {"prefix":"ALO","minimumSubTier":2,
         "image":[{"url":"https://cdn.destiny.gg/4.68.0/emotes/b.gif","mime":"image/gif","height":32,"width":32}]},
        {"creator":"no prefix, skipped"},
        "not an object"
    ]"##,
    ));
    assert_eq!(emotes.len(), 2);
    let first = &emotes[0];
    assert_eq!(
        (first.prefix.as_str(), first.creator.as_str()),
        ("OMEGALUL", "someone")
    );
    assert_eq!(first.minimum_sub_tier, 0);
    assert!(!first.patreon_only);
    assert_eq!(
        first.image.url,
        "https://cdn.destiny.gg/4.68.0/emotes/a.png"
    );
    assert_eq!((first.image.width, first.image.height), (82, 30));
    assert_eq!(emotes[1].prefix, "ALO");
    assert!(emotes[1].creator.is_empty());
    assert_eq!(emotes[1].minimum_sub_tier, 2);
}

#[test]
fn emote_without_image_is_kept() {
    let emotes = parse_emotes(&array(r##"[{"prefix":"X","image":[]},{"prefix":"Y"}]"##));
    assert_eq!(emotes.len(), 2);
    assert!(!emotes[0].image.is_valid());
    assert!(!emotes[1].image.is_valid());
}

#[test]
fn parses_flairs() {
    let flairs = parse_flairs(&array(
        r##"[
        {"label":"Micro","name":"flair17","description":"May or may not have a small donger",
         "hidden":true,"priority":1,"color":"#FCE205","rainbowColor":false,
         "image":[{"url":"https://cdn.destiny.gg/4.50.1/flairs/5d90d259a2c85.png","name":"5d90d259a2c85.png","mime":"image/png","height":18,"width":20}]},
        {"label":"Admin","name":"admin","description":null,"hidden":true,
         "priority":1,"color":"#EE1F1F","rainbowColor":false,
         "image":[{"url":"https://cdn.destiny.gg/4.50.1/flairs/admin.png","name":"admin.png","mime":"image/png","height":16,"width":16}]},
        {"label":"Anything Else? Subscriber Tier 5","name":"flair33","description":"",
         "hidden":false,"priority":3,"color":"#eb79da","rainbowColor":true},
        {"label":"nameless"}
    ]"##,
    ));
    assert_eq!(flairs.len(), 3);
    let micro = &flairs[0];
    assert_eq!(
        (micro.name.as_str(), micro.label.as_str()),
        ("flair17", "Micro")
    );
    assert_eq!(micro.description, "May or may not have a small donger");
    assert!(micro.hidden);
    assert_eq!(micro.priority, 1);
    assert_eq!(micro.color, "#FCE205");
    assert!(!micro.rainbow_color);
    assert_eq!((micro.image.width, micro.image.height), (20, 18));
    assert_eq!(flairs[1].name, "admin");
    assert!(flairs[1].description.is_empty());
    assert_eq!(flairs[1].color, "#EE1F1F");
    assert!(!flairs[1].rainbow_color);
    assert_eq!(flairs[1].image.width, 16);
    assert_eq!(flairs[2].name, "flair33");
    assert_eq!(flairs[2].color, "#eb79da");
    assert!(flairs[2].rainbow_color);
    assert!(flairs[2].colors_nick());
    assert!(!flairs[2].image.is_valid());
}

#[test]
fn emote_permissions() {
    let everyone = DggEmoteDef {
        prefix: "a".into(),
        ..DggEmoteDef::default()
    };
    let tier2 = DggEmoteDef {
        prefix: "b".into(),
        minimum_sub_tier: 2,
        ..DggEmoteDef::default()
    };
    let patreon = DggEmoteDef {
        prefix: "c".into(),
        patreon_only: true,
        ..DggEmoteDef::default()
    };
    assert!(can_use_emote(&everyone, &user(0, false, &[], &[])));
    for tier in [0, 1] {
        assert!(!can_use_emote(&tier2, &user(tier, false, &[], &[])));
    }
    for tier in [2, 5] {
        assert!(can_use_emote(&tier2, &user(tier, false, &[], &[])));
    }
    assert!(!can_use_emote(&patreon, &user(5, false, &[], &[])));
    assert!(can_use_emote(&patreon, &user(0, true, &[], &[])));
    assert!(can_use_emote(&tier2, &user(0, false, &["MODERATOR"], &[])));
    assert!(can_use_emote(&patreon, &user(0, false, &["ADMIN"], &[])));
    assert!(!can_use_emote(
        &tier2,
        &user(0, false, &[], &["MODERATOR", "ADMIN"])
    ));
}

#[test]
fn nick_color_flair_by_priority() {
    let flairs = parse_flairs(&array(
        r##"[
        {"name":"flair13","label":"T1","priority":100,"color":null,"rainbowColor":false},
        {"name":"flair1","label":"T2","priority":50,"color":"#111111","rainbowColor":false},
        {"name":"flair3","label":"T3","priority":30,"color":"#333333","rainbowColor":false},
        {"name":"tie-a","label":"A","priority":10,"color":"#aaaaaa","rainbowColor":false},
        {"name":"tie-b","label":"B","priority":10,"color":"#bbbbbb","rainbowColor":false}
    ]"##,
    ));
    assert!(nick_color_flair(&flairs, &names(&["flair13", "subscriber"])).is_none());
    assert!(nick_color_flair(&flairs, &[]).is_none());
    assert!(nick_color_flair(&flairs, &names(&["unknown"])).is_none());
    let pick = nick_color_flair(&flairs, &names(&["flair1", "flair3", "flair13"])).unwrap();
    assert_eq!(pick.name, "flair3");
    let pick = nick_color_flair(&flairs, &names(&["tie-b", "tie-a"])).unwrap();
    assert_eq!(pick.name, "tie-a");
}

#[test]
fn rainbow_flair_counts_as_coloured() {
    let flairs = parse_flairs(&array(
        r##"[
        {"name":"rainbow","label":"R","priority":1,"color":null,"rainbowColor":true},
        {"name":"red","label":"Red","priority":2,"color":"#ff0000","rainbowColor":false}
    ]"##,
    ));
    let pick = nick_color_flair(&flairs, &names(&["red", "rainbow"])).unwrap();
    assert_eq!(pick.name, "rainbow");
}

#[test]
fn parses_patreon_member_from_msg() {
    let user = DggUser::from_json(
        &json!({"id": 1, "nick": "a", "patreonMember": true, "subscription": null}),
    );
    assert!(user.patreon_member);
    assert_eq!(user.sub_tier, 0);
}

#[test]
fn flair_css() {
    let flairs = parse_flair_css(
        r##"
:root { --x: 1; }
/* .flair.commented { background-image: url("no.png"); } */
.flair.flair4 {
  background-image: url("69b8e8a871fe3.png");
  height: 16px;
  width: 17px;
  order: 127;
}
.flair.flair2 {
  display: none !important;
}
.flair.bot { background-image: url('bot.png'); height: 16px; width: 16px; }
.user.bot { color: #0088CC; }
.flair.flair33 {
  background-image: url(https://example.com/a/flair33.png);
  height: 19px;
  width: 18px;
}
.user.flair33 { color: transparent; }
.msg-chat:not(.msg-whisper) .user.flair33:hover::before { content: ""; }
.flair.flair127 {
  background-image: url("6ad2fa78d17d1.png");
  height: 18px;
  width: 18px;
  order: 50;
}
.flair.flair4 { width: 20px; }
"##,
        "https://cdn.destiny.gg/flairs/flairs.css",
    );
    assert_eq!(flairs.len(), 4);
    let found: Vec<_> = flairs
        .iter()
        .map(|f| (f.name.as_str(), f.image.url.as_str(), f.order))
        .collect();
    assert_eq!(
        found,
        [
            (
                "flair4",
                "https://cdn.destiny.gg/flairs/69b8e8a871fe3.png",
                127
            ),
            ("bot", "https://cdn.destiny.gg/flairs/bot.png", 0),
            ("flair33", "https://example.com/a/flair33.png", 0),
            (
                "flair127",
                "https://cdn.destiny.gg/flairs/6ad2fa78d17d1.png",
                50
            ),
        ]
    );
    assert_eq!(flairs[0].label, "flair4");
    assert_eq!((flairs[0].image.width, flairs[0].image.height), (20, 16));
    assert!(!flairs[0].colors_nick());
    assert_eq!(flairs[2].image.width, 18);
    assert_eq!((flairs[3].image.width, flairs[3].image.height), (18, 18));
}
