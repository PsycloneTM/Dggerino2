// SPDX-License-Identifier: MIT
//! `tests/src/IgnoreController.cpp`: the text of all its cases. It also checks where Twitch
//! emotes end up, which is WP-404's.

use chat_rules::ignores::{IgnorePhrase, replace_phrases};

fn plain(pattern: &str, replace: &str, case_sensitive: bool) -> IgnorePhrase {
    IgnorePhrase::new(pattern.into(), false, false, replace.into(), case_sensitive)
}

fn regex(pattern: &str, replace: &str, case_sensitive: bool) -> IgnorePhrase {
    IgnorePhrase::new(pattern.into(), true, false, replace.into(), case_sensitive)
}

fn check(phrases: &[IgnorePhrase], input: &str, expected: &str) {
    let mut content = input.to_owned();
    replace_phrases(phrases, &mut content);
    assert_eq!(content, expected, "{input}");
}

#[test]
fn process_ignore_phrases() {
    // the long inputs: a run of letters before the emote
    let a_run = "a".repeat(126) + " Kappa";
    let b_run = "b".repeat(126) + " Kappa";
    let c_run = "c".repeat(126) + " Kappa";
    check(&[plain("foo1", "baz1", true)], "foo1 Kappa", "baz1 Kappa");
    check(&[plain("foo1", "baz1", false)], "FoO1 Kappa", "baz1 Kappa");
    check(
        &[regex("f(o+)1", r"baz1[\1]", true)],
        "foo1 Kappa",
        "baz1[oo] Kappa",
    );
    check(
        &[regex("f(o+)1", r"baz1[\0][\1][\2]", true)],
        "foo1 Kappa",
        r"baz1[\0][oo][\2] Kappa",
    );
    check(
        &[regex(r"f(o+)(\d+)", r"baz1[\1+\2]", true)],
        "foo123 Kappa",
        "baz1[oo+123] Kappa",
    );
    check(
        &[regex(r"(?<=foo)(\d+)", r"[\1]", true)],
        "foo123 Kappa",
        "foo[123] Kappa",
    );
    check(&[regex("a(?=a| )", "b", true)], &a_run, &b_run);
    check(&[regex("abc", "def", false)], "AbC Kappa", "def Kappa");
    check(
        &[regex("abc", "def", false), plain("def", "ghi", true)],
        "AbC Kappa",
        "ghi Kappa",
    );
    check(
        &[regex("a(?=a| )", "b", true), regex("b(?=b| )", "c", true)],
        &a_run,
        &c_run,
    );
    check(
        &[regex("(f)o(o)", r"\1\2", false)],
        "foo foo foo foo Kappa",
        "fo fo fo fo Kappa",
    );
    check(&[plain("pp", "p", true)], "foo Kappa bar", "foo Kapa bar");
    check(&[plain("pa", "a", true)], "foo Kappa bar", "foo Kapa bar");
    check(&[plain("Ka", "a", true)], "foo Kappa bar", "foo appa bar");
    check(&[plain("Ka", "a", true)], "Kappa", "appa");
    check(&[plain("pa", "a", true)], "Kappa", "Kapa");
    check(&[plain("a foo", "a", true)], "Kappa foo", "Kappa");
    check(
        &[plain("Word", "wor", true)],
        "[Multi Word Emote]",
        "[Multi wor Emote]",
    );
}
