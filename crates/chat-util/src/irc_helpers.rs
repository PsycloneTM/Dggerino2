// SPDX-License-Identifier: MIT
//! IRC tag helpers. Ported from `src/util/IrcHelpers.hpp`.
//!
//! `calculateMessageTime` needs the IRC message type and lives in `twitch-irc` (WP-401).

/// Unescapes an IRCv3 tag value (`\n`, `\r`, `\s`, `\\`, `\:`; any other `\x` drops the backslash).
///
/// A trailing lone backslash is kept, as in C++.
pub fn parse_tag_string(input: &str) -> String {
    let mut out: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i + 1 < out.len() {
        if out[i] == '\\' {
            match out[i + 1] {
                'n' => replace_pair(&mut out, i, '\n'),
                'r' => replace_pair(&mut out, i, '\r'),
                's' => replace_pair(&mut out, i, ' '),
                '\\' => replace_pair(&mut out, i, '\\'),
                ':' => replace_pair(&mut out, i, ';'),
                _ => {
                    out.remove(i);
                }
            }
        }
        i += 1;
    }
    out.into_iter().collect()
}

fn replace_pair(out: &mut Vec<char>, i: usize, with: char) {
    out.splice(i..i + 2, [with]);
}

/// Splits `"foo/bar/baz"` into `("foo", "bar/baz")` (split on the first slash only), as needed for
/// `badge-info` tags. Without a slash: `(whole, "")`.
pub fn slash_key_value(kv: &str) -> (&str, &str) {
    kv.split_once('/').unwrap_or((kv, ""))
}
