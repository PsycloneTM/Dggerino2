// SPDX-License-Identifier: MIT
//! Custom player URI construction from `src/util/CustomPlayer.cpp`.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

// QUrl::toPercentEncoding leaves RFC 3986 unreserved punctuation intact.
const PLAYER_URL: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Build the configured player URI for a Twitch or Kick channel.
/// The caller opens the URI with the desktop handler.
#[must_use]
pub fn uri(scheme: &str, channel: &str, kick: bool) -> Option<String> {
    if scheme.is_empty() {
        return None;
    }
    let prefix = if kick {
        "https://kick.com/"
    } else {
        "https://www.twitch.tv/"
    };
    Some(format!(
        "{scheme}{}",
        utf8_percent_encode(&format!("{prefix}{channel}"), PLAYER_URL)
    ))
}

#[cfg(test)]
mod tests {
    use super::uri;

    #[test]
    fn configured_scheme_encodes_the_channel_url() {
        assert_eq!(
            uri("player://", "user name", false).as_deref(),
            Some("player://https%3A%2F%2Fwww.twitch.tv%2Fuser%20name")
        );
        assert_eq!(
            uri("player://", "channel", true).as_deref(),
            Some("player://https%3A%2F%2Fkick.com%2Fchannel")
        );
        assert_eq!(
            uri("player://", "a-b_c.~é", false).as_deref(),
            Some("player://https%3A%2F%2Fwww.twitch.tv%2Fa-b_c.~%C3%A9")
        );
        assert!(uri("", "user", true).is_none());
    }
}
