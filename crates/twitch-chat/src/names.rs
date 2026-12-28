// SPDX-License-Identifier: MIT
//! Names of users, channels and colours as people type them. Ported from `src/util/Twitch.cpp`.

/// The colours that Twitch lets everybody choose for their name.
pub const COLORS: [&str; 15] = [
    "blue",
    "blue_violet",
    "cadet_blue",
    "chocolate",
    "coral",
    "dodger_blue",
    "firebrick",
    "golden_rod",
    "green",
    "hot_pink",
    "orange_red",
    "red",
    "sea_green",
    "spring_green",
    "yellow_green",
];

/// A user in a command: `name`, `@name` or `id:1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserRef {
    /// The login name.
    Name(String),
    /// The ID.
    Id(String),
}

impl UserRef {
    /// Reads what somebody typed (`parseUserNameOrID`).
    pub fn parse(input: &str) -> Self {
        match input.strip_prefix("id:") {
            Some(id) => Self::Id(id.to_owned()),
            None => Self::Name(strip_channel_name(input).to_owned()),
        }
    }
}

/// Removes an `@` before and a comma after a user name.
pub fn strip_user_name(name: &str) -> &str {
    let name = name.strip_prefix('@').unwrap_or(name);
    name.strip_suffix(',').unwrap_or(name)
}

/// Removes an `@` or `#` before and a comma after a channel name.
pub fn strip_channel_name(name: &str) -> &str {
    let name = name.strip_prefix(['@', '#']).unwrap_or(name);
    name.strip_suffix(',').unwrap_or(name)
}

/// The login name of a channel: without `#` and in lower case.
pub fn clean_channel_name(name: &str) -> String {
    name.strip_prefix('#').unwrap_or(name).to_lowercase()
}

/// Whether this can be a user's name in any case (`twitchUserNameRegexp`).
pub fn is_user_name(name: &str) -> bool {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    (1..=25).contains(&name.len()) && !name.starts_with('_') && name.chars().all(is_word)
}

/// Whether this can be a login name, which starts in lower case (`twitchUserLoginRegexp`).
pub fn is_user_login(name: &str) -> bool {
    is_user_name(name) && !name.starts_with(|c: char| c.is_ascii_uppercase())
}

/// The API's name for a colour such as `BlueViolet` (`cleanHelixColorName`).
pub fn clean_color_name(color: &str) -> String {
    let color = color.to_lowercase();
    let known = COLORS.iter().find(|known| known.replace('_', "") == color);
    known.map_or(color, |known| (*known).to_owned())
}

/// The address of Twitch's own user card.
pub fn user_card_url(channel: &str, user: &str) -> String {
    format!("https://www.twitch.tv/popout/{channel}/viewercard/{user}")
}

/// Port of `tests/src/UtilTwitch.cpp`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_names_are_stripped() {
        for (input, expected) in [
            ("pajlada", "pajlada"),
            ("Pajlada", "Pajlada"),
            ("@Pajlada", "Pajlada"),
            ("@Pajlada,", "Pajlada"),
            ("@@Pajlada,", "@Pajlada"),
            ("@@Pajlada,,", "@Pajlada,"),
            ("", ""),
            ("@", ""),
            (",", ""),
            // Commands are split at spaces before.
            (", ", ", "),
            (" @", " @"),
        ] {
            assert_eq!(strip_user_name(input), expected);
        }
    }

    #[test]
    fn channel_names_are_stripped() {
        for (input, expected) in [
            ("pajlada", "pajlada"),
            ("Pajlada", "Pajlada"),
            ("@Pajlada", "Pajlada"),
            ("#Pajlada", "Pajlada"),
            ("#Pajlada,", "Pajlada"),
            ("@@Pajlada,", "@Pajlada"),
            // Only one character in front is removed.
            ("#@Pajlada,", "@Pajlada"),
            ("@@Pajlada,,", "@Pajlada,"),
            ("", ""),
            ("@", ""),
            (",", ""),
            (", ", ", "),
            (" #", " #"),
        ] {
            assert_eq!(strip_channel_name(input), expected);
            assert_eq!(UserRef::parse(input), UserRef::Name(expected.to_owned()));
        }
        for id in ["123", ""] {
            let parsed = UserRef::parse(&format!("id:{id}"));
            assert_eq!(parsed, UserRef::Id(id.to_owned()));
        }
    }

    #[test]
    fn valid_names() {
        for name in ["pajlada", "k", "testaccount_420", "3v", "ron", "bits"] {
            assert!(is_user_login(name) && is_user_name(name), "{name}");
        }
        for name in ["_pajlada", "@pajlada", "pajlada!", "pajlada,", ""] {
            assert!(!is_user_login(name) && !is_user_name(name), "{name}");
        }
        for name in ["PAJLADA", "Pajlada", "3V", "Ron", "Bits"] {
            assert!(is_user_name(name), "{name}");
        }
        assert!(!is_user_login("Pajlada"));
    }

    #[test]
    fn colors() {
        for (input, expected) in [
            ("foo", "foo"),
            ("BlueViolet", "blue_violet"),
            ("blueviolet", "blue_violet"),
            ("DODGERBLUE", "dodger_blue"),
            ("caDEtblue", "cadet_blue"),
            ("goLDenrod", "golden_rod"),
            ("hoTPink", "hot_pink"),
            ("orANgered", "orange_red"),
            ("seAGreen", "sea_green"),
            ("spRInggreen", "spring_green"),
            ("yeLLowgreen", "yellow_green"),
            ("xDxD", "xdxd"),
        ] {
            assert_eq!(clean_color_name(input), expected);
        }
    }
}
