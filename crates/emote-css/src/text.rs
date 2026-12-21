// SPDX-License-Identifier: MIT
//! Small text and number helpers (port of the "Strings and numbers" section of
//! `DggCssAnimation.cpp`, plus `parseNumberPrefix`).

use crate::calc::{CalcKind, eval_calc, is_calc_expression};

/// C `isspace` in the "C" locale.
pub(crate) fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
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
    // Only ASCII bytes were removed, so both ends are char boundaries.
    &s[start..end]
}

/// ASCII lower case.
pub(crate) fn lower(s: &str) -> String {
    s.to_ascii_lowercase()
}

/// The byte after a CSS escape that starts at `slash`. `None` means the escape is incomplete or
/// starts at an invalid string boundary.
fn skip_css_escape(s: &str, slash: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = slash.checked_add(1)?;
    let first = *bytes.get(i)?;
    if first.is_ascii_hexdigit() {
        let mut digits = 0;
        while i < bytes.len() && digits < 6 && bytes[i].is_ascii_hexdigit() {
            i += 1;
            digits += 1;
        }
        // CSS consumes one whitespace character after a hexadecimal escape (CRLF is one pair).
        if i < bytes.len() && is_space(bytes[i]) {
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                i += 2;
            } else {
                i += 1;
            }
        }
        return Some(i);
    }
    if matches!(first, b'\n' | b'\r' | 0x0c) {
        if first == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
            return Some(i + 2);
        }
        return Some(i + 1);
    }
    let ch = s.get(i..)?.chars().next()?;
    Some(i + ch.len_utf8())
}

/// Splits at `sep` outside of parentheses, brackets and quoted strings. Escaped separators are
/// kept in their original token.
pub(crate) fn split_top(s: &str, sep: u8) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\'
            && let Some(end) = skip_css_escape(s, i)
        {
            i = end;
            continue;
        }
        if quote != 0 {
            if c == quote || c == b'\n' || c == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
        } else if c == b'(' || c == b'[' {
            depth += 1;
        } else if c == b')' || c == b']' {
            depth = depth.saturating_sub(1);
        } else if c == sep && depth == 0 {
            out.push(trim(&s[start..i]));
            start = i + 1;
        }
        i += 1;
    }
    out.push(trim(&s[start..]));
    out
}

/// Splits at white space outside of parentheses, brackets and quoted strings. Escaped whitespace
/// (including the optional terminator of a hexadecimal escape) stays inside its token.
pub(crate) fn split_space(s: &str) -> Vec<&str> {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut quote = 0u8;
    let mut start: Option<usize> = None;
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'\\'
            && let Some(end) = skip_css_escape(s, i)
        {
            if start.is_none() {
                start = Some(i);
            }
            i = end;
            continue;
        }
        if quote != 0 {
            if c == quote || c == b'\n' || c == b'\r' {
                quote = 0;
            }
            i += 1;
            continue;
        }
        if c == b'"' || c == b'\'' {
            quote = c;
            if start.is_none() {
                start = Some(i);
            }
        } else if c == b'(' || c == b'[' {
            depth += 1;
            if start.is_none() {
                start = Some(i);
            }
        } else if c == b')' || c == b']' {
            depth = depth.saturating_sub(1);
        }
        if is_space(c) && depth == 0 {
            if let Some(st) = start.take() {
                out.push(&s[st..i]);
            }
        } else if start.is_none() {
            start = Some(i);
        }
        i += 1;
    }
    if let Some(st) = start {
        out.push(&s[st..]);
    }
    out
}

/// The CSS number at the start of `text` (`12`, `-.5`, `1.5e3`), and how many bytes it takes.
///
/// This doesn't depend on the locale. Nothing is returned if `text` doesn't start with a number
/// (`inf`, `nan` and hex don't count) or if the number isn't finite.
#[must_use]
pub fn parse_number_prefix(text: &str) -> Option<(f64, usize)> {
    let b = text.as_bytes();
    let is_digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);

    let mut i = 0;
    let mut negative = false;
    if matches!(b.first(), Some(b'+' | b'-')) {
        negative = b[0] == b'-';
        i += 1;
    }
    let number_start = i;

    let mut mantissa = 0.0f64;
    let mut exponent = 0i32;
    let mut digits = 0usize;
    while is_digit(i) {
        mantissa = mantissa * 10.0 + f64::from(b[i] - b'0');
        digits += 1;
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        let mut fraction = 0usize;
        while is_digit(j) {
            mantissa = mantissa * 10.0 + f64::from(b[j] - b'0');
            exponent -= 1;
            fraction += 1;
            j += 1;
        }
        if digits > 0 || fraction > 0 {
            // "5." is a number, "." isn't
            digits += fraction;
            i = j;
        }
    }
    if digits == 0 {
        return None;
    }

    if matches!(b.get(i), Some(b'e' | b'E')) {
        // `1em` is a 1 and a unit, `1e3` is a number
        let mut j = i + 1;
        let mut negative_exponent = false;
        if matches!(b.get(j), Some(b'+' | b'-')) {
            negative_exponent = b[j] == b'-';
            j += 1;
        }
        if is_digit(j) {
            let mut value = 0i32;
            while is_digit(j) {
                value = (value * 10 + i32::from(b[j] - b'0')).min(100_000);
                j += 1;
            }
            exponent += if negative_exponent { -value } else { value };
            i = j;
        }
    }

    let mut value;
    if mantissa < 9_007_199_254_740_992.0 && exponent.abs() <= 22 {
        // both are exact doubles, so this one operation is correctly rounded
        let scale = 10f64.powi(exponent.abs());
        value = if exponent < 0 {
            mantissa / scale
        } else {
            mantissa * scale
        };
    } else {
        // very long, very large or very small: let the standard library round it
        value = text[number_start..i].parse::<f64>().ok()?;
    }
    if negative {
        value = -value;
    }
    if !value.is_finite() {
        return None;
    }
    Some((value, i))
}

/// The whole of `s` as a number, nothing else.
pub(crate) fn parse_number(s: &str) -> Option<f64> {
    let s = trim(s);
    match parse_number_prefix(s) {
        Some((value, consumed)) if consumed == s.len() => Some(value),
        _ => {
            // `calc(2 * 3)` is a number, too
            if is_calc_expression(s)
                && let Some(calc) = eval_calc(s)
                && calc.kind == CalcKind::Number
            {
                return Some(calc.value);
            }
            None
        }
    }
}

/// `number` + `unit` (lower case, possibly empty).
pub(crate) fn parse_dimension(s: &str) -> Option<(f64, String)> {
    let s = trim(s);
    if is_calc_expression(s) {
        // `calc(76px * -15)`: handed on as the value and its unit (px, ms or none)
        let calc = eval_calc(s)?;
        return Some(match calc.kind {
            CalcKind::Length => (calc.value, "px".to_owned()),
            CalcKind::Time => (calc.value, "ms".to_owned()),
            CalcKind::Number => (calc.value, String::new()),
        });
    }
    let b = s.as_bytes();
    let mut split = b.len();
    while split > 0 && (b[split - 1].is_ascii_alphabetic() || b[split - 1] == b'%') {
        split -= 1;
    }
    let unit = lower(&s[split..]);
    let number = parse_number(&s[..split])?;
    Some((number, unit))
}

/// A time in milliseconds.
pub(crate) fn parse_time_ms(s: &str) -> Option<f64> {
    let (v, unit) = parse_dimension(s)?;
    let ms = match unit.as_str() {
        "ms" => v,
        "s" => v * 1000.0,
        _ => return None,
    };
    // `1e306s` is a finite number and not finite milliseconds
    ms.is_finite().then_some(ms)
}

/// An angle in degrees. A bare `0` is allowed, too.
pub(crate) fn parse_angle_deg(s: &str) -> Option<f64> {
    let (v, unit) = parse_dimension(s)?;
    match unit.as_str() {
        "" => (v == 0.0).then_some(0.0),
        "deg" => Some(v),
        "rad" => Some(v * 180.0 / std::f64::consts::PI),
        "grad" => Some(v * 0.9),
        "turn" => Some(v * 360.0),
        _ => None,
    }
}

pub(crate) fn clamp(v: f64, lo: f64, hi: f64) -> f64 {
    hi.min(lo.max(v))
}

pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// The text inside the parentheses of `name(...)`, if `call` is that. `name` is lower case.
pub(crate) fn call_args<'a>(call: &'a str, name: &str) -> Option<&'a str> {
    let call = trim(call);
    let b = call.as_bytes();
    if b.len() <= name.len() + 1 || b[b.len() - 1] != b')' {
        return None;
    }
    if !b[..name.len()].eq_ignore_ascii_case(name.as_bytes()) || b[name.len()] != b'(' {
        return None;
    }
    call.get(name.len() + 1..call.len() - 1)
}
