// SPDX-License-Identifier: MIT
//! Named font styles (port of `FontStyle` in `singletons/Fonts.hpp`). The actual fonts are a UI
//! concern; the model only says which style an element wants.

/// A font role used by message elements and the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FontStyle {
    /// Tiny.
    Tiny,
    /// Chat, small.
    ChatSmall,
    /// Chat, medium-small.
    ChatMediumSmall,
    /// Chat, medium (the default).
    #[default]
    ChatMedium,
    /// Chat, medium, bold.
    ChatMediumBold,
    /// Chat, medium, italic.
    ChatMediumItalic,
    /// Chat, large.
    ChatLarge,
    /// Chat, very large.
    ChatVeryLarge,
    /// Timestamps.
    TimestampMedium,
    /// UI, medium.
    UiMedium,
    /// UI, medium, bold.
    UiMediumBold,
    /// UI tabs.
    UiTabs,
}

impl FontStyle {
    /// True for the styles between `ChatStart` and `ChatEnd` in the C++ enum.
    pub fn is_chat(self) -> bool {
        matches!(
            self,
            Self::ChatSmall
                | Self::ChatMediumSmall
                | Self::ChatMedium
                | Self::ChatMediumBold
                | Self::ChatMediumItalic
                | Self::ChatLarge
                | Self::ChatVeryLarge
        )
    }
}
