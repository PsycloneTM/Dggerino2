// SPDX-License-Identifier: MIT
//! Strings, numbers and block scanning (port of the first sections of `DggEmoteCss.cpp`:
//! "Strings", "Numbers" and "Block scanning").
//!
//! Everything works on UTF-8 bytes. Only ASCII characters are ever split on, so every piece is
//! valid UTF-8 again.

use crate::calc::{CalcKind, eval_calc, is_calc_expression};
use crate::text::parse_number_prefix;

/// `isspace` as `DggEmoteCss.cpp` has it (no vertical tab).
pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | 0x0c)
}

/// Letters, digits, `_`, `-` and everything outside ASCII.
pub(crate) fn is_ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80
}

/// `s` without leading and trailing white space.
pub(crate) fn trim(s: &str) -> &str {
    let b = s.as_bytes();
    let mut start = 0;
    let mut end = b.len();
    while start < end && is_space(b[start]) {
        start += 1;
    }
    while end > start && is_space(b[end - 1]) {
        end -= 1;
    }
    s.get(start..end).unwrap_or("")
}

/// ASCII lower case.
pub(crate) fn to_lower(s: &str) -> String {
    s.to_ascii_lowercase()
}

/// `s[from..]`, or nothing if `from` is out of range or not on a character boundary.
pub(crate) fn tail(s: &str, from: usize) -> &str {
    s.get(from..).unwrap_or("")
}

/// `s[from..to]`, or nothing if the range is bad.
pub(crate) fn part(s: &str, from: usize, to: usize) -> &str {
    s.get(from..to).unwrap_or("")
}

/// Bytes that were cut at ASCII characters out of a `str`.
pub(crate) fn from_bytes(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    }
}

/// Splits at `sep`, but not inside quotes, parentheses or brackets. The pieces are not trimmed.
pub(crate) fn split_top_level(s: &str, sep: u8) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut escaped = false;

    for &c in s.as_bytes() {
        if quote != 0 {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote || c == b'\n' || c == b'\r' {
                // a newline ends a string
                quote = 0;
            }
            continue;
        }
        if escaped {
            cur.push(c);
            escaped = false;
            continue;
        }
        if c == b'\\' {
            cur.push(c);
            escaped = true;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            cur.push(c);
            continue;
        }
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth -= 1;
        }

        if c == sep && depth <= 0 {
            out.push(from_bytes(std::mem::take(&mut cur)));
        } else {
            cur.push(c);
        }
    }
    out.push(from_bytes(cur));
    out
}

/// Splits at white space, but not inside quotes, escaped sequences or component-value blocks.
pub(crate) fn split_whitespace(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Vec<u8> = Vec::new();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut escaped = false;

    for &c in s.as_bytes() {
        if quote != 0 {
            cur.push(c);
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote || c == b'\n' || c == b'\r' {
                quote = 0;
            }
            continue;
        }
        if escaped {
            cur.push(c);
            escaped = false;
            continue;
        }
        if c == b'\\' {
            cur.push(c);
            escaped = true;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            cur.push(c);
            continue;
        }
        if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth -= 1;
        }

        if is_space(c) && depth <= 0 {
            if !cur.is_empty() {
                out.push(from_bytes(std::mem::take(&mut cur)));
            }
        } else {
            cur.push(c);
        }
    }
    if !cur.is_empty() {
        out.push(from_bytes(cur));
    }
    out
}

/// Parses a number starting at `*pos` and moves `*pos` behind it.
pub(crate) fn parse_number_at(s: &str, pos: &mut usize) -> Option<f64> {
    // Not a locale-dependent parser, see `parse_number_prefix`.
    let rest = s.get(*pos..)?;
    let (value, consumed) = parse_number_prefix(rest)?;
    *pos += consumed;
    Some(value)
}

/// `calc()` (also `min()`, `max()`, `clamp()`) of the given type, resolved: the number, px or ms.
/// Every value of the stylesheet that is a number, a length or a time goes through here, so that
/// `emotes.css` can write `calc(76px * -15)` wherever it could write `-1140px`.
fn parse_calc_of_kind(s: &str, kind: CalcKind) -> Option<f64> {
    let s = trim(s);
    if !is_calc_expression(s) {
        return None;
    }
    let value = eval_calc(s)?;
    if value.kind != kind || !value.value.is_finite() {
        return None;
    }
    Some(value.value)
}

/// A bare number (`1.25`, `3`), or a `calc()` that makes one.
pub(crate) fn parse_number(s: &str) -> Option<f64> {
    let s = trim(s);
    let mut pos = 0;
    match parse_number_at(s, &mut pos) {
        Some(value) if pos == s.len() => Some(value),
        _ => parse_calc_of_kind(s, CalcKind::Number),
    }
}

/// `12px`, `-0.5px`, a bare `0`, or a `calc()` that makes a length (`calc(76px * -15)`).
pub(crate) fn parse_length_px(s: &str) -> Option<f64> {
    let s = trim(s);
    let mut pos = 0;
    let Some(value) = parse_number_at(s, &mut pos) else {
        return parse_calc_of_kind(s, CalcKind::Length);
    };
    let unit = tail(s, pos);
    if unit.eq_ignore_ascii_case("px") || (unit.is_empty() && value == 0.0) {
        Some(value)
    } else {
        None
    }
}

/// `1.3s`, `.67s`, `250ms`, in milliseconds, or a `calc()` that makes a time.
pub(crate) fn parse_time_ms(s: &str) -> Option<f64> {
    let s = trim(s);
    let mut pos = 0;
    let Some(value) = parse_number_at(s, &mut pos) else {
        return parse_calc_of_kind(s, CalcKind::Time);
    };
    let unit = tail(s, pos);
    let ms = if unit.eq_ignore_ascii_case("s") {
        value * 1000.0
    } else if unit.eq_ignore_ascii_case("ms") {
        value
    } else {
        return None;
    };
    // `1e306s` is finite as a number and not as milliseconds
    ms.is_finite().then_some(ms)
}

/// The stylesheet without comments (an unterminated one swallows the rest) and carriage returns.
pub(crate) fn strip_comments(css: &str) -> String {
    let b = css.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut quote = 0u8;
    let mut escaped = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\r' {
            i += 1;
            continue;
        }
        if quote != 0 {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == quote || c == b'\n' {
                // A newline ends a string (CSS "bad string"), matching `find_closing_brace`.
                quote = 0;
            }
            i += 1;
            continue;
        }
        if c == b'\\' && i + 1 < b.len() {
            out.push(c);
            if b[i + 1] != b'\r' {
                out.push(b[i + 1]);
            }
            i += 2;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            out.push(c);
            i += 1;
            continue;
        }
        if c == b'/' && i + 1 < b.len() && b[i + 1] == b'*' {
            let Some(end) = find_from(b, b"*/", i + 2) else {
                break;
            };
            i = end + 2;
            out.push(b' ');
            continue;
        }
        out.push(c);
        i += 1;
    }
    from_bytes(out)
}

fn find_from(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || from > haystack.len() {
        return None;
    }
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| p + from)
}

/// The index of the `}` that closes the `{` at `open`.
pub(crate) fn find_closing_brace(s: &str, open: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut i = open;
    while i < bytes.len() {
        let byte = bytes[i];
        if quote != 0 {
            if byte == b'\\' {
                i = i.saturating_add(2);
                continue;
            }
            if byte == quote || byte == b'\n' || byte == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if byte == b'\\' {
            i = i.saturating_add(2);
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            quote = byte;
        } else if byte == b'{' {
            depth += 1;
        } else if byte == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
            if depth < 0 {
                return None;
            }
        }
        i += 1;
    }
    None
}

/// The next top-level `{` or `;` outside strings and component-value blocks.
fn next_block_delimiter(bytes: &[u8], from: usize) -> Option<(usize, u8)> {
    let mut i = from;
    let mut quote = 0u8;
    let mut escaped = false;
    let mut depth = 0i32;
    while i < bytes.len() {
        let byte = bytes[i];
        if quote != 0 {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == quote || byte == b'\n' || byte == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if escaped {
            escaped = false;
            i += 1;
            continue;
        }
        if byte == b'\\' {
            escaped = true;
        } else if byte == b'"' || byte == b'\'' {
            quote = byte;
        } else if byte == b'(' || byte == b'[' {
            depth += 1;
        } else if byte == b')' || byte == b']' {
            depth -= 1;
        } else if depth == 0 && (byte == b'{' || byte == b';') {
            return Some((i, byte));
        }
        i += 1;
    }
    None
}

/// Calls `f(prelude, body)` for each `prelude { body }` in `css`. Statements like `@import ...;`
/// and stray text are skipped.
pub(crate) fn for_each_block<'a>(css: &'a str, mut f: impl FnMut(&'a str, &'a str)) {
    let bytes = css.as_bytes();
    let mut i = 0;
    while let Some((delimiter, kind)) = next_block_delimiter(bytes, i) {
        if kind == b';' {
            i = delimiter + 1;
            continue;
        }
        let Some(close) = find_closing_brace(css, delimiter) else {
            break;
        };
        f(
            trim(part(css, i, delimiter)),
            part(css, delimiter + 1, close),
        );
        i = close + 1;
    }
}

/// A `name: value` pair. `name` is lower case unless it's a custom property.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Decl {
    /// The property name.
    pub name: String,
    /// The value, trimmed and without `!important`.
    pub value: String,
    /// Whether the declaration had `!important`.
    pub important: bool,
}

/// The declarations of a block body.
pub(crate) fn parse_declarations(body: &str) -> Vec<Decl> {
    let mut out = Vec::new();
    for piece in split_top_level(body, b';') {
        let Some(colon) = piece.find(':') else {
            continue;
        };
        let name = trim(part(&piece, 0, colon));
        let mut value = trim(tail(&piece, colon + 1));
        if name.is_empty() || name.starts_with("//") {
            // commented out with `//`, which isn't CSS but is in there
            continue;
        }

        let mut decl = Decl {
            name: if name.starts_with("--") {
                name.to_owned()
            } else {
                to_lower(name)
            },
            ..Decl::default()
        };

        if let Some(bang) = value.rfind('!')
            && to_lower(trim(tail(value, bang + 1))) == "important"
        {
            decl.important = true;
            value = trim(part(value, 0, bang));
        }
        decl.value = value.to_owned();
        out.push(decl);
    }
    out
}
