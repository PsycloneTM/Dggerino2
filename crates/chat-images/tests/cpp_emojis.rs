// SPDX-License-Identifier: MIT
//! C++ `tests/src/Emojis.cpp`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use chat_images::{EmojiPart, Emojis};

#[test]
fn shortcode_parsing() {
    let emojis = Emojis::embedded().unwrap();
    let cases = [
        ("foo :penguin: bar", "foo 🐧 bar"),
        ("foo :nonexistantcode: bar", "foo :nonexistantcode: bar"),
        (":male-doctor:", "👨\u{200D}⚕\u{FE0F}"),
        ("foo:penguin:bar", "foo:penguin:bar"),
        ("foo :penguin:bar", "foo :penguin:bar"),
        ("foo:penguin: bar", "foo:penguin: bar"),
        ("foo:penguin:", "foo:penguin:"),
        (":penguin:bar", ":penguin:bar"),
        (":penguin::penguin:", "🐧🐧"),
        ("-:penguin::penguin:-", "-🐧🐧-"),
        ("::penguin::penguin::", ":🐧🐧:"),
        ("🐧:penguin:", "🐧🐧"),
    ];
    for (input, expected) in cases {
        let mut output = emojis.replace_short_codes(input);
        // like C++, the variation selector may be left off at the end
        if output != expected && !output.ends_with('\u{FE0F}') {
            output.push('\u{FE0F}');
        }
        assert_eq!(output, expected, "input {input}");
    }
}

/// An expected part: text, or the code points of an emoji.
enum Part {
    Text(&'static str),
    Emoji(&'static str),
}

#[test]
fn parse() {
    use Part::{Emoji, Text};

    let emojis = Emojis::embedded().unwrap();
    let penguin = "1F427";
    let running = "1F3C3-1F3FC-200D-2640-FE0F";
    let kiss = "1F468-1F3FB-200D-2764-FE0F-200D-1F48B-200D-1F468-1F3FB";
    let couple = "1F9D1-1F3FB-200D-2764-FE0F-200D-1F48B-200D-1F9D1-1F3FC";
    let cases: [(&str, Vec<Part>); 10] = [
        ("abc", vec![Text("abc")]),
        ("abc def", vec![Text("abc def")]),
        ("abc🐧def", vec![Text("abc"), Emoji(penguin), Text("def")]),
        ("abc 🐧def", vec![Text("abc "), Emoji(penguin), Text("def")]),
        (
            " abc🐧 def ",
            vec![Text(" abc"), Emoji(penguin), Text(" def ")],
        ),
        ("🐧", vec![Emoji(penguin)]),
        (
            "🐧🐧🐧🐧",
            vec![
                Emoji(penguin),
                Emoji(penguin),
                Emoji(penguin),
                Emoji(penguin),
            ],
        ),
        (
            // england, cool, skin tone 6, woman running (also non-qualified)
            "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}\
             \u{1F192}\u{1F3FF}\
             \u{1F3C3}\u{1F3FC}\u{200D}\u{2640}\u{FE0F}\
             \u{1F3C3}\u{1F3FC}\u{200D}\u{2640}",
            vec![
                Emoji("1F3F4-E0067-E0062-E0065-E006E-E0067-E007F"),
                Emoji("1F192"),
                Emoji("1F3FF"),
                Emoji(running),
                Emoji(running),
            ],
        ),
        (
            // kiss (also non-qualified), heavy equals sign
            "\u{1F468}\u{1F3FB}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F48B}\u{200D}\u{1F468}\u{1F3FB}\
             \u{1F468}\u{1F3FB}\u{200D}\u{2764}\u{200D}\u{1F48B}\u{200D}\u{1F468}\u{1F3FB}\
             \u{1F7F0}",
            vec![Emoji(kiss), Emoji(kiss), Emoji("1F7F0")],
        ),
        (
            // couple kiss (also non-qualified), heart hands
            "\u{1F9D1}\u{1F3FB}\u{200D}\u{2764}\u{FE0F}\u{200D}\u{1F48B}\u{200D}\u{1F9D1}\u{1F3FC}\
             \u{1F9D1}\u{1F3FB}\u{200D}\u{2764}\u{200D}\u{1F48B}\u{200D}\u{1F9D1}\u{1F3FC}\
             \u{1FAF6}",
            vec![Emoji(couple), Emoji(couple), Emoji("1FAF6")],
        ),
    ];

    for (input, expected) in cases {
        let parts = emojis.parse(input);
        assert_eq!(parts.len(), expected.len(), "input {input}: {parts:?}");
        for (part, want) in parts.iter().zip(&expected) {
            match (part, want) {
                (EmojiPart::Text(text), Text(want)) => assert_eq!(text, want),
                (EmojiPart::Emote(emote), Emoji(code)) => {
                    let data = emojis
                        .emojis()
                        .iter()
                        .find(|e| e.unified_code.eq_ignore_ascii_case(code))
                        .unwrap();
                    assert!(Arc::ptr_eq(emote, data.emote.as_ref().unwrap()), "{code}");
                }
                _ => panic!("input {input}: {parts:?}"),
            }
        }
    }
}
