// SPDX-License-Identifier: MIT
//! The interface icons, built into the application (`singletons/Resources`).
//!
//! Draw one by its path below `resources/`: `gpui::svg` tints it with the text colour, as
//! `SvgButton` does, and `gpui::img` keeps its own colours.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

macro_rules! icon {
    ($path:literal) => {
        (
            $path,
            include_bytes!(concat!("../../../resources/", $path)).as_slice(),
        )
    };
}

const ICONS: &[(&str, &[u8])] = &[
    icon!("badges/platform-dgg.svg"),
    icon!("badges/platform-kick.svg"),
    icon!("badges/platform-twitch.svg"),
    icon!("buttons/account-darkMode.svg"),
    icon!("buttons/account-expired.svg"),
    icon!("buttons/account-lightMode.svg"),
    icon!("buttons/ban.png"),
    icon!("buttons/bold-darkMode.svg"),
    icon!("buttons/bold-lightMode.svg"),
    icon!("buttons/bullet-list-darkMode.svg"),
    icon!("buttons/bullet-list-lightMode.svg"),
    icon!("buttons/cancel.svg"),
    icon!("buttons/cancelDark.svg"),
    icon!("buttons/chatters-darkMode.svg"),
    icon!("buttons/chatters-lightMode.svg"),
    icon!("buttons/checkmark-circle.svg"),
    icon!("buttons/checkmark-square.svg"),
    icon!("buttons/clearSearch.png"),
    icon!("buttons/copyDark.png"),
    icon!("buttons/copyLight.png"),
    icon!("buttons/dismiss-circle.svg"),
    icon!("buttons/dismiss-square.svg"),
    icon!("buttons/edit.svg"),
    icon!("buttons/emote.svg"),
    icon!("buttons/emoteDark.svg"),
    icon!("buttons/heading-darkMode.svg"),
    icon!("buttons/heading-lightMode.svg"),
    icon!("buttons/italic-darkMode.svg"),
    icon!("buttons/italic-lightMode.svg"),
    icon!("buttons/link-darkMode.svg"),
    icon!("buttons/link-lightMode.svg"),
    icon!("buttons/mod.png"),
    icon!("buttons/moderationDisabled-darkMode.svg"),
    icon!("buttons/moderationDisabled-lightMode.svg"),
    icon!("buttons/moderationDisabledDarkMode18x18.png"),
    icon!("buttons/moderationEnabled-darkMode.svg"),
    icon!("buttons/moderationEnabled-lightMode.svg"),
    icon!("buttons/music-note-1.svg"),
    icon!("buttons/music-note-2.svg"),
    icon!("buttons/pinDisabled-darkMode.svg"),
    icon!("buttons/pinDisabled-lightMode.svg"),
    icon!("buttons/pinEnabled.svg"),
    icon!("buttons/pinnedMessage-chat.svg"),
    icon!("buttons/predictions.svg"),
    icon!("buttons/quote-darkMode.svg"),
    icon!("buttons/quote-lightMode.svg"),
    icon!("buttons/reloadDark.svg"),
    icon!("buttons/reloadLight.svg"),
    icon!("buttons/replyDark.png"),
    icon!("buttons/replyThreadDark.png"),
    icon!("buttons/settings-darkMode.svg"),
    icon!("buttons/settings-lightMode.svg"),
    icon!("buttons/shield.svg"),
    icon!("buttons/speaker-mute.svg"),
    icon!("buttons/streamerModeEnabledDark.svg"),
    icon!("buttons/streamerModeEnabledLight.svg"),
    icon!("buttons/text.svg"),
    icon!("buttons/trashCan.png"),
    icon!("buttons/unban.png"),
    icon!("buttons/unmod.png"),
    icon!("buttons/unvip.png"),
    icon!("buttons/update-darkMode.svg"),
    icon!("buttons/update-lightMode.svg"),
    icon!("buttons/updateError-darkMode.svg"),
    icon!("buttons/updateError-lightMode.svg"),
    icon!("buttons/vip.png"),
    icon!("scrolling/downScroll.png"),
    icon!("scrolling/neutralScroll.png"),
    icon!("scrolling/upScroll.png"),
    icon!("settings/about.svg"),
    icon!("settings/aboutlogo.png"),
    icon!("settings/accounts.svg"),
    icon!("settings/commands.svg"),
    icon!("settings/externaltools.svg"),
    icon!("settings/filters.svg"),
    icon!("settings/hint.svg"),
    icon!("settings/ignore.svg"),
    icon!("settings/keybinds.svg"),
    icon!("settings/moderation.svg"),
    icon!("settings/notification2.svg"),
    icon!("settings/notifications.svg"),
    icon!("split/down.png"),
    icon!("split/left.png"),
    icon!("split/move.png"),
    icon!("split/right.png"),
    icon!("split/up.png"),
    icon!("switcher/plus.svg"),
    icon!("switcher/popup.svg"),
    icon!("switcher/switch.svg"),
];

/// Serves the built-in icons to GPUI.
pub(crate) struct Icons;

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|&(_, data)| Cow::Borrowed(data)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|&(name, _)| SharedString::from(name))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_served_by_path() {
        assert!(matches!(Icons.load("buttons/cancel.svg"), Ok(Some(data)) if !data.is_empty()));
        assert!(matches!(Icons.load("buttons/none.svg"), Ok(None)));
        assert!(Icons.list("split/").is_ok_and(|names| !names.is_empty()));
    }
}
