// SPDX-License-Identifier: MIT
//! Recent chatters of a channel (port of `common/ChatterSet`).
//!
//! The C++ uses `cache::lru_cache`; see [`crate::lru`] for the replacement. Lower-casing uses Rust's Unicode
//! `to_lowercase`, which may differ from `QString::toLower` on rare characters.

use std::collections::HashSet;

use crate::lru::Lru;

/// A limited set of recent chatters that can be looked up by name, case-insensitively.
#[derive(Debug, Clone)]
pub struct ChatterSet {
    items: Lru<String>,
}

impl Default for ChatterSet {
    fn default() -> Self {
        Self::new()
    }
}

impl ChatterSet {
    /// How many chatters are kept per channel.
    pub const CHATTER_LIMIT: usize = 2000;

    /// Creates an empty set.
    pub fn new() -> Self {
        Self {
            items: Lru::new(Self::CHATTER_LIMIT),
        }
    }

    /// Adds a chatter (or refreshes it). The most recently seen casing wins.
    pub fn add_recent_chatter(&mut self, user_name: &str) {
        self.items
            .put(user_name.to_lowercase(), user_name.to_owned());
    }

    /// Keeps only chatters in `lower_case_usernames` and adds ones that are missing.
    ///
    /// Missing names are only added while there are fewer online names than the limit, so a huge
    /// list does not push out the chatters we know the casing of.
    pub fn update_online_chatters(&mut self, lower_case_usernames: &HashSet<String>) {
        let mut tmp = Lru::new(Self::CHATTER_LIMIT);
        for chatter in lower_case_usernames {
            if let Some(value) = self.items.get(chatter) {
                tmp.put(chatter.clone(), value.clone());
            } else if lower_case_usernames.len() < Self::CHATTER_LIMIT {
                tmp.put(chatter.clone(), chatter.clone());
            }
        }
        self.items = tmp;
    }

    /// Whether `user_name` is in the set (case-insensitive).
    pub fn contains(&self, user_name: &str) -> bool {
        self.items.exists(&user_name.to_lowercase())
    }

    /// Names starting with `prefix` (case-insensitive), in original casing, most recent first.
    pub fn filter_by_prefix(&self, prefix: &str) -> Vec<String> {
        let lower = prefix.to_lowercase();
        self.items
            .iter()
            .filter(|(key, _)| key.starts_with(&lower))
            .map(|(_, value)| value.clone())
            .collect()
    }

    /// All chatters as `(lower_case, original_case)`, most recent first.
    pub fn all(&self) -> Vec<(String, String)> {
        self.items
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}
