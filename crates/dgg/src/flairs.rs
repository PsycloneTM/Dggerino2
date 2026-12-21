// SPDX-License-Identifier: MIT
//! Flair ids the code has to know. Port of `DggFlairs.hpp`.

/// The flair that is the tier badge (and colour) of a subscription tier (1 to 5), or `None` for any
/// other tier. The only place that names these ids: the site renumbering a tier flair is one edit
/// here.
#[must_use]
pub const fn tier_flair_name(tier: i32) -> Option<&'static str> {
    match tier {
        1 => Some("flair13"),
        2 => Some("flair1"),
        3 => Some("flair3"),
        4 => Some("flair8"),
        5 => Some("flair42"),
        _ => None,
    }
}
