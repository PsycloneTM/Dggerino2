// SPDX-License-Identifier: MIT
//! Colours of users, and those for users who didn't choose one. Ported
//! from `getRandomColor` in `src/util/Helpers.cpp` and `src/providers/twitch/UserColor.*`.

use chat_model::channel_chatters::ChannelChatters;
use chat_model::color::Rgba;

const COLORS: [(u8, u8, u8); 15] = [
    (255, 0, 0),
    (0, 0, 255),
    (0, 255, 0),
    (178, 34, 34),
    (255, 127, 80),
    (154, 205, 50),
    (255, 69, 0),
    (46, 139, 87),
    (218, 165, 32),
    (210, 105, 30),
    (95, 158, 160),
    (30, 144, 255),
    (255, 105, 180),
    (138, 43, 226),
    (0, 255, 127),
];

/// One of Twitch's default colours, always the same one for a user.
pub fn random_color(user_id: &str) -> Rgba {
    let seed = user_id.parse::<u32>().unwrap_or_default();
    let (r, g, b) = COLORS[seed as usize % COLORS.len()];
    Rgba::new(r, g, b, 255)
}

/// The colour of a user: the one that the logged-in user gave them, the one in the message, or the
/// one from their last message in the channel.
pub fn user_color(
    custom: Option<Rgba>,
    from_message: Option<Rgba>,
    chatters: &ChannelChatters,
    login: &str,
) -> Option<Rgba> {
    custom
        .or(from_message)
        .or_else(|| chatters.user_color(login))
}

/// Parses `#RRGGBB`.
pub(crate) fn parse_color(text: &str) -> Option<Rgba> {
    let digits = text.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some(Rgba::new(r, g, b, 255))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of `tests/src/TwitchUserColor.cpp`.
    #[test]
    fn user_colors() {
        let red = Rgba::new(255, 0, 0, 255);
        let green = Rgba::new(0, 255, 0, 255);
        let blue = Rgba::new(0, 0, 255, 255);
        let chatters = ChannelChatters::new();
        assert_eq!(user_color(None, None, &chatters, "pajlada"), None);
        chatters.set_user_color("pajlada", red);
        let color = |custom, text| user_color(custom, parse_color(text), &chatters, "pajlada");
        assert_eq!(color(None, ""), Some(red));
        assert_eq!(color(None, "#00FF00"), Some(green));
        assert_eq!(color(None, "this is an invalid color"), Some(red));
        assert_eq!(color(Some(blue), "#00FF00"), Some(blue));
    }

    #[test]
    fn colors() {
        assert_eq!(parse_color("#0A141E"), Some(Rgba::new(10, 20, 30, 255)));
        for invalid in ["", "#", "#12345", "red", "#12345é"] {
            assert_eq!(parse_color(invalid), None);
        }
    }
}
