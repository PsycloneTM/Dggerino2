// SPDX-License-Identifier: MIT
//! The message highlight cases of `tests/src/HighlightOutcome.cpp`, through what a matching line
//! is told to play. Its four `SubscribedThread` cases are Twitch's (WP-404).
#![allow(clippy::unwrap_used)]

use chat_rules::highlights::{Highlights, Line, SavedHighlight};

fn sound_of(json: &str) -> Option<String> {
    let entry: SavedHighlight = serde_json::from_str(json).unwrap();
    let highlights = Highlights::new(None, &[entry], Vec::new());
    let line = Line {
        sender: "bob",
        text: "test",
        ..Line::default()
    };
    highlights.check(&line).unwrap().sound
}

#[test]
fn message_default() {
    let entry = r#"{"id":"test-01","type":"message","pattern":"test"}"#;
    assert_eq!(sound_of(entry), None);
}

#[test]
fn message_custom_sound() {
    let entry = r#"{"id":"test-01","type":"message","pattern":"test",
        "sound":"file:///home/pajlada/Audio/karl kons oh oh no no.mp3"}"#;
    assert_eq!(
        sound_of(entry).as_deref(),
        Some("file:///home/pajlada/Audio/karl kons oh oh no no.mp3")
    );
}
