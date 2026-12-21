// SPDX-License-Identifier: MIT
//! One event of the destiny.gg chat websocket. Port of `DggFrame.*`.

use serde_json::Value;

/// One event from the destiny.gg chat websocket.
///
/// On the wire every event is a single text frame shaped like `<EVENT> <json>`, split at the first
/// space (e.g. `MSG {"nick":"...","data":"..."}`).
#[derive(Debug, Clone, PartialEq)]
pub struct DggFrame {
    /// The event name, upper-cased (`MSG`, `JOIN`, `NAMES`, ...).
    pub name: String,
    /// The parsed JSON object or array. If the payload isn't valid JSON (or there's no payload),
    /// this holds the raw payload as a string.
    pub payload: Value,
    /// True if this frame came out of a `HISTORY` backlog.
    pub backlog: bool,
}

/// Parses one raw text frame. Returns `None` if there's no event name.
#[must_use]
pub fn parse_frame(raw: &[u8]) -> Option<DggFrame> {
    let space = raw.iter().position(|&b| b == b' ');
    let name_bytes = space.map_or(raw, |i| &raw[..i]);
    if name_bytes.is_empty() {
        return None;
    }
    let name = String::from_utf8_lossy(name_bytes).to_uppercase();

    let Some(space) = space else {
        return Some(DggFrame {
            name,
            payload: Value::String(String::new()),
            backlog: false,
        });
    };

    let body = &raw[space + 1..];
    let payload = match serde_json::from_slice::<Value>(body) {
        Ok(v @ (Value::Object(_) | Value::Array(_))) => v,
        _ => Value::String(String::from_utf8_lossy(body).into_owned()),
    };
    Some(DggFrame {
        name,
        payload,
        backlog: false,
    })
}

/// `HISTORY` carries a JSON array of strings, and each string is itself a full frame (e.g.
/// `MSG {...}`). This parses every entry (marked as backlog) and appends it to `out`. Entries that
/// aren't valid frames are skipped.
pub fn expand_history(payload: &Value, out: &mut Vec<DggFrame>) {
    let Some(entries) = payload.as_array() else {
        return;
    };
    out.reserve(entries.len());
    for entry in entries {
        let Some(mut frame) = parse_frame(entry.as_str().unwrap_or_default().as_bytes()) else {
            continue;
        };
        frame.backlog = true;
        out.push(frame);
    }
}
