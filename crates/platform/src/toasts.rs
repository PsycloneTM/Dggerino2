// SPDX-License-Identifier: MIT
//! "… is live!" desktop notifications, port of `src/singletons/Toasts.cpp` with notify-rust and
//! tauri-winrt-notification (Windows).
//!
//! On macOS, where the C++ shows nothing, it has no picture and no buttons.

use std::path::PathBuf;
use std::thread;

/// What a click on the notification does (`/notifications/openFromToast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastReaction {
    /// Open the channel in the browser.
    OpenInBrowser,
    /// Open the pop-out player.
    OpenInPlayer,
    /// Open with streamlink.
    OpenInStreamlink,
    /// Do nothing.
    DontOpen,
    /// Open with the custom player.
    OpenInCustomPlayer,
}

impl ToastReaction {
    /// From the saved number. An unknown one does nothing.
    #[must_use]
    pub fn from_setting(value: i64) -> Self {
        match value {
            0 => Self::OpenInBrowser,
            1 => Self::OpenInPlayer,
            2 => Self::OpenInStreamlink,
            4 => Self::OpenInCustomPlayer,
            _ => Self::DontOpen,
        }
    }

    /// The text for it (`widgets/helper/CommonTexts.hpp`).
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenInBrowser => "Open stream in browser",
            Self::OpenInPlayer => "Open player in browser",
            Self::OpenInStreamlink => "Open in streamlink",
            Self::DontOpen => "Don't open",
            Self::OpenInCustomPlayer => "Open in custom player",
        }
    }
}

/// A live notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// The channel's login.
    pub channel_name: String,
    /// The stream title.
    pub title: String,
    /// The channel's picture, if it has been saved.
    pub avatar: Option<PathBuf>,
    /// What a click does.
    pub reaction: ToastReaction,
    /// The application plays its own sound (Windows).
    pub silent: bool,
    /// Whether to offer the custom player (Linux).
    pub has_custom_player: bool,
    /// Whether the application may add itself to the start menu (Windows).
    pub create_shortcut: bool,
}

impl Toast {
    fn headline(&self) -> String {
        format!("{} is live!", self.channel_name)
    }

    /// The text below the headline on Windows. Without an action the C++ shows no title either.
    #[cfg(any(windows, test))]
    fn windows_text(&self) -> String {
        if self.reaction == ToastReaction::DontOpen {
            return String::new();
        }
        let action = self.reaction.label().to_lowercase();
        format!("{} \nClick to {action}", self.title)
    }

    /// The buttons on Linux.
    #[cfg(any(all(unix, not(target_os = "macos")), test))]
    fn buttons(&self) -> Vec<ToastReaction> {
        let mut buttons = vec![
            ToastReaction::OpenInBrowser,
            ToastReaction::OpenInPlayer,
            ToastReaction::OpenInStreamlink,
        ];
        if self.has_custom_player {
            buttons.push(ToastReaction::OpenInCustomPlayer);
        }
        buttons
    }
}

/// Shows `toast` on its own thread. `on_click` runs if the user clicks it: with the reaction of a
/// button, or with `None` for the one in the settings.
pub fn show(toast: Toast, on_click: impl Fn(Option<ToastReaction>) + Send + 'static) {
    let spawned = thread::Builder::new()
        .name("toast".to_owned())
        .spawn(move || {
            if let Err(error) = send(&toast, on_click) {
                tracing::warn!(%error, "cannot show a notification");
            }
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "cannot show a notification");
    }
}

#[cfg(windows)]
fn send(
    toast: &Toast,
    on_click: impl Fn(Option<ToastReaction>) + Send + 'static,
) -> Result<(), String> {
    use std::sync::Once;
    use tauri_winrt_notification::{IconCrop, Sound, Toast as WindowsToast};

    static SHORTCUT: Once = Once::new();
    if toast.create_shortcut {
        SHORTCUT.call_once(|| {
            if let Err(error) = crate::windows::create_shortcut() {
                tracing::warn!(%error, "cannot add the application to the start menu");
            }
        });
    }
    let sound = (!toast.silent).then_some(Sound::Default);
    let mut shown = WindowsToast::new(crate::windows::APP_ID)
        .title(&toast.headline())
        .text1(&toast.windows_text())
        .sound(sound)
        .on_activated(move |_| {
            on_click(None);
            Ok(())
        });
    if let Some(avatar) = &toast.avatar {
        shown = shown.icon(avatar, IconCrop::Square, "");
    }
    shown.show().map_err(|error| error.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn send(
    toast: &Toast,
    on_click: impl Fn(Option<ToastReaction>) + Send + 'static,
) -> Result<(), String> {
    use notify_rust::{Hint, Notification};

    let mut notification = Notification::new();
    notification
        .appname("Dggerino")
        .summary(&toast.headline())
        .body(&toast.title)
        .hint(Hint::DesktopEntry("com.chatterino.chatterino".to_owned()));
    if let Some(avatar) = toast.avatar.as_ref().and_then(|path| path.to_str()) {
        notification.image_path(avatar);
    }
    let buttons = toast.buttons();
    for button in &buttons {
        notification.action(button.label(), button.label());
    }
    if toast.reaction != ToastReaction::DontOpen {
        notification.action("default", toast.reaction.label());
    }
    let shown = notification.show().map_err(|error| error.to_string())?;
    // until it is clicked or closed
    shown.wait_for_action(|action| {
        if action == "default" {
            on_click(None);
        } else if let Some(button) = buttons.iter().find(|button| button.label() == action) {
            on_click(Some(*button));
        }
    });
    Ok(())
}

#[cfg(target_os = "macos")]
fn send(
    toast: &Toast,
    on_click: impl Fn(Option<ToastReaction>) + Send + 'static,
) -> Result<(), String> {
    use notify_rust::{Notification, NotificationResponse};

    let mut notification = Notification::new();
    notification
        .appname("Dggerino")
        .summary(&toast.headline())
        .body(&toast.title);
    let shown = notification.show().map_err(|error| error.to_string())?;
    let clicked = |response: &NotificationResponse| {
        if matches!(response, NotificationResponse::Default) {
            on_click(None);
        }
    };
    let waited = shown.wait_for_response(clicked);
    waited.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(reaction: ToastReaction) -> Toast {
        Toast {
            channel_name: "forsen".to_owned(),
            title: "Playing games".to_owned(),
            avatar: None,
            reaction,
            silent: true,
            has_custom_player: false,
            create_shortcut: false,
        }
    }

    #[test]
    fn windows_says_what_a_click_does() {
        let shown = toast(ToastReaction::OpenInBrowser);
        assert_eq!(shown.headline(), "forsen is live!");
        assert_eq!(
            shown.windows_text(),
            "Playing games \nClick to open stream in browser"
        );
        assert_eq!(toast(ToastReaction::DontOpen).windows_text(), "");
    }

    #[test]
    fn the_custom_player_has_a_button_only_if_there_is_one() {
        let mut shown = toast(ToastReaction::DontOpen);
        assert_eq!(shown.buttons().len(), 3);
        shown.has_custom_player = true;
        assert_eq!(shown.buttons()[3], ToastReaction::OpenInCustomPlayer);
    }
}
