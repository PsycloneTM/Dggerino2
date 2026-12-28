// SPDX-License-Identifier: MIT
//! Mixed provider cases from tests/src/InputCompletion.cpp. This crate already
//! depends on both chat-images (the emoji table) and chat-rules (the strategies).

#![allow(clippy::unwrap_used)]

use chat_images::emoji::Emojis;
use chat_rules::completion::{
    EmoteItem, TabSettings, classic_emotes, smart_emotes, tab_completions,
};

const BTTV: &str = "Global BetterTTV";
const SEVEN: &str = "Global 7TV";
const EMOJI: &str = "Emoji";

// Preserve the provider and emoji order of controllers/completion/sources/EmoteSource.cpp.
fn fixture(check: impl FnOnce(&[EmoteItem<'_>])) {
    let emojis = Emojis::embedded().unwrap();
    let codes: Vec<_> = emojis
        .emojis()
        .iter()
        .flat_map(|emoji| &emoji.short_codes)
        .map(|code| (code.as_str(), format!(":{code}:")))
        .collect();
    let mut items = Vec::new();
    for (provider, names) in [
        (
            BTTV,
            &[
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
            ][..],
        ),
        ("Global FrankerFaceZ", &["LilZ", "ManChicken", "CatBag"]),
        (SEVEN, &["Clap", "Clap2", "pajaW", "PAJAW"]),
    ] {
        for &name in names {
            items.push(EmoteItem {
                search_name: name,
                display_name: name,
                tab_name: name,
                provider,
                ..Default::default()
            });
        }
    }
    items.extend(codes.iter().map(|(code, tab)| EmoteItem {
        search_name: code,
        display_name: code,
        tab_name: tab,
        provider: EMOJI,
        is_emoji: true,
        zero_width: false,
    }));
    check(&items);
}

fn displayed<'a>(items: Vec<EmoteItem<'a>>) -> Vec<&'a str> {
    items.into_iter().map(|item| item.display_name).collect()
}

#[test]
fn classic_filtering_and_exact_matches() {
    fixture(|items| {
        let list = |query| displayed(classic_emotes(items, query));
        let mut feels = list(":feels");
        feels.sort_unstable();
        assert_eq!(feels, ["FeelsBadMan", "FeelsBirthdayMan", "FeelsGoodMan"]);
        let mut faces = list(":)");
        faces[1..].sort_unstable();
        assert_eq!(faces, [":)", ":-)", "B-)"]);
        assert_eq!(list(":cat")[..2], ["cat", "CatBag"]);
        assert_eq!(list(":sal")[..3], ["SaltyCorn", "green_salad", "salt"]);
        assert_eq!(list(":salt")[..2], ["salt", "SaltyCorn"]);
    });
}

#[test]
fn classic_case_with_emoji_matches() {
    fixture(|items| {
        for query in [":pajaw", ":Pajaw"] {
            let mut names = displayed(classic_emotes(items, query));
            names.sort_unstable();
            assert_eq!(names, ["PAJAW", "pajaW"]);
        }
        let matches = classic_emotes(items, ":PA");
        assert!(matches.len() > 3);
        let mut first = displayed(matches[..2].to_vec());
        first.sort_unstable();
        assert_eq!(first, ["PAJAW", "pajaW"]);
        assert!(matches[2..].iter().all(|item| item.is_emoji));
        assert!(
            matches[2..]
                .iter()
                .any(|item| item.display_name == "parking")
        );
        for query in [":NOTHING", ":nothing"] {
            assert!(classic_emotes(items, query).is_empty());
        }
    });
}

#[test]
fn smart_filtering_and_exact_matches() {
    fixture(|items| {
        let list = |query| displayed(smart_emotes(items, query));
        assert_eq!(
            list(":feels"),
            ["FeelsBadMan", "FeelsGoodMan", "FeelsBirthdayMan"]
        );
        assert_eq!(list(":)"), [":)", ":-)", "B-)"]);
        assert_eq!(list(":cat")[..4], ["cat", "cat2", "CatBag", "joy_cat"]);
        assert_eq!(
            list(":sal")[..4],
            ["salt", "SaltyCorn", "green_salad", "saluting_face"]
        );
        assert_eq!(list(":salt")[..2], ["salt", "SaltyCorn"]);
    });
}

#[test]
fn popup_keeps_duplicate_names_with_their_providers() {
    fixture(|items| {
        let classic = classic_emotes(items, ":clap");
        let smart = smart_emotes(items, ":clap");
        let check = |rows: &[EmoteItem<'_>], expected: &[(&str, &str)]| {
            assert!(rows.len() >= expected.len());
            for (row, pair) in rows.iter().zip(expected) {
                assert_eq!((row.display_name, row.provider), *pair);
            }
        };
        check(
            &classic,
            &[
                ("Clap", SEVEN),
                ("Clap", BTTV),
                ("Clap2", SEVEN),
                ("clapper", EMOJI),
                ("clap", EMOJI),
            ],
        );
        check(
            &smart,
            &[
                ("clap", EMOJI),
                ("Clap", BTTV),
                ("Clap", SEVEN),
                ("Clap2", SEVEN),
                ("clapper", EMOJI),
                ("clap_tone1", EMOJI),
            ],
        );
    });
}

#[test]
fn tab_uses_colon_wrapped_codes_and_preserves_literal_emotes() {
    fixture(|items| {
        for smart in [false, true] {
            let settings = TabSettings {
                smart,
                prefix_only: true,
                dgg: false,
                users_only_with_at: false,
                mention_with_comma: false,
            };
            let tab = |query| tab_completions(query, false, items, &[], &[], settings);
            assert_eq!(tab(":tf"), [":tf: "]);
            assert_eq!(tab(":)"), [":) "]);
            let mut expected = [
                ":clap: ",
                ":clap_tone1: ",
                ":clap_tone2: ",
                ":clap_tone3: ",
                ":clap_tone4: ",
                ":clap_tone5: ",
                ":clapper: ",
                ":classical_building: ",
            ];
            if smart {
                expected[1..7].rotate_right(1);
            }
            assert_eq!(tab(":cla"), expected);
        }
    });
}
