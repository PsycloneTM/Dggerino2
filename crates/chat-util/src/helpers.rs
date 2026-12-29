// SPDX-License-Identifier: MIT
//! Assorted string helpers. Ported from `src/util/Helpers.*`.
//!
//! Not ported here (they need types from other crates or the runtime): `getRandomColor`
//! (`chat-model` colours + Twitch palette, WP-404), `generateUuid` (needs an RNG; `app-core`),
//! the provider emote cache read/write (`app-core` paths), `getSystemLocale`/`localizeNumbers`
//! (`app-ui` localisation), `chronoToQDateTime` and `removeFirstQS`/`removeLastQS` (no equivalent
//! needed in Rust).

use std::cmp::Ordering;

use unicode_general_category::{GeneralCategory, get_general_category};

/// Escapes text for HTML, like `QString::toHtmlEscaped`.
pub fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

// ---- duration parsing -------------------------------------------------------------------

/// Is `c` whitespace in the Qt sense (`QChar::isSpace`)?
fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// ASCII digits only. (Qt's `QChar::isDigit` accepts every Unicode decimal digit, but `toUInt`
/// then fails on non-ASCII digits anyway.)
fn is_digit(c: char) -> bool {
    c.is_ascii_digit()
}

/// `QString::toUInt()` semantics: 0 on failure or overflow.
fn to_u32_or_zero(chars: &[char]) -> u64 {
    let s: String = chars.iter().collect();
    s.parse::<u32>().map_or(0, u64::from)
}

/// Helpers of [`parse_duration_to_seconds`] (`helpers::detail` in C++).
pub mod detail {
    use super::is_space;

    /// Position of the last space in the run starting at `start` (which must be a space).
    pub fn skip_space(view: &[char], mut start: usize) -> isize {
        while start < view.len() && is_space(view[start]) {
            start += 1;
        }
        start as isize - 1
    }

    /// `word == expected` or `word == expected + "s"`. `word` must not be empty.
    pub fn matches_ignore_plural(word: &[char], expected: &str) -> bool {
        let exp: Vec<char> = expected.chars().collect();
        if !word.starts_with(&exp) {
            return false;
        }
        if word.len() == exp.len() {
            return true;
        }
        word.len() == exp.len() + 1 && word.last() == Some(&'s')
    }

    /// Finds the unit starting at `*pos` and returns `(multiplier_to_seconds, ok)`.
    ///
    /// Units (lowercase only): `w[eek(s)]`, `d[ay(s)]`, `h[our(s)]`, `m[inute(s)]`,
    /// `mo`/`month(s)` (30 days), `s[econd(s)]`. On success `*pos` is left at the last position of
    /// the unit.
    pub fn find_unit_multiplier_to_sec(view: &[char], pos: &mut isize) -> (u64, bool) {
        let start = *pos;
        let mut end = view.len() as isize;
        while (*pos as usize) < view.len() {
            let c = view[*pos as usize];
            if is_space(c) || c.is_ascii_digit() {
                end = *pos;
                break;
            }
            *pos += 1;
        }
        *pos -= 1;
        let unit = match view.get(start.max(0) as usize..end.max(0) as usize) {
            Some(u) if !u.is_empty() => u,
            _ => return (0, false),
        };
        // `QChar::toLatin1` is 0 outside Latin-1.
        let first = if (unit[0] as u32) < 256 {
            unit[0]
        } else {
            '\0'
        };
        let ok = |m: u64| (m, true);
        match first {
            's' if unit.len() == 1 || matches_ignore_plural(unit, "second") => ok(1),
            'm' => {
                if unit.len() == 1 || matches_ignore_plural(unit, "minute") {
                    ok(60)
                } else if (unit.len() == 2 && unit[1] == 'o')
                    || matches_ignore_plural(unit, "month")
                {
                    ok(60 * 60 * 24 * 30)
                } else {
                    (0, false)
                }
            }
            'h' if unit.len() == 1 || matches_ignore_plural(unit, "hour") => ok(60 * 60),
            'd' if unit.len() == 1 || matches_ignore_plural(unit, "day") => ok(60 * 60 * 24),
            'w' if unit.len() == 1 || matches_ignore_plural(unit, "week") => ok(60 * 60 * 24 * 7),
            _ => (0, false),
        }
    }
}

/// `4995` as `4,995` (`localizeNumbers`, for English).
#[must_use]
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Parses a duration such as `"1w 2h"`, `"5s3h4w"`, `"5 days 12 hours"`, or a bare number
/// (multiplied by `no_unit_multiplier`). Units are lowercase `w d h m s` (+ `mo`, long forms).
/// Returns seconds, or -1 if the input is invalid.
pub fn parse_duration_to_seconds(input: &str, no_unit_multiplier: u64) -> i64 {
    if input.is_empty() {
        return -1;
    }
    let trimmed: Vec<char> = input.trim_matches(is_space).chars().collect();
    let input = trimmed.as_slice();
    let mut current: u64 = 0;
    let mut visiting_number = true; // must start with a number
    let mut number_start = 0usize;
    let mut pos: isize = 0;
    while (pos as usize) < input.len() {
        let mut c = input[pos as usize];
        if visiting_number && !is_digit(c) {
            let parsed = to_u32_or_zero(&input[number_start..pos as usize]);
            if is_space(c) {
                pos = detail::skip_space(input, pos as usize) + 1;
                if pos as usize >= input.len() {
                    return -1; // "40  " cannot happen after trimming
                }
                c = input[pos as usize];
            }
            let _ = c;
            let (mult, ok) = detail::find_unit_multiplier_to_sec(input, &mut pos);
            if !ok {
                return -1;
            }
            current = current.wrapping_add(parsed.wrapping_mul(mult));
            visiting_number = false;
        } else if !visiting_number && !is_space(c) {
            if !is_digit(c) {
                return -1; // expected a digit
            }
            visiting_number = true;
            number_start = pos as usize;
        }
        pos += 1;
    }
    if visiting_number {
        if number_start != 0 {
            return -1; // "1w 3s 70": 70 what?
        }
        current = current.wrapping_add(to_u32_or_zero(input).wrapping_mul(no_unit_multiplier));
    }
    current as i64
}

// ---- strings ----------------------------------------------------------------------------

/// `starts_with` or `contains` of `needle` in `haystack` (optionally case-insensitive).
pub fn starts_with_or_contains(
    haystack: &str,
    needle: &str,
    case_sensitive: bool,
    starts_with: bool,
) -> bool {
    let (h, n) = if case_sensitive {
        (haystack.to_owned(), needle.to_owned())
    } else {
        (haystack.to_lowercase(), needle.to_lowercase())
    };
    if starts_with {
        h.starts_with(&n)
    } else {
        h.contains(&n)
    }
}

/// True if `s` contains no letters, i.e. no character in Unicode general category `L`
/// (`Lu`, `Ll`, `Lt`, `Lm`, `Lo`). C++ matches the regex `\p{L}`.
pub fn is_neutral(s: &str) -> bool {
    !s.chars().any(|c| {
        matches!(
            get_general_category(c),
            GeneralCategory::UppercaseLetter
                | GeneralCategory::LowercaseLetter
                | GeneralCategory::TitlecaseLetter
                | GeneralCategory::ModifierLetter
                | GeneralCategory::OtherLetter
        )
    })
}

/// `<a href="URL">URL</a>`, with a `file:///` prefix when `file`.
pub fn format_rich_link(url: &str, file: bool) -> String {
    format_rich_named_link(url, url, file)
}

/// `<a href="URL">NAME</a>`, with a `file:///` prefix when `file`.
pub fn format_rich_named_link(url: &str, name: &str, file: bool) -> String {
    format!(
        "<a href=\"{}{url}\">{name}</a>",
        if file { "file:///" } else { "" }
    )
}

/// Truncates to `max_width` UTF-16 units and appends `...`.
///
/// Deviation: C++ may cut a surrogate pair in half; this backs off to a character boundary.
pub fn shorten_string(s: &str, max_width: usize) -> String {
    let mut units = 0usize;
    let mut cut = s.len();
    for (idx, c) in s.char_indices() {
        if units + c.len_utf16() > max_width {
            cut = idx;
            break;
        }
        units += c.len_utf16();
    }
    if cut == s.len() {
        s.to_owned()
    } else {
        format!("{}...", &s[..cut])
    }
}

/// A number with commas between groups of three digits. C++ uses the system's separators.
pub fn localize_number(number: i64) -> String {
    let digits = number.unsigned_abs().to_string();
    let mut text = String::new();
    if number < 0 {
        text.push('-');
    }
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// `999` → `999`, `1500` → `1K`.
pub fn k_format_numbers(number: i32) -> String {
    if number < 1000 {
        number.to_string()
    } else {
        format!("{}K", number / 1000)
    }
}

/// The user's name, with a trailing comma when it is the first word and `mention_with_comma`.
pub fn format_user_mention(
    user_name: &str,
    is_first_word: bool,
    mention_with_comma: bool,
) -> String {
    let mut s = user_name.to_owned();
    if is_first_word && mention_with_comma {
        s.push(',');
    }
    s
}

/// Splits `list` into batches of at most `batch_size` (C++ default 100).
pub fn split_list_into_batches<T: Clone>(list: &[T], batch_size: usize) -> Vec<Vec<T>> {
    if batch_size == 0 {
        return Vec::new();
    }
    list.chunks(batch_size).map(<[T]>::to_vec).collect()
}

/// Ordering used to sort emote names: case-insensitive first, then (so `LuL` and `LUL` have a
/// stable order) case-sensitively descending. Returns "is `a` before `b`".
pub fn compare_emote_strings(a: &str, b: &str) -> bool {
    let fold = |s: &str| s.chars().map(simple_lower).collect::<Vec<_>>();
    match fold(a)
        .iter()
        .map(|c| *c as u32)
        .cmp(fold(b).iter().map(|c| *c as u32))
    {
        Ordering::Equal => cmp_utf16(a, b) == Ordering::Greater,
        ord => ord == Ordering::Less,
    }
}

/// Simple (1:1) lowercase mapping; characters that lowercase to several keep the first one.
fn simple_lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Compare by UTF-16 code units, like `QString::operator<`.
fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

/// Replaces `U+E0002` (not preceded by another one) with a zero-width joiner (`U+200D`).
///
/// See <https://mm2pl.github.io/emoji_rfc.pdf>.
pub fn unescape_zero_width_joiner(escaped: &str) -> String {
    const ESCAPE: char = '\u{E0002}';
    let mut out = String::with_capacity(escaped.len());
    let mut prev_escape = false;
    for c in escaped.chars() {
        if c == ESCAPE && !prev_escape {
            out.push('\u{200D}');
        } else {
            out.push(c);
        }
        prev_escape = c == ESCAPE;
    }
    out
}

// ---- code point indexing ----------------------------------------------------------------

/// Number of Unicode code points (Twitch emote ranges count these, not UTF-16 units).
pub fn codepoint_length(s: &str) -> usize {
    s.chars().count()
}

/// The slice covering code points `[begin, end)`; empty if out of range or `end <= begin`.
pub fn codepoint_slice(s: &str, begin: isize, end: isize) -> &str {
    if end <= begin || begin < 0 {
        return "";
    }
    let (begin, end) = (begin as usize, end as usize);
    let mut indices = s
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(s.len()));
    let (Some(b), Some(e)) = (indices.nth(begin), indices.nth(end - begin - 1)) else {
        return "";
    };
    // `end` past the number of code points: `nth` runs out before reaching it.
    if end > s.chars().count() {
        return "";
    }
    s.get(b..e).unwrap_or("")
}

// ---- split_once -------------------------------------------------------------------------

/// Splits at the first `needle`: `(before, after)`; `(haystack, "")` if absent.
pub fn split_once<'a>(haystack: &'a str, needle: &str) -> (&'a str, &'a str) {
    haystack.split_once(needle).unwrap_or((haystack, ""))
}

/// [`split_once`] for byte slices.
pub fn split_once_bytes<'a>(haystack: &'a [u8], needle: &[u8]) -> (&'a [u8], &'a [u8]) {
    if needle.is_empty() {
        return (&haystack[..0], haystack);
    }
    match haystack.windows(needle.len()).position(|w| w == needle) {
        Some(i) => (&haystack[..i], &haystack[i + needle.len()..]),
        None => (haystack, &haystack[haystack.len()..]),
    }
}

/// The Unix time in seconds of an ISO 8601 date with a time zone.
pub fn unix_seconds(text: &str) -> Option<i64> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_second)
}

/// The Unix time in milliseconds now.
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// The Unix time in milliseconds of an ISO 8601 date with a time zone.
pub fn unix_ms(text: &str) -> Option<i64> {
    text.parse::<jiff::Timestamp>()
        .ok()
        .map(jiff::Timestamp::as_millisecond)
}
