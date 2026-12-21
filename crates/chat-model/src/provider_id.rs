// SPDX-License-Identifier: MIT
//! Which chat service something belongs to (port of `common/ProviderId.hpp`).

/// A chat provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderId {
    /// Twitch.
    Twitch,
    /// Kick.
    Kick,
    /// destiny.gg.
    Dgg,
}
