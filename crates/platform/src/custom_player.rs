// SPDX-License-Identifier: MIT
//! Custom player URI construction from `src/util/CustomPlayer.cpp`.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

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
        utf8_percent_encode(&format!("{prefix}{channel}"), NON_ALPHANUMERIC)
    ))
}

#[cfg(test)]
mod tests {
    use super::uri;

    #[test]
    fn configured_scheme_encodes_the_channel_url() {
        assert_eq!(
            uri("player://", "user name", false).as_deref(),
            Some("player://https%3A%2F%2Fwww%2Etwitch%2Etv%2Fuser%20name")
        );
        assert_eq!(
            uri("player://", "channel", true).as_deref(),
            Some("player://https%3A%2F%2Fkick%2Ecom%2Fchannel")
        );
        assert!(uri("", "user", true).is_none());
    }
}
