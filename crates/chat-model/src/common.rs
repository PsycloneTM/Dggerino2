// SPDX-License-Identifier: MIT
//! Small shared constants and enums (port of `common/Common.hpp`).
//!
//! Not ported (see DEVIATIONS.md): the Qt keyboard-modifier constants (UI), `weakOf` (use
//! `Arc::downgrade`), `DeleteLater` and `QObjectPtr` (Qt).

/// The Chatterino wiki.
pub const LINK_CHATTERINO_WIKI: &str = "https://wiki.chatterino.com";
/// The Chatterino Discord invite.
pub const LINK_CHATTERINO_DISCORD: &str = "https://discord.gg/7Y5AYhAK4z";
/// The Chatterino source code.
pub const LINK_CHATTERINO_SOURCE: &str = "https://github.com/Chatterino/chatterino2";
/// The 7TV Discord invite.
pub const LINK_SEVENTV_DISCORD: &str = "https://discord.gg/7TV";
/// The destiny.gg Discord invite.
pub const LINK_DGG_DISCORD: &str = "https://discord.com/invite/destiny";

/// The Twitch player URL with `%1` where the channel name goes. See [`twitch_player_url`].
pub const TWITCH_PLAYER_URL: &str = "https://player.twitch.tv/?channel=%1&parent=twitch.tv";

/// The label shown for a user who is not logged in.
pub const ANONYMOUS_USERNAME_LABEL: &str = " - anonymous - ";

/// The Twitch player URL for `channel` (`TWITCH_PLAYER_URL.arg(channel)`).
pub fn twitch_player_url(channel: &str) -> String {
    TWITCH_PLAYER_URL.replacen("%1", channel, 1)
}

/// What a split's tab shows (`HighlightState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum HighlightState {
    /// Nothing.
    #[default]
    None,
    /// A highlighted message arrived.
    Highlighted,
    /// A new message arrived.
    NewMessage,
}

/// What a copy of selected messages contains (`CopyMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CopyMode {
    /// Everything.
    Everything,
    /// Everything except the reply context.
    EverythingButReplies,
    /// Only text and emotes.
    OnlyTextAndEmotes,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_url_substitutes_the_channel() {
        assert_eq!(
            twitch_player_url("forsen"),
            "https://player.twitch.tv/?channel=forsen&parent=twitch.tv"
        );
        // only the first placeholder, and a `%1` in the name is not substituted again
        assert_eq!(
            twitch_player_url("a%1b"),
            "https://player.twitch.tv/?channel=a%1b&parent=twitch.tv"
        );
    }

    #[test]
    fn highlight_state_order_matches_the_c_plus_plus_enum() {
        // `None < Highlighted < NewMessage` (tabs keep the maximum)
        assert!(HighlightState::None < HighlightState::Highlighted);
        assert!(HighlightState::Highlighted < HighlightState::NewMessage);
    }
}
