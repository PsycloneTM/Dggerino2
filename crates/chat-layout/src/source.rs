// SPDX-License-Identifier: MIT
//! Images, emoji and settings the element builder needs from the application.

use chat_model::emote::EmotePtr;
use chat_model::message::MessagePlatform;

/// The settings the element builder reads.
#[derive(Debug, Clone)]
pub struct ElementSettings {
    /// Emote size factor.
    pub emote_scale: f32,
    /// Extra factor for gigantified emotes.
    pub gigantified_emote_scale: f32,
    /// Extra factor for Twitch gifs.
    pub twitch_gif_scale: f32,
    /// Qt time format of timestamps.
    pub timestamp_format: String,
    /// Show link domains in lower case.
    pub lowercase_domains: bool,
    /// Colour mentioned names.
    pub color_usernames: bool,
    /// Bold mentioned names.
    pub bold_usernames: bool,
    /// Let adjacent emotes touch.
    pub remove_emote_spaces: bool,
}

impl Default for ElementSettings {
    fn default() -> Self {
        Self {
            emote_scale: 1.0,
            gigantified_emote_scale: 4.0,
            twitch_gif_scale: 1.0,
            timestamp_format: "h:mm".to_owned(),
            lowercase_domains: true,
            color_usernames: true,
            bold_usernames: true,
            remove_emote_spaces: false,
        }
    }
}

/// A moderation button.
#[derive(Debug, Clone)]
pub struct ModerationButton<Img> {
    /// Icon, if the action has one.
    pub image: Option<Img>,
    /// Upper text line.
    pub line1: String,
    /// Lower text line.
    pub line2: String,
    /// The command it runs.
    pub action: String,
}

/// A piece of a word after emoji parsing.
#[derive(Debug, Clone)]
pub enum EmojiPart<Set> {
    /// Plain text.
    Text(String),
    /// An emoji.
    Emoji(EmotePtr<Set>),
}

/// Access to images. `Img` is one image, `Set` the 1x/2x/3x set.
pub trait ImageSource<Img, Set> {
    /// `getImageOrLoaded(scale)`, or `None` if that image is empty.
    fn pick(&self, set: &Set, scale: f32) -> Option<Img>;

    /// `getImage(scale)`: that image even while another one is loaded and it is not, or `None`
    /// if it is empty.
    fn exact(&self, set: &Set, scale: f32) -> Option<Img> {
        self.pick(set, scale)
    }

    /// Logical size of an image (its expected size until loaded).
    fn size(&self, image: &Img) -> (f64, f64);

    /// The badge marking a message's platform.
    fn platform_badge(&self, _platform: MessagePlatform) -> Option<Set> {
        None
    }

    /// The configured moderation buttons.
    fn moderation_buttons(&self) -> Vec<ModerationButton<Img>> {
        Vec::new()
    }

    /// Splits a word into text and emoji.
    fn parse_emoji(&self, word: &str) -> Vec<EmojiPart<Set>> {
        vec![EmojiPart::Text(word.to_owned())]
    }

    /// `TwitchEmotes::cleanUpEmoteCode`.
    fn clean_emote_code(&self, code: &str) -> String {
        code.to_owned()
    }
}
