// SPDX-License-Identifier: MIT
//! Link detection. Ported from `src/common/LinkParser.*`.
//!
//! A link is an optional protocol (`http://`, `https://`), a mandatory host (IPv4 or hostname with
//! a valid TLD) and an optional rest (a validated port, then `/`, `?` or `#`). Ports contain 1–5
//! ASCII digits and must fit in `u16`. Prefixes/suffixes follow GFM autolinks, except `_` is not a
//! valid suffix; parentheses inside the rest are balanced.

use std::collections::HashSet;
use std::sync::OnceLock;

/// The TLD list (`resources/tlds.txt`).
static TLDS_TXT: &str = include_str!("../data/tlds.txt");

fn tlds() -> &'static HashSet<String> {
    static TLDS: OnceLock<HashSet<String>> = OnceLock::new();
    TLDS.get_or_init(|| TLDS_TXT.lines().map(str::to_lowercase).collect())
}

fn is_valid_tld(tld: &str) -> bool {
    tlds().contains(&tld.to_lowercase())
}

fn is_valid_ipv4(host: &str) -> bool {
    // Only the shape is verified, not the value.
    let (mut section_value, mut octet, mut digits, mut last_was_dot) = (0u32, 0u8, 0u8, true);
    for c in host.chars() {
        if c == '.' {
            if last_was_dot || octet == 3 {
                return false;
            }
            last_was_dot = true;
            octet += 1;
            section_value = 0;
            digits = 0;
            continue;
        }
        last_was_dot = false;
        let Some(d) = c.to_digit(10).filter(|_| c.is_ascii_digit()) else {
            return false;
        };
        section_value = section_value * 10 + d;
        digits += 1;
        if section_value >= 256 || digits > 3 {
            return false;
        }
    }
    octet == 3 && !last_was_dot
}

/// Whether `s` starts with a valid TCP/UDP port followed by `/`, `?`, `#` or the end.
fn starts_with_port(s: &str) -> bool {
    let bytes = s.as_bytes();
    let digits = bytes
        .iter()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(bytes.len());

    if !(1..=5).contains(&digits) {
        return false;
    }

    if bytes
        .get(digits)
        .is_some_and(|byte| !matches!(*byte, b'/' | b'?' | b'#'))
    {
        return false;
    }

    s.get(..digits)
        .and_then(|port| port.parse::<u32>().ok())
        .is_some_and(|port| port <= u32::from(u16::MAX))
}

/// Trims GFM-ignored characters; returns the `(start, end)` byte range of the remainder.
fn strip(source: &str) -> (usize, usize) {
    let start = source.len() - source.trim_start_matches(['<', '*', '_', '~', '(']).len();
    let trimmed = &source[start..];
    let end = start
        + trimmed
            .trim_end_matches(['>', '?', '!', '.', ',', ':', '*', '~', ')'])
            .len();
    (start, end)
}

fn is_valid_domain_char(b: u8) -> bool {
    b >= 0x80 || b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')
}

/// A parsed link: views into the source string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed<'a> {
    /// `""`, `"http://"` or `"https://"`.
    pub protocol: &'a str,
    /// Hostname or IPv4 address. Never empty.
    pub host: &'a str,
    /// Everything after the host up to the end of the link. May be empty.
    pub rest: &'a str,
    /// The whole link. Never empty.
    pub link: &'a str,
    link_start: usize,
}

impl<'a> Parsed<'a> {
    /// Whether anything precedes the link in `source`.
    pub fn has_prefix(&self) -> bool {
        self.link_start != 0
    }

    /// The text before the link; `source` must be the string passed to [`parse`].
    pub fn prefix(&self, source: &'a str) -> &'a str {
        source.get(..self.link_start).unwrap_or("")
    }

    /// Whether anything follows the link in `source`.
    pub fn has_suffix(&self, source: &str) -> bool {
        self.link_start + self.link.len() != source.len()
    }

    /// The text after the link; `source` must be the string passed to [`parse`].
    pub fn suffix(&self, source: &'a str) -> &'a str {
        source
            .get(self.link_start + self.link.len()..)
            .unwrap_or("")
    }
}

/// Parses a link out of `source`, or `None` if it contains none.
pub fn parse(source: &str) -> Option<Parsed<'_>> {
    let (link_start, mut link_end) = strip(source);
    let link = source.get(link_start..link_end)?;

    // Absolute byte offsets into `source`.
    let mut remaining_start = link_start;
    let mut protocol_end = link_start;

    // Protocol: `https?://` followed by at least one more unit.
    let utf16_len: usize = link.chars().map(char::len_utf16).sum();
    if link.len() >= 4
        && link.is_char_boundary(4)
        && link[..4].eq_ignore_ascii_case("http")
        && utf16_len > 4 + 3
    {
        let mut off = link_start + 4;
        if matches!(source.as_bytes().get(off), Some(b's' | b'S')) {
            off += 1;
        }
        if source.get(off..).is_some_and(|s| s.starts_with("://")) {
            remaining_start = off + 3;
            protocol_end = remaining_start;
        }
    }

    // Host. Basic auth (`user:pass@`) is deliberately unsupported.
    let remaining = source.get(remaining_start..link_end)?;
    let rb = remaining.as_bytes();
    let (mut host_end, mut rest_start): (usize, Option<usize>) = (remaining.len(), None);
    let (mut last_was_dot, mut last_dot, mut n_dots) = (true, None::<usize>, 0usize);
    for (i, &c) in rb.iter().enumerate() {
        if c == b'.' {
            if last_was_dot {
                return None; // no double dots
            }
            last_dot = Some(i);
            last_was_dot = true;
            n_dots += 1;
        } else {
            last_was_dot = false;
        }
        if c == b':' {
            host_end = i;
            rest_start = Some(i);
            if !starts_with_port(remaining.get(i + 1..)?) {
                return None;
            }
            break;
        }
        if matches!(c, b'/' | b'?' | b'#') {
            host_end = i;
            rest_start = Some(i);
            break;
        }
        if !is_valid_domain_char(c) {
            return None;
        }
    }
    let last_dot = last_dot.filter(|&d| d > 0)?;
    if last_was_dot {
        return None;
    }
    let host = remaining.get(..host_end)?;
    let tld = host.get(last_dot + 1..)?;
    if !((n_dots == 3 && is_valid_ipv4(host)) || is_valid_tld(tld)) {
        return None;
    }

    let mut rest_abs = rest_start.map(|r| remaining_start + r);
    // Count parentheses past the stripped end so "(a.com/(foo))" keeps its closing paren.
    if link_end != source.len()
        && let Some(rs) = rest_abs
    {
        let mut nesting = 0usize;
        let mut last_close = link_end;
        for (off, c) in source.get(rs..)?.char_indices() {
            if c == '(' {
                nesting += 1;
            } else if nesting != 0 && c == ')' {
                nesting -= 1;
                if nesting == 0 {
                    last_close = rs + off + 1;
                }
            }
        }
        link_end = link_end.max(last_close);
    }
    let rest_end = link_end;
    let rest = match rest_abs.take() {
        Some(rs) => source.get(rs..rest_end)?,
        None => "",
    };
    Some(Parsed {
        protocol: source.get(link_start..protocol_end)?,
        host,
        rest,
        link: source.get(link_start..link_end)?,
        link_start,
    })
}
