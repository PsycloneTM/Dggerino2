// SPDX-License-Identifier: MIT
//! Chat spelling from src/widgets/splits/InputHighlighter.cpp.
use pcre2::bytes::{Regex, RegexBuilder};
use std::{ops::Range, sync::OnceLock};

/// Byte ranges excluding registered triggers, links, emotes and chatters.
pub fn words(text: &str, commands: &[String], known: impl Fn(&str) -> bool) -> Vec<Range<usize>> {
    static WORD: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(re) = WORD.get_or_init(|| {
        RegexBuilder::new()
            .utf(true)
            .ucp(true)
            .build(r"(?<=^|(?!_)\p{P})\p{L}+(?:['-]\p{L}+)*(?=$|(?!_)\p{P})")
            .ok()
    }) else {
        return Vec::new();
    };
    let mut skip = crate::commands::command_trigger_len(text, commands);
    let mut pos = 0;
    for c in text.chars() {
        if skip == 0 {
            break;
        }
        skip = skip.saturating_sub(c.len_utf16());
        pos += c.len_utf8();
    }
    let mut ranges = Vec::new();
    for token in text[pos..].split_whitespace() {
        let start = token.as_ptr() as usize - text.as_ptr() as usize;
        if known(token) || chat_util::link_parser::parse(token).is_some() {
            continue;
        }
        for m in re.find_iter(token.as_bytes()).flatten() {
            if !known(&token[m.start()..m.end()]) {
                ranges.push(start + m.start()..start + m.end());
            }
        }
    }
    ranges
}

/// Qt permits a cursor immediately after the last letter.
pub fn at(ranges: &[Range<usize>], cursor: usize) -> Option<Range<usize>> {
    ranges
        .iter()
        .find(|r| r.start <= cursor && cursor <= r.end)
        .cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    // tests/src/InputHighlighter.cpp
    fn checked(text: &str) -> Vec<Range<usize>> {
        let commands = [
            "/ban",
            "/my-command",
            "command space",
            "command with more than one space",
            "/😀 command",
        ]
        .map(String::from);
        words(text, &commands, |s| {
            matches!(
                s,
                "userchatter"
                    | "7TVEmote"
                    | "BTTVEmote"
                    | "FFZEmote"
                    | "7TVGlobal"
                    | "BTTVGlobal"
                    | "FFZGlobal"
                    | "MyCoolTwitchEmote"
            )
        })
    }
    #[test]
    fn checked_words() {
        for (text, expected) in [
            ("", ""),
            ("word", "word"),
            ("word word", "word word"),
            ("   word word  ", "word word"),
            ("word?", "word"),
            ("word?word", "word word"),
            ("word-word", "word-word"),
            (
                "channel emotes 7TVEmote a BTTVEmote b FFZEmote c",
                "channel emotes a b c",
            ),
            (
                "global emotes 7TVGlobal a BTTVGlobal b FFZGlobal c MyCoolTwitchEmote d",
                "global emotes a b c d",
            ),
            ("/ban a user", "a user"),
            ("/my-command some text", "some text"),
            ("command space and some text", "and some text"),
            (
                "command with more than one space and some text",
                "and some text",
            ),
            (
                "command with more than one and some text",
                "command with more than one and some text",
            ),
            ("Hey, @userchatter, a 123kappa123 b MyUser42 c", "Hey a b c"),
            (
                "twitch.tv ignore https://wiki.chatterino.com/Help/#basic-troubleshooting links",
                "ignore links",
            ),
            ("/😀 command \u{2003}hello\nworld", "hello world"),
        ] {
            let ranges = checked(text);
            assert_eq!(
                ranges
                    .into_iter()
                    .map(|r| &text[r])
                    .collect::<Vec<_>>()
                    .join(" "),
                expected,
                "{text}"
            );
        }
    }
    #[test]
    fn word_regex() {
        for (text, expected) in [
            ("", ""),
            ("word", "word"),
            ("test/man", "test man"),
            ("word?", "word"),
            ("word?word", "word word"),
            ("sentence.", "sentence"),
            ("#hashtag", "hashtag"),
            ("inogre123numbers", ""),
            ("under_score", ""),
            ("äwördü", "äwördü"),
            ("abc!@foo#bar&(baz]", "abc foo bar baz"),
            ("1234567,word/a123", "word"),
            ("'quotes\"", "quotes"),
            ("doesn't", "doesn't"),
            ("wouldn't've", "wouldn't've"),
            ("abc'd'efg'hij-klm'n-o-p", "abc'd'efg'hij-klm'n-o-p"),
            ("'abc'", "abc"),
            ("'abc'def", "abc'def"),
            ("'abc'def'", "abc'def"),
            ("follow-up", "follow-up"),
            ("abc-def", "abc-def"),
            ("-abc-def-", "abc-def"),
            ("abc--def", "abc def"),
            ("'abc--def'", "abc def"),
            ("abc_def", ""),
            ("abc_", ""),
            ("_def", ""),
            ("abc'def_ghi'jkl", "abc jkl"),
        ] {
            let ranges = words(text, &[], |_| false);
            assert_eq!(
                ranges
                    .into_iter()
                    .map(|r| &text[r])
                    .collect::<Vec<_>>()
                    .join(" "),
                expected,
                "{text}"
            );
        }
    }
    #[test]
    fn word_at_cursor() {
        for (text, expected) in [
            ("", &[(0, ""), (-1, ""), (-2, ""), (1, ""), (2, "")][..]),
            (
                "word",
                &[
                    (-1, ""),
                    (0, "word"),
                    (1, "word"),
                    (2, "word"),
                    (3, "word"),
                    (4, "word"),
                    (5, ""),
                ][..],
            ),
            (
                "a word",
                &[
                    (-1, ""),
                    (0, "a"),
                    (1, "a"),
                    (2, "word"),
                    (3, "word"),
                    (4, "word"),
                    (5, "word"),
                    (6, "word"),
                    (7, ""),
                ][..],
            ),
            ("a word!", &[(6, "word"), (7, ""), (8, "")][..]),
            (
                "three words are",
                &[
                    (0, "three"),
                    (4, "three"),
                    (5, "three"),
                    (6, "words"),
                    (10, "words"),
                    (11, "words"),
                    (12, "are"),
                    (14, "are"),
                    (15, "are"),
                    (16, ""),
                ][..],
            ),
            (
                "a#text#is#here!",
                &[
                    (0, "a"),
                    (1, "a"),
                    (2, "text"),
                    (5, "text"),
                    (6, "text"),
                    (7, "is"),
                    (8, "is"),
                    (9, "is"),
                    (10, "here"),
                    (13, "here"),
                    (14, "here"),
                    (15, ""),
                ][..],
            ),
            (
                "here! there!",
                &[(3, "here"), (4, "here"), (5, ""), (6, "there")][..],
            ),
            (
                "/my-command wow",
                &[(0, ""), (1, ""), (2, ""), (10, ""), (11, ""), (12, "wow")][..],
            ),
            (
                "a 7TVGlobal b",
                &[
                    (0, "a"),
                    (1, "a"),
                    (2, ""),
                    (10, ""),
                    (11, ""),
                    (12, "b"),
                    (13, "b"),
                    (14, ""),
                ][..],
            ),
        ] {
            let ranges = checked(text);
            for &(cursor, word) in expected {
                let actual = usize::try_from(cursor)
                    .ok()
                    .and_then(|pos| at(&ranges, pos))
                    .map_or("", |r| &text[r]);
                assert_eq!(actual, word, "{text} at {cursor}");
            }
        }
    }
}
