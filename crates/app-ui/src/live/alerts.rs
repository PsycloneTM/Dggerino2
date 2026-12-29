// SPDX-License-Identifier: MIT
//! The sound and the window alert of a highlight, port of `actuallyTriggerHighlights` in
//! `messages/MessageBuilder.cpp`.

use std::path::PathBuf;

use chat_images::{ImagePtr, ImageSet};
use dgg::{builder::chat::HighlightAlert, channel::DggChannel};
use gpui::{Context, Window};
use platform::sound::Sound;
use url::Url;

use super::ChatWindow;

/// The sound of a saved URL: a built-in one, or a file of the user's.
pub(super) fn sound_of(url: &str) -> Sound {
    if url.starts_with("qrc:") {
        return Sound::Builtin(url.to_owned());
    }
    let path = Url::parse(url)
        .ok()
        .filter(|url| url.scheme() == "file")
        .and_then(|url| url.to_file_path().ok());
    Sound::File(path.unwrap_or_else(|| PathBuf::from(url)))
}

impl ChatWindow {
    /// Plays and flashes what `alert` asks for, unless the channel is muted or streamer mode
    /// silences mentions. The sound is only
    /// for when no window of the application has the focus, unless the settings say always.
    pub(super) fn alert(
        &self,
        alert: &HighlightAlert,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = DggChannel::<ImagePtr, ImageSet>::channel_name();
        self.alert_in(channel, alert, window, cx);
    }

    /// [`Self::alert`] for a message of `channel`.
    pub(super) fn alert_in(
        &self,
        channel: &str,
        alert: &HighlightAlert,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.rules.mutes_for_streaming() || self.rules.muted.is_muted(channel) {
            return;
        }
        let focused = crate::owned::is_active(window)
            || self
                .popups
                .iter()
                .any(|(_, popup)| popup.and_then(|popup| popup.is_active(cx)) == Some(true));
        if let Some(url) = &alert.sound
            && let Some(sounds) = &self.sounds
            && (!focused || self.rules.always_plays_sound())
        {
            sounds.play(sound_of(url));
        }
        if alert.window_alert {
            crate::attention::request(window, self.rules.long_alerts(), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_sounds_and_files_are_told_apart() {
        assert_eq!(
            sound_of("qrc:/sounds/ping2.wav"),
            Sound::Builtin("qrc:/sounds/ping2.wav".to_owned())
        );
        assert_eq!(sound_of("ping.wav"), Sound::File(PathBuf::from("ping.wav")));
        let file = std::env::temp_dir().join("my ping.wav");
        let url = Url::from_file_path(&file).unwrap();
        assert_eq!(sound_of(url.as_str()), Sound::File(file));
    }
}
