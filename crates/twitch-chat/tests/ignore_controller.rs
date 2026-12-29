// SPDX-License-Identifier: MIT
//! Port of `tests/src/IgnoreController.cpp`, with a few cases more.
#![allow(clippy::unwrap_used)]

use chat_rules::ignores::IgnorePhrase;
use twitch_chat::ignores::process_ignore_phrases;
use twitch_irc::{TwitchOccurrence, TwitchOccurrenceData};

fn emote(start: usize, name: &str) -> TwitchOccurrence {
    TwitchOccurrence {
        start,
        length: name.encode_utf16().count(),
        data: TwitchOccurrenceData::Emote {
            id: name.to_owned(),
            name: name.to_owned(),
        },
    }
}

fn plain(pattern: &str, replace: &str) -> IgnorePhrase {
    IgnorePhrase::new(pattern.into(), false, false, replace.into(), true)
}

fn regex(pattern: &str, replace: &str) -> IgnorePhrase {
    IgnorePhrase::new(pattern.into(), true, false, replace.into(), true)
}

fn any_case(pattern: &str, is_regex: bool, replace: &str) -> IgnorePhrase {
    IgnorePhrase::new(pattern.into(), is_regex, false, replace.into(), false)
}

/// Checks the text and the emotes after `phrases` were applied.
fn check(
    phrases: &[IgnorePhrase],
    input: &str,
    emotes: &[TwitchOccurrence],
    expected: &str,
    expected_emotes: &[TwitchOccurrence],
) {
    let (mut content, mut emotes) = (input.to_owned(), emotes.to_vec());
    let account_emote = |name: &str| (name == "Mine").then(|| "Mine".to_owned());
    process_ignore_phrases(phrases, &mut content, &mut emotes, &account_emote);
    assert_eq!(content, expected, "{input}");
    assert_eq!(emotes, expected_emotes, "{input}");
}

#[test]
fn process_ignore_phrases_moves_emotes() {
    let kappa = |start| [emote(start, "Kappa")];
    check(
        &[plain("foo1", "baz1")],
        "foo1 Kappa",
        &kappa(4),
        "baz1 Kappa",
        &kappa(4),
    );
    check(
        &[any_case("foo1", false, "baz1")],
        "FoO1 Kappa",
        &kappa(4),
        "baz1 Kappa",
        &kappa(4),
    );
    check(
        &[regex("f(o+)1", r"baz1[\1]")],
        "foo1 Kappa",
        &kappa(4),
        "baz1[oo] Kappa",
        &kappa(8),
    );
    check(
        &[regex("f(o+)1", r"baz1[\0][\1][\2]")],
        "foo1 Kappa",
        &kappa(4),
        r"baz1[\0][oo][\2] Kappa",
        &kappa(16),
    );
    check(
        &[regex(r"f(o+)(\d+)", r"baz1[\1+\2]")],
        "foo123 Kappa",
        &kappa(6),
        "baz1[oo+123] Kappa",
        &kappa(12),
    );
    check(
        &[regex(r"(?<=foo)(\d+)", r"[\1]")],
        "foo123 Kappa",
        &kappa(6),
        "foo[123] Kappa",
        &kappa(8),
    );
    let line = |letter: &str| format!("{} Kappa", letter.repeat(126));
    let a_to_b = regex("a(?=a| )", "b");
    check(
        std::slice::from_ref(&a_to_b),
        &line("a"),
        &kappa(127),
        &line("b"),
        &kappa(127),
    );
    check(
        &[any_case("abc", true, "def")],
        "AbC Kappa",
        &kappa(3),
        "def Kappa",
        &kappa(3),
    );
    check(
        &[any_case("abc", true, "def"), plain("def", "ghi")],
        "AbC Kappa",
        &kappa(3),
        "ghi Kappa",
        &kappa(3),
    );
    check(
        &[a_to_b, regex("b(?=b| )", "c")],
        &line("a"),
        &kappa(127),
        &line("c"),
        &kappa(127),
    );
    check(
        &[any_case("(f)o(o)", true, r"\1\2")],
        "foo foo foo foo Kappa",
        &kappa(15),
        "fo fo fo fo Kappa",
        &kappa(11),
    );
}

#[test]
fn process_ignore_phrases_removes_broken_emotes() {
    let kappa = |start| [emote(start, "Kappa")];
    check(
        &[plain("pp", "p")],
        "foo Kappa bar",
        &kappa(4),
        "foo Kapa bar",
        &[],
    );
    check(
        &[plain("pa", "a")],
        "foo Kappa bar",
        &kappa(4),
        "foo Kapa bar",
        &[],
    );
    check(
        &[plain("Ka", "a")],
        "foo Kappa bar",
        &kappa(4),
        "foo appa bar",
        &[],
    );
    check(&[plain("Ka", "a")], "Kappa", &kappa(0), "appa", &[]);
    check(&[plain("pa", "a")], "Kappa", &kappa(0), "Kapa", &[]);
    check(
        &[plain("a foo", "a")],
        "Kappa foo",
        &kappa(0),
        "Kappa",
        &kappa(0),
    );
    let multi = emote(0, "[Multi Word Emote]");
    check(
        &[plain("Word", "wor")],
        "[Multi Word Emote]",
        &[multi],
        "[Multi wor Emote]",
        &[],
    );
}

/// Not in the C++ test: positions count UTF-16, and a replacement can add the user's emotes.
#[test]
fn process_ignore_phrases_counts_utf16_and_adds_emotes() {
    let kappa = |start| [emote(start, "Kappa")];
    check(
        &[plain("é", "😂😂")],
        "😂 é Kappa",
        &kappa(5),
        "😂 😂😂 Kappa",
        &kappa(8),
    );
    check(
        &[plain("add", "😂 Mine")],
        "😂 add",
        &[],
        "😂 😂 Mine",
        &[emote(6, "Mine")],
    );
    // Only an emote of the phrase itself.
    check(&[plain("x", "y")], "Mine x", &[], "Mine y", &[]);
}
