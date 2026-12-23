// SPDX-License-Identifier: MIT
//! "… is live!" desktop notifications, port of `src/singletons/Toasts.cpp` with notify-rust.
//!
//! A click is reported on Linux and BSD only. Fetching the avatar needs Twitch (WP-411).

use std::path::PathBuf;
use std::thread;

use notify_rust::Notification;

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
}

/// Shows `toast` on its own thread. `on_click` runs if the user clicks it and the reaction is not
/// [`ToastReaction::DontOpen`].
pub fn show(toast: Toast, on_click: impl FnOnce() + Send + 'static) {
    let spawned = thread::Builder::new()
        .name("toast".to_owned())
        .spawn(move || send(&toast, on_click));
    if let Err(error) = spawned {
        tracing::warn!(%error, "cannot show a notification");
    }
}

fn send(toast: &Toast, on_click: impl FnOnce()) {
    let mut notification = Notification::new();
    notification
        .appname("Chatterino DGG")
        .summary(&format!("{} is live!", toast.channel_name))
        .body(&toast.title);
    if let Some(avatar) = toast.avatar.as_ref().and_then(|path| path.to_str()) {
        notification.image_path(avatar);
    }
    let clickable = toast.reaction != ToastReaction::DontOpen;

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if clickable {
            notification.action("default", toast.reaction.label());
        }
        match notification.show() {
            Ok(handle) if clickable => handle.wait_for_action(|action| {
                if action == "default" {
                    on_click();
                }
            }),
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "cannot show a notification"),
        }
    }

    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        // No click handling here yet.
        let _ = (clickable, on_click);
        if let Err(error) = notification.show() {
            tracing::warn!(%error, "cannot show a notification");
        }
    }
}
