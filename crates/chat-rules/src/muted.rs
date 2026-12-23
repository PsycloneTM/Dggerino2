// SPDX-License-Identifier: MIT
//! Muted channels (`/pings/muted`), port of `Settings::isMutedChannel`, `mute` and `unmute`
//! in `src/singletons/Settings.cpp`, and the data behind `src/controllers/pings/*` (WP-306).

/// The channels that make no sound, as saved in `/pings/muted`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MutedChannels(Vec<String>);

impl MutedChannels {
    /// From the saved names.
    #[must_use]
    pub fn new(names: Vec<String>) -> Self {
        Self(names)
    }

    /// The names to save.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.0
    }

    /// Whether `channel` is muted, ignoring case.
    #[must_use]
    pub fn is_muted(&self, channel: &str) -> bool {
        let channel = channel.to_lowercase();
        self.0.iter().any(|name| name.to_lowercase() == channel)
    }

    /// Mutes `channel`, once.
    pub fn mute(&mut self, channel: &str) {
        if !self.is_muted(channel) {
            self.0.push(channel.to_owned());
        }
    }

    /// Unmutes `channel`.
    pub fn unmute(&mut self, channel: &str) {
        let channel = channel.to_lowercase();
        self.0.retain(|name| name.to_lowercase() != channel);
    }
}
