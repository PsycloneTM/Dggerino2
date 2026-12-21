// SPDX-License-Identifier: MIT
//! A badge as shown in UI lists (port of `util/DisplayBadge`).

/// A badge's user-facing name paired with its internal badge name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct DisplayBadge {
    /// Name shown to the user.
    pub display_name: String,
    /// Internal badge name (e.g. the set id).
    pub badge_name: String,
}

impl DisplayBadge {
    /// Creates a display badge.
    pub fn new(display_name: impl Into<String>, badge_name: impl Into<String>) -> Self {
        Self {
            display_name: display_name.into(),
            badge_name: badge_name.into(),
        }
    }
}
