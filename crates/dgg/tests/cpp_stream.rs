// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggStream.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::stream::{
    DggStreamInfo, format_uptime, parse_stream_info, parse_stream_info_frame, stream_info_url,
};
use dgg::time::parse_iso_seconds;
use serde_json::{Value, json};

const LIVE_ON_TWO: &str = r##"{
  "success": true, "message": null, "error": null,
  "data": {"streams": {
    "twitch": null,
    "youtube": {
      "live": true, "game": null,
      "preview": "https://i.ytimg.com/vi/axV3C-IjQuo/hqdefault.jpg?v=6b033101",
      "status_text": "chillin' like a villain",
      "started_at": "2026-11-22T18:15:56+0000", "ended_at": null,
      "duration": 2610, "viewers": 4709, "id": "axV3C-IjQuo",
      "platform": "youtube", "type": "livestream"
    },
    "facebook": null, "rumble": null,
    "kick": {
      "live": true, "game": "Just Chatting",
      "preview": "https://images.kick.com/video_thumbnails/0PMYoN0I2p4i/fkv4GIpaP0TI/480.webp",
      "status_text": "chillin' like a villain",
      "started_at": "2026-11-22T18:15:56+0000", "ended_at": null,
      "duration": 2610, "viewers": 3399, "id": "destiny",
      "platform": "kick", "type": null
    }
  }}
}"##;

fn value(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn info(text: &str) -> DggStreamInfo {
    parse_stream_info(&value(text)).unwrap()
}

#[test]
fn live_on_two_platforms_is_folded_together() {
    let info = info(LIVE_ON_TWO);
    assert!(info.is_live);
    assert_eq!(info.platforms, ["kick", "youtube"]);
    let streams: Vec<_> = info
        .streams
        .iter()
        .map(|s| (s.platform.as_str(), s.id.as_str()))
        .collect();
    assert_eq!(streams, [("kick", "destiny"), ("youtube", "axV3C-IjQuo")]);
    assert_eq!(info.viewers, 4709 + 3399);
    assert_eq!(info.title, "chillin' like a villain");
    assert_eq!(info.game, "Just Chatting");
    assert_eq!(info.started_at, parse_iso_seconds("2026-11-22T18:15:56Z"));
}

#[test]
fn prefers_jpg_thumbnail_over_webp() {
    assert!(info(LIVE_ON_TWO).thumbnail_url.contains("ytimg.com"));
}

#[test]
fn webp_thumbnail_is_used_when_it_is_all_there_is() {
    assert_eq!(
        info(
            r##"{
      "success": true,
      "data": {"streams": {"kick": {
        "live": true, "viewers": 5,
        "preview": "https://images.kick.com/x/480.webp"
      }}}
    }"##
        )
        .thumbnail_url,
        "https://images.kick.com/x/480.webp"
    );
}

#[test]
fn only_one_live_platform_counts() {
    let info = info(
        r##"{
      "success": true,
      "data": {"streams": {
        "youtube": {"live": false, "viewers": 99, "status_text": "old"},
        "kick": {"live": true, "viewers": 12, "status_text": "now"}
      }}
    }"##,
    );
    assert!(info.is_live);
    assert_eq!(info.platforms, ["kick"]);
    assert_eq!(info.viewers, 12);
    assert_eq!(info.title, "now");
}

#[test]
fn every_platform_null_is_offline() {
    let info = info(
        r##"{
      "success": true,
      "data": {"streams": {"twitch": null, "youtube": null, "kick": null}}
    }"##,
    );
    assert!(!info.is_live);
    assert!(info.platforms.is_empty());
    assert_eq!(info.viewers, 0);
}

#[test]
fn platforms_marked_not_live_are_offline() {
    assert!(
        !info(
            r##"{
      "success": true,
      "data": {"streams": {"youtube": {"live": false, "viewers": 0}}}
    }"##
        )
        .is_live
    );
}

#[test]
fn failed_or_odd_answers_are_ignored() {
    for root in [
        json!({}),
        json!({"success": false, "data": null}),
        json!({"success": true, "data": null}),
        json!({"success": true, "data": {}}),
        json!({"success": true, "data": {"streams": []}}),
    ] {
        assert!(parse_stream_info(&root).is_none(), "{root}");
    }
}

#[test]
fn earliest_start_wins() {
    assert_eq!(
        info(
            r##"{
      "success": true,
      "data": {"streams": {
        "kick": {"live": true, "started_at": "2026-11-22T18:30:00+0000"},
        "youtube": {"live": true, "started_at": "2026-11-22T18:15:56+0000"}
      }}
    }"##
        )
        .started_at,
        parse_iso_seconds("2026-11-22T18:15:56Z")
    );
}

#[test]
fn uptime_text() {
    for (seconds, text) in [
        (-5, ""),
        (0, "<1m"),
        (59, "<1m"),
        (60, "1m"),
        (2540, "42m"),
        (3600, "1h 0m"),
        (3600 * 5 + 60 * 7 + 9, "5h 7m"),
    ] {
        assert_eq!(format_uptime(seconds), text);
    }
    let mut info = DggStreamInfo::default();
    assert_eq!(info.uptime(), "");
    info.started_at = parse_iso_seconds("2026-11-22T18:15:56Z");
    assert_eq!(
        info.uptime_at(parse_iso_seconds("2026-11-22T18:58:16Z").unwrap()),
        "42m"
    );
}

#[test]
fn url_points_at_the_stream_info_endpoint() {
    assert_eq!(stream_info_url().path(), "/api/info/stream");
}

#[test]
fn frame_live_on_two_platforms_matches_the_http_answer() {
    let frame =
        json!({"type": "dggApi:streamInfo", "cacheable": true, "data": value(LIVE_ON_TWO)["data"]});
    assert_eq!(parse_stream_info_frame(&frame), Some(info(LIVE_ON_TWO)));
}

#[test]
fn frame_nothing_live_is_a_real_answer() {
    assert!(
        !parse_stream_info_frame(&value(
            r##"{
      "type": "dggApi:streamInfo",
      "data": {"streams": {"twitch": null, "youtube": null, "kick": null}}
    }"##
        ))
        .unwrap()
        .is_live
    );
}

#[test]
fn frame_other_frames_and_malformed_data_are_ignored() {
    for frame in [
        json!({"type": "dggApi:embeds", "data": []}),
        json!({"type": "dggApi:streamInfo", "data": []}),
        json!({"type": "dggApi:streamInfo", "data": {}}),
        json!({"data": {"streams": {}}}),
    ] {
        assert!(parse_stream_info_frame(&frame).is_none(), "{frame}");
    }
}

#[test]
fn a_live_platform_without_an_id_has_no_stream() {
    let info = info(
        r##"{
      "success": true,
      "data": {"streams": {
        "youtube": {"live": true, "viewers": 1},
        "kick": {"live": false, "id": "destiny"}
      }}
    }"##,
    );
    assert_eq!(info.platforms, ["youtube"]);
    assert!(info.streams.is_empty());
}
