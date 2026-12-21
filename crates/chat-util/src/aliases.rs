// SPDX-License-Identifier: MIT
//! Strong string aliases. Ported from `src/common/Aliases.hpp`.
//!
//! Each alias is a `String` newtype. The C++ `NameView` types are plain `&str` here: every alias
//! implements `Borrow<str>`, so `HashMap<UserName, V>::get("name")` works without allocating.

macro_rules! string_alias {
    ($($(#[$doc:meta])* $name:ident),+ $(,)?) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub String);

        impl $name {
            /// The wrapped string.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl From<String> for $name {
            fn from(s: String) -> Self {
                Self(s)
            }
        }
        impl From<&str> for $name {
            fn from(s: &str) -> Self {
                Self(s.to_owned())
            }
        }
        impl AsRef<str> for $name {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }
        impl std::borrow::Borrow<str> for $name {
            fn borrow(&self) -> &str {
                &self.0
            }
        }
        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    )+};
}

string_alias! {
    /// A user's login name.
    UserName,
    /// A user's platform id.
    UserId,
    /// A URL.
    Url,
    /// A tooltip text.
    Tooltip,
    /// An emote id.
    EmoteId,
    /// An emote set id.
    EmoteSetId,
    /// An emote name.
    EmoteName,
    /// An emote author.
    EmoteAuthor,
}
