// SPDX-License-Identifier: MIT
//! Lenient number extraction. Ported from `src/util/FuzzyConvert.*`.

/// First maximal run matching `[0-9]+(\.[0-9]+)?` (or `[0-9]+` when `allow_fraction` is false).
fn find_number(s: &str, allow_fraction: bool) -> Option<&str> {
    let bytes = s.as_bytes();
    let start = bytes.iter().position(u8::is_ascii_digit)?;
    let mut end = start;
    while bytes.get(end).is_some_and(u8::is_ascii_digit) {
        end += 1;
    }
    if allow_fraction && bytes.get(end) == Some(&b'.') {
        let mut frac_end = end + 1;
        while bytes.get(frac_end).is_some_and(u8::is_ascii_digit) {
            frac_end += 1;
        }
        if frac_end > end + 1 {
            end = frac_end;
        }
    }
    s.get(start..end)
}

/// First run of digits parsed as `i32`; `default` if none. Like Qt's `toInt`, an overflowing
/// run yields 0.
pub fn fuzzy_to_int(s: &str, default: i32) -> i32 {
    find_number(s, false).map_or(default, |m| m.parse().unwrap_or(0))
}

/// First `digits[.digits]` run parsed as `f32`; `default` if none.
pub fn fuzzy_to_float(s: &str, default: f32) -> f32 {
    find_number(s, true).map_or(default, |m| m.parse().unwrap_or(0.0))
}
