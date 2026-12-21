// SPDX-License-Identifier: MIT
//! `/mentions`. Port of `DggMentions.*`.

use serde_json::Value;
use url::Url;

use crate::json::{bool_of, clamped_i64, str_of};
use crate::site::site_url;

/// How many lines chat-gui asks for when no limit is given.
pub const MENTIONS_DEFAULT_LIMIT: u32 = 3;
/// The most this asks the site for in one go.
pub const MENTIONS_MAX_LIMIT: u32 = 100;

/// What the user typed after `/mentions` (or `/m`), read the way chat-gui's `cmdMENTIONS` reads it:
/// `[nick] [limit]`, where a lone number is the limit and the nick then is the user's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MentionsArgs {
    /// Whose mentions.
    pub nick: String,
    /// How many.
    pub limit: u32,
    /// Not empty when the arguments are no good: the line to show.
    pub error: String,
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// chat-gui's nick regex `^\w{3,20}$`.
fn is_valid_nick(nick: &str) -> bool {
    let n = nick.chars().count();
    (3..=20).contains(&n) && nick.chars().all(|c| c.is_alphanumeric() || c == '_')
}

/// `args` is the text after the command name. `own_nick` is the logged-in user (empty if none): the
/// nick used when none is given.
#[must_use]
pub fn parse_mentions_args(args: &str, own_nick: &str) -> MentionsArgs {
    let mut out = MentionsArgs {
        nick: own_nick.to_owned(),
        limit: MENTIONS_DEFAULT_LIMIT,
        error: String::new(),
    };

    let parts: Vec<&str> = args.split_whitespace().collect();
    let mut limit_text = "";
    if let Some(first) = parts.first() {
        if is_digits(first) {
            // `/mentions 5`: the user's own, five of them
            limit_text = first;
        } else {
            out.nick = (*first).to_owned();
            limit_text = parts.get(1).copied().unwrap_or("");
        }
    }

    if !is_valid_nick(&out.nick) {
        out.error = "Invalid nick - /mentions <nick> <limit>".to_owned();
        return out;
    }

    if !limit_text.is_empty() {
        if !is_digits(limit_text) {
            out.error = "Invalid limit - /mentions <nick> <limit>".to_owned();
            return out;
        }
        // a number too long for an integer is also "too many"
        out.limit = limit_text.parse::<u64>().map_or(MENTIONS_MAX_LIMIT, |v| {
            u32::try_from(v.clamp(1, u64::from(MENTIONS_MAX_LIMIT))).unwrap_or(MENTIONS_MAX_LIMIT)
        });
    }
    out
}

/// `/api/chat/mentions?username=<nick>&limit=<limit>`
#[must_use]
pub fn mentions_url(nick: &str, limit: u32) -> Url {
    let mut url = site_url("/api/chat/mentions");
    url.query_pairs_mut()
        .append_pair("username", nick)
        .append_pair("limit", &limit.to_string());
    url
}

/// One line of the site's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggMention {
    /// Who wrote it.
    pub nick: String,
    /// What they wrote.
    pub text: String,
    /// Unix time in milliseconds (the site gives seconds).
    pub timestamp_ms: i64,
}

/// Reads `{success, data: [{date, nick, text}, ...]}`. `None` if the site says no (`success` is
/// not true) or the shape is wrong. An empty list is a valid answer: nobody mentioned the user.
/// Entries without a nick or text are skipped. The order is the site's (oldest first).
#[must_use]
pub fn parse_mentions(root: &Value) -> Option<Vec<DggMention>> {
    if !bool_of(root, "success") {
        return None;
    }
    let data = match root.get("data") {
        // `{"success": true, "data": null}` is how the site says "none"
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(d) => d.as_array()?,
    };

    let mut out = Vec::with_capacity(data.len());
    for entry in data {
        let nick = str_of(entry, "nick");
        let text = str_of(entry, "text");
        if nick.is_empty() || text.is_empty() {
            continue;
        }
        // seconds; the limit keeps `* 1000` inside i64
        let seconds = clamped_i64(
            entry.get("date").and_then(Value::as_f64).unwrap_or(0.0),
            9_000_000_000_000,
        );
        out.push(DggMention {
            nick,
            text,
            timestamp_ms: seconds * 1000,
        });
    }
    Some(out)
}
