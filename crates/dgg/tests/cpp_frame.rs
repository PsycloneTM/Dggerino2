// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggFrame.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::{expand_history, parse_frame};
use serde_json::Value;

#[test]
fn msg() {
    let frame = parse_frame(br##"MSG {"id":167779,"nick":"frozenuser14","roles":[],"features":["flair1","subscriber"],"subscription":{"tier":2,"source":"destiny.gg"},"timestamp":1794165468400,"data":"OOOO"}"##).unwrap();
    assert_eq!(frame.name, "MSG");
    assert!(!frame.backlog);
    assert_eq!(frame.payload["nick"], "frozenuser14");
    assert_eq!(frame.payload["data"], "OOOO");
    assert_eq!(frame.payload["subscription"]["tier"], 2);
    assert_eq!(frame.payload["features"].as_array().unwrap().len(), 2);
}

#[test]
fn join_has_no_data() {
    let frame = parse_frame(br##"JOIN {"id":231286,"nick":"justisabell","roles":[],"features":["flair58"],"watching":null,"subscription":null,"timestamp":1794165462697}"##).unwrap();
    assert_eq!(frame.name, "JOIN");
    assert_eq!(frame.payload["nick"], "justisabell");
    assert!(frame.payload.get("data").is_none());
    assert_eq!(frame.payload.get("subscription"), Some(&Value::Null));
}

#[test]
fn event_name_is_uppercased() {
    assert_eq!(
        parse_frame(br##"msg {"nick":"a","data":"b"}"##)
            .unwrap()
            .name,
        "MSG"
    );
}

#[test]
fn greentext_escape() {
    assert_eq!(
        parse_frame(br##"MSG {"nick":"a","data":"\u003e implying"}"##)
            .unwrap()
            .payload["data"],
        "> implying"
    );
}

#[test]
fn non_json_payload_is_kept_as_string() {
    let frame = parse_frame(b"ERR notconnected").unwrap();
    assert_eq!(frame.name, "ERR");
    assert_eq!(frame.payload, Value::String("notconnected".into()));
}

#[test]
fn no_payload() {
    let frame = parse_frame(b"RELOAD").unwrap();
    assert_eq!(frame.name, "RELOAD");
    assert_eq!(frame.payload, Value::String(String::new()));
}

#[test]
fn empty() {
    assert!(parse_frame(b"").is_none());
    assert!(parse_frame(b" {}").is_none());
}

#[test]
fn history_expands_into_backlog_frames() {
    let history = parse_frame(br##"HISTORY ["MSG {\"nick\":\"bwaat\",\"data\":\"hi\"}","MSG {\"nick\":\"Kyati\",\"data\":\"there\"}","not a frame {"]"##).unwrap();
    assert_eq!(history.name, "HISTORY");
    assert!(history.payload.is_array());
    let mut frames = Vec::new();
    expand_history(&history.payload, &mut frames);
    assert_eq!(frames.len(), 3);
    assert_eq!(frames[0].name, "MSG");
    assert!(frames[0].backlog);
    assert_eq!(frames[0].payload["nick"], "bwaat");
    assert_eq!(frames[1].payload["data"], "there");
    assert_eq!(frames[2].name, "NOT");
    assert!(frames[2].payload.is_string());
}
