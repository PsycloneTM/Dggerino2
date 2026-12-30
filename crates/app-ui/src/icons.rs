// SPDX-License-Identifier: MIT
//! Every image below `resources/`, built into the application (`singletons/Resources`).
//!
//! Draw one by its path below `resources/`: `gpui::svg` tints it with the text colour, as
//! `SvgButton` does, and `gpui::img` keeps its own colours.

use std::{borrow::Cow, collections::HashMap, sync::Arc};

use gpui::prelude::*;
use gpui::{
    App, AssetSource, Corners, DevicePixels, Global, Pixels, RenderImage, Result, SharedString,
    SvgSize, canvas, size,
};

/// The SVGs `sharp_svg` has drawn, by path and width in device pixels.
#[derive(Default)]
struct Drawn(HashMap<(&'static str, i32), Arc<RenderImage>>);

impl Global for Drawn {}

/// A square SVG in its own colours, rasterized at the size it is shown at, as Qt does.
/// `gpui::img` rasterizes it at twice its own size and lets the GPU shrink that, which
/// breaks up thin lines in an icon.
pub(crate) fn sharp_svg(path: &'static str, side: Pixels) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let pixels = (f32::from(bounds.size.width) * window.scale_factor()).round() as i32;
            if let Some(image) = rasterized(path, pixels, cx) {
                // Fails only if the texture atlas is full: the icon is then left out.
                let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
            }
        },
    )
    .flex_none()
    .size(side)
}

fn rasterized(path: &'static str, pixels: i32, cx: &mut App) -> Option<Arc<RenderImage>> {
    if let Some(image) = cx.default_global::<Drawn>().0.get(&(path, pixels)) {
        return Some(image.clone());
    }
    let bytes = ICONS.iter().find(|(name, _)| *name == path)?.1;
    let renderer = cx.svg_renderer();
    let svg = renderer.parse_svg(bytes).ok()?;
    let side = DevicePixels(pixels);
    let image = renderer
        .render_parsed(&svg, SvgSize::Size(size(side, side)))
        .ok()?;
    cx.default_global::<Drawn>()
        .0
        .insert((path, pixels), image.clone());
    Some(image)
}

macro_rules! icon {
    ($path:literal) => {
        (
            $path,
            include_bytes!(concat!("../../../resources/", $path)).as_slice(),
        )
    };
}

const ICONS: &[(&str, &[u8])] = &[
    icon!("avatars/_1xelerate.png"),
    icon!("avatars/aelthorn.png"),
    icon!("avatars/alazymeme.png"),
    icon!("avatars/anon.png"),
    icon!("avatars/armpitslover420.jpg"),
    icon!("avatars/brian6932.png"),
    icon!("avatars/catquery.png"),
    icon!("avatars/crazysmc.png"),
    icon!("avatars/cyclone.png"),
    icon!("avatars/devpoland.png"),
    icon!("avatars/droidicus.png"),
    icon!("avatars/explooosion_code.png"),
    icon!("avatars/fourtf.png"),
    icon!("avatars/fraxx.png"),
    icon!("avatars/hicupalot.png"),
    icon!("avatars/iore.png"),
    icon!("avatars/iprodigy.png"),
    icon!("avatars/jakeryw.png"),
    icon!("avatars/janzezno.png"),
    icon!("avatars/jaxkey.png"),
    icon!("avatars/juliapixel.png"),
    icon!("avatars/kararty.png"),
    icon!("avatars/karlpolice.png"),
    icon!("avatars/knobby-tires.jpg"),
    icon!("avatars/leafyzito.png"),
    icon!("avatars/maliByatzes.png"),
    icon!("avatars/matthewde.jpg"),
    icon!("avatars/miguvt.png"),
    icon!("avatars/mm2pl.png"),
    icon!("avatars/mohad12211.png"),
    icon!("avatars/nealxm.png"),
    icon!("avatars/nevicar.png"),
    icon!("avatars/niller2005.png"),
    icon!("avatars/obertura777.png"),
    icon!("avatars/occluder.png"),
    icon!("avatars/otaviobia.png"),
    icon!("avatars/pajlada.png"),
    icon!("avatars/realtlos.jpg"),
    icon!("avatars/revolter.jpg"),
    icon!("avatars/slch.png"),
    icon!("avatars/supa.jpg"),
    icon!("avatars/techno.png"),
    icon!("avatars/vincent0955.png"),
    icon!("avatars/wissididom.png"),
    icon!("avatars/xheaveny.png"),
    icon!("avatars/ynot01.png"),
    icon!("avatars/zakary2841.png"),
    icon!("avatars/zhynks.png"),
    icon!("avatars/zneix.png"),
    icon!("avatars/zonianmidian.png"),
    icon!("badges/platform-dgg.svg"),
    icon!("badges/platform-kick.svg"),
    icon!("badges/platform-twitch.svg"),
    icon!("buttons/account-darkMode.svg"),
    icon!("buttons/account-expired.svg"),
    icon!("buttons/account-lightMode.svg"),
    icon!("buttons/ban.png"),
    icon!("buttons/mod.png"),
    icon!("buttons/unban.png"),
    icon!("buttons/unmod.png"),
    icon!("buttons/unvip.png"),
    icon!("buttons/vip.png"),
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
    icon!("buttons/dialog-cancel.svg"),
    icon!("buttons/dialog-ok.svg"),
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
    icon!("examples/moving.gif"),
    icon!("examples/splitting.gif"),
    icon!("icon.ico"),
    icon!("icon.png"),
    icon!("icon.svg"),
    icon!("kick/badges/bot-18.webp"),
    icon!("kick/badges/bot-36.webp"),
    icon!("kick/badges/broadcaster-18.webp"),
    icon!("kick/badges/broadcaster-36.webp"),
    icon!("kick/badges/founder-18.webp"),
    icon!("kick/badges/founder-36.webp"),
    icon!("kick/badges/gift-1-18.webp"),
    icon!("kick/badges/gift-1-36.webp"),
    icon!("kick/badges/gift-10-18.webp"),
    icon!("kick/badges/gift-10-36.webp"),
    icon!("kick/badges/gift-100-18.webp"),
    icon!("kick/badges/gift-100-36.webp"),
    icon!("kick/badges/gift-1000-18.webp"),
    icon!("kick/badges/gift-1000-36.webp"),
    icon!("kick/badges/gift-150-18.webp"),
    icon!("kick/badges/gift-150-36.webp"),
    icon!("kick/badges/gift-200-18.webp"),
    icon!("kick/badges/gift-200-36.webp"),
    icon!("kick/badges/gift-2000-18.webp"),
    icon!("kick/badges/gift-2000-36.webp"),
    icon!("kick/badges/gift-25-18.webp"),
    icon!("kick/badges/gift-25-36.webp"),
    icon!("kick/badges/gift-250-18.webp"),
    icon!("kick/badges/gift-250-36.webp"),
    icon!("kick/badges/gift-300-18.webp"),
    icon!("kick/badges/gift-300-36.webp"),
    icon!("kick/badges/gift-3000-18.webp"),
    icon!("kick/badges/gift-3000-36.webp"),
    icon!("kick/badges/gift-350-18.webp"),
    icon!("kick/badges/gift-350-36.webp"),
    icon!("kick/badges/gift-400-18.webp"),
    icon!("kick/badges/gift-400-36.webp"),
    icon!("kick/badges/gift-4000-18.webp"),
    icon!("kick/badges/gift-4000-36.webp"),
    icon!("kick/badges/gift-450-18.webp"),
    icon!("kick/badges/gift-450-36.webp"),
    icon!("kick/badges/gift-5-18.webp"),
    icon!("kick/badges/gift-5-36.webp"),
    icon!("kick/badges/gift-50-18.webp"),
    icon!("kick/badges/gift-50-36.webp"),
    icon!("kick/badges/gift-500-18.webp"),
    icon!("kick/badges/gift-500-36.webp"),
    icon!("kick/badges/gift-5000-18.webp"),
    icon!("kick/badges/gift-5000-36.webp"),
    icon!("kick/badges/gift-550-18.webp"),
    icon!("kick/badges/gift-550-36.webp"),
    icon!("kick/badges/gift-600-18.webp"),
    icon!("kick/badges/gift-600-36.webp"),
    icon!("kick/badges/gift-650-18.webp"),
    icon!("kick/badges/gift-650-36.webp"),
    icon!("kick/badges/gift-700-18.webp"),
    icon!("kick/badges/gift-700-36.webp"),
    icon!("kick/badges/gift-750-18.webp"),
    icon!("kick/badges/gift-750-36.webp"),
    icon!("kick/badges/gift-800-18.webp"),
    icon!("kick/badges/gift-800-36.webp"),
    icon!("kick/badges/gift-850-18.webp"),
    icon!("kick/badges/gift-850-36.webp"),
    icon!("kick/badges/gift-900-18.webp"),
    icon!("kick/badges/gift-900-36.webp"),
    icon!("kick/badges/gift-950-18.webp"),
    icon!("kick/badges/gift-950-36.webp"),
    icon!("kick/badges/moderator-18.webp"),
    icon!("kick/badges/moderator-36.webp"),
    icon!("kick/badges/og-18.webp"),
    icon!("kick/badges/og-36.webp"),
    icon!("kick/badges/sidekick-18.webp"),
    icon!("kick/badges/sidekick-36.webp"),
    icon!("kick/badges/staff-18.webp"),
    icon!("kick/badges/staff-36.webp"),
    icon!("kick/badges/sub_gifter-18.webp"),
    icon!("kick/badges/sub_gifter-36.webp"),
    icon!("kick/badges/subscriber-18.webp"),
    icon!("kick/badges/subscriber-36.webp"),
    icon!("kick/badges/trainwreckstv-18.webp"),
    icon!("kick/badges/trainwreckstv-36.webp"),
    icon!("kick/badges/verified-18.webp"),
    icon!("kick/badges/verified-36.webp"),
    icon!("kick/badges/vip-18.webp"),
    icon!("kick/badges/vip-36.webp"),
    icon!("raw/badges/platform-kick.svg"),
    icon!("raw/badges/platform-twitch.svg"),
    icon!("raw/buttons/copyDark.svg"),
    icon!("raw/buttons/copyLight.svg"),
    icon!("raw/buttons/pinDisabledDark.svg"),
    icon!("raw/buttons/pinDisabledLight.svg"),
    icon!("raw/buttons/pinEnabled.svg"),
    icon!("raw/buttons/replyDark.svg"),
    icon!("raw/buttons/replyThreadDark.svg"),
    icon!("raw/buttons/trashcan.svg"),
    icon!("raw/scrolling/downScroll.svg"),
    icon!("raw/scrolling/neutralScroll.svg"),
    icon!("raw/scrolling/upScroll.svg"),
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
    icon!("settings/plugins.svg"),
    icon!("split/down.png"),
    icon!("split/left.png"),
    icon!("split/move.png"),
    icon!("split/right.png"),
    icon!("split/up.png"),
    icon!("streamerMode.png"),
    icon!("switcher/plus.svg"),
    icon!("switcher/popup.svg"),
    icon!("switcher/switch.svg"),
    icon!("twitch/automod.png"),
    icon!("twitch/sharedChat.png"),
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
