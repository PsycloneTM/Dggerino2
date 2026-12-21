// SPDX-License-Identifier: MIT
//! Shared enums (port of `common/enums/*`).
//!
//! `MessageContext` lives in [`crate::message_sink`] next to the trait that uses it and is
//! re-exported here. The integer values are the ones the C++ settings store; the
//! `EnumSetting` encoding itself is decided in ADR-003.

pub use crate::message_sink::MessageContext;

/// How to guide the user away from a message Twitch would discard (`MessageOverflow`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MessageOverflow {
    /// Allow overflowing characters in the input box but highlight them in red. The default of
    /// the `messageOverflow` setting.
    #[default]
    Highlight = 0,
    /// Prevent more characters from being inserted.
    Prevent = 1,
    /// Do nothing.
    Allow = 2,
}

impl MessageOverflow {
    /// The enum from its C++ integer value.
    pub const fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::Highlight),
            1 => Some(Self::Prevent),
            2 => Some(Self::Allow),
            _ => None,
        }
    }

    /// The C++ integer value.
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

/// How a user's name is shown (`UsernameDisplayMode`). The values start at 1 like the C++.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UsernameDisplayMode {
    /// The display name, disregarding the localized name: `forsen`, `testaccount_420`.
    Username = 1,
    /// The display name or the localized name: `forsen`, `테스트계정420`.
    LocalizedName = 2,
    /// The display name and, if it exists, the localized name: `testaccount_420 (테스트계정420)`.
    /// The default of the `usernameDisplayMode` setting.
    #[default]
    UsernameAndLocalizedName = 3,
}

impl UsernameDisplayMode {
    /// The enum from its C++ integer value.
    pub const fn from_i32(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Username),
            2 => Some(Self::LocalizedName),
            3 => Some(Self::UsernameAndLocalizedName),
            _ => None,
        }
    }

    /// The C++ integer value.
    pub const fn as_i32(self) -> i32 {
        self as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_overflow_values() {
        for v in [
            MessageOverflow::Highlight,
            MessageOverflow::Prevent,
            MessageOverflow::Allow,
        ] {
            assert_eq!(MessageOverflow::from_i32(v.as_i32()), Some(v));
        }
        assert_eq!(MessageOverflow::from_i32(3), None);
        assert_eq!(MessageOverflow::from_i32(-1), None);
        assert_eq!(MessageOverflow::default(), MessageOverflow::Highlight);
    }

    #[test]
    fn username_display_mode_values_start_at_one() {
        assert_eq!(UsernameDisplayMode::Username.as_i32(), 1);
        assert_eq!(UsernameDisplayMode::LocalizedName.as_i32(), 2);
        assert_eq!(UsernameDisplayMode::UsernameAndLocalizedName.as_i32(), 3);
        assert_eq!(UsernameDisplayMode::from_i32(0), None);
        for v in 1..=3 {
            assert_eq!(
                UsernameDisplayMode::from_i32(v).map(|m| m.as_i32()),
                Some(v)
            );
        }
    }
}
