// SPDX-License-Identifier: MIT
//! Matching for saved patterns: PCRE2, as ADR-004 decided, and plain text compared as Qt does.

use std::ops::Range;

use pcre2::bytes::{CaptureLocations, Regex, RegexBuilder};

/// Compiles a pattern with Unicode properties. `None` if it is invalid.
pub(crate) fn compile(pattern: &str, case_sensitive: bool) -> Option<Regex> {
    RegexBuilder::new()
        .utf(true)
        .ucp(true)
        .caseless(!case_sensitive)
        .build(pattern)
        .ok()
}

/// The first match at or after `from`. A match that fails, such as by reaching PCRE2's limit,
/// counts as none.
pub(crate) fn find_at(
    regex: &Regex,
    locations: &mut CaptureLocations,
    subject: &str,
    from: usize,
) -> Option<Range<usize>> {
    if from > subject.len() {
        return None;
    }
    let found = regex
        .captures_read_at(locations, subject.as_bytes(), from)
        .ok()??;
    Some(found.start()..found.end())
}

/// `replacement` with `\1`, `\2`, ... replaced by what the groups of the last match captured.
pub(crate) fn expand(
    replacement: &str,
    regex: &Regex,
    locations: &CaptureLocations,
    subject: &str,
) -> String {
    let groups = regex.captures_len().saturating_sub(1);
    let digit = |c: Option<&char>| c.and_then(|c| c.to_digit(10)).map(|d| d as usize);
    let chars: Vec<char> = replacement.chars().collect();
    let mut out = String::new();
    let mut at = 0;
    while at < chars.len() {
        let first = digit(chars.get(at + 1)).filter(|&no| chars[at] == '\\' && no > 0);
        let Some(mut number) = first.filter(|&no| no <= groups) else {
            out.push(chars[at]);
            at += 1;
            continue;
        };
        at += 2;
        if let Some(second) = digit(chars.get(at))
            && number * 10 + second <= groups
        {
            number = number * 10 + second;
            at += 1;
        }
        if let Some((start, end)) = locations.get(number) {
            out.push_str(&subject[start..end]);
        }
    }
    out
}

fn fold(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// The first place at or after `from` where `needle` is in `haystack`.
pub(crate) fn find_text(
    haystack: &str,
    needle: &str,
    case_sensitive: bool,
    from: usize,
) -> Option<Range<usize>> {
    let tail = haystack.get(from..)?;
    if case_sensitive {
        return tail
            .find(needle)
            .map(|at| from + at..from + at + needle.len());
    }
    tail.char_indices().find_map(|(at, _)| {
        let mut chars = tail[at..].chars();
        let mut length = 0;
        for wanted in needle.chars() {
            let c = chars.next().filter(|&c| fold(c) == fold(wanted))?;
            length += c.len_utf8();
        }
        Some(from + at..from + at + length)
    })
}

/// Whether the two are the same, ignoring case unless `case_sensitive`.
pub(crate) fn same_text(a: &str, b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        a == b
    } else {
        a.chars().map(fold).eq(b.chars().map(fold))
    }
}
