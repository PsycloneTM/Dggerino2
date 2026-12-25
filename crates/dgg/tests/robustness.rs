// SPDX-License-Identifier: MIT
//! Property tests for the parsers of data from destiny.gg (plan section 9): whatever arrives,
//! they return instead of panicking. The inputs come from a fixed seed, so a failure repeats.

use dgg::{frame, manifest, mentions, message, parse_live_embeds, stream};
use serde_json::Value;

/// xorshift64, so that no test dependency is needed.
struct Random(u64);

impl Random {
    fn below(&mut self, bound: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % bound as u64) as usize
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

/// Pieces that the parsers look for, mixed with ones that are awkward to slice.
const PIECES: &[&str] = &[
    "",
    " ",
    "@",
    "/",
    "\\",
    "\"",
    "'",
    "{",
    "}",
    "(",
    ")",
    ":",
    ";",
    ",",
    "*",
    "-1",
    "0",
    "9223372036854775807",
    "1e999",
    "MSG",
    "HISTORY",
    "https://",
    "url(",
    ".flair",
    "/*",
    "*/",
    "\u{0}",
    "é",
    "😀",
    "\u{202e}",
    "2026-12-24T00:00:00Z",
];

const KEYS: &[&str] = &[
    "nick",
    "id",
    "data",
    "features",
    "timestamp",
    "createdDate",
    "messageid",
    "uuid",
    "user",
    "recipient",
    "question",
    "options",
    "totals",
    "totalvotes",
    "vote",
    "quantity",
    "handle",
    "submitter",
    "characters",
    "success",
    "type",
    "name",
    "prefix",
    "image",
    "url",
    "label",
    "text",
    "date",
    "amount",
    "tier",
    "duration",
    "time",
    "start",
    "now",
];

fn text(random: &mut Random) -> String {
    (0..random.below(12)).map(|_| random.pick(PIECES)).collect()
}

fn value(random: &mut Random, depth: usize) -> Value {
    match random.below(if depth < 3 { 7 } else { 5 }) {
        0 => Value::Null,
        1 => Value::Bool(random.below(2) == 0),
        2 => Value::from([i64::MIN, -1, 0, 1, i64::MAX][random.below(5)]),
        3 => Value::from([-1e308, -0.5, 0.5, 1e308][random.below(4)]),
        4 => Value::String(text(random)),
        5 => Value::Array(
            (0..random.below(5))
                .map(|_| value(random, depth + 1))
                .collect(),
        ),
        _ => Value::Object(
            (0..random.below(8))
                .map(|_| (random.pick(KEYS).to_owned(), value(random, depth + 1)))
                .collect(),
        ),
    }
}

#[test]
fn frames_never_panic() {
    let mut random = Random(0x1234_5678_9abc_def1);
    for _ in 0..5000 {
        let raw: Vec<u8> = (0..random.below(64))
            .map(|_| random.below(256) as u8)
            .collect();
        let _ = frame::parse_frame(&raw);
        let _ = frame::parse_frame(format!("MSG {}", text(&mut random)).as_bytes());
        let mut out = Vec::new();
        frame::expand_history(&value(&mut random, 0), &mut out);
    }
}

#[test]
fn json_payloads_never_panic() {
    let mut random = Random(0x0fed_cba9_8765_4321);
    for _ in 0..5000 {
        let v = value(&mut random, 0);
        let name = random.pick(&[
            "SUBSCRIPTION",
            "GIFTSUB",
            "DONATION",
            "VESTABOARD_HOURLY",
            "",
        ]);
        let now = 0;
        let _ = message::parse_chat_message(&v, now);
        let _ = message::parse_whisper(&v, now);
        let _ = message::parse_death(&v, now);
        let _ = message::parse_site_event(name, &v, now);
        let _ = message::parse_xpost(&v, now);
        let _ = message::parse_pin(&v, now);
        let _ = message::parse_poll_start(&v, now);
        let _ = message::parse_poll_stop(&v);
        let _ = message::parse_poll_vote(&v);
        let _ = message::parse_vestaboard(name, &v, now);
        let _ = mentions::parse_mentions(&v);
        let _ = stream::parse_stream_info(&v);
        let _ = stream::parse_stream_info_frame(&v);
        let _ = parse_live_embeds(&v);
        if let Some(list) = v.as_array() {
            let _ = manifest::parse_emotes(list);
            let _ = manifest::parse_flairs(list);
        }
    }
}

#[test]
fn text_inputs_never_panic() {
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..5000 {
        let input = text(&mut random);
        let _ = mentions::parse_mentions_args(&input, "nick");
        let _ = manifest::parse_flair_css(&input, "https://cdn.destiny.gg/flairs/flairs.css");
        let css = format!(".flair.{input} {{ {} }}", text(&mut random));
        let _ = manifest::parse_flair_css(&css, &input);
    }
}
