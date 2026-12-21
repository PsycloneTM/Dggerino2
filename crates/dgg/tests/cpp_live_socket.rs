// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggLiveSocket.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::parse_live_embeds;
use serde_json::json;

#[test]
fn parses_the_embeds_list() {
    let embeds = parse_live_embeds(
        &serde_json::from_str::<serde_json::Value>(
            r##"{
      "type": "dggApi:embeds",
      "data": [
        {"platform": "kick", "id": "dggjams", "count": 12,
         "mediaItem": {"metadata": {
           "displayName": "dggjams", "title": "music", "live": true,
           "viewers": 340, "previewUrl": "https://example.com/a.webp"}}},
        {"platform": "angelthump", "id": "kiloss", "count": 3,
         "mediaItem": {"metadata": {"live": false, "viewers": null}}},
        {"platform": "", "id": "skipped", "count": 1}
      ]
    }"##,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(embeds.len(), 2);
    let first = &embeds[0];
    assert_eq!(
        (first.platform.as_str(), first.id.as_str(), first.count),
        ("kick", "dggjams", 12)
    );
    assert_eq!(first.display_name, "dggjams");
    assert_eq!(first.title, "music");
    assert_eq!(first.preview_url, "https://example.com/a.webp");
    assert!(first.live);
    assert_eq!(first.viewers, Some(340));
    assert!(!embeds[1].live);
    assert_eq!(embeds[1].viewers, None);
}

#[test]
fn an_empty_list_is_a_real_answer() {
    let embeds = parse_live_embeds(&json!({"type": "dggApi:embeds", "data": []}));
    assert!(embeds.unwrap().is_empty());
}

#[test]
fn other_frames_are_ignored() {
    assert!(
        parse_live_embeds(&json!({"type": "dggApi:streamInfo", "data": {"streams": {}}})).is_none()
    );
    assert!(parse_live_embeds(&json!({"type": "dggApi:embeds", "data": {}})).is_none());
}
