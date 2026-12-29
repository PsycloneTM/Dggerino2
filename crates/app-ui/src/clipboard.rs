// SPDX-License-Identifier: MIT
//! The clipboard, and the selection of X11 and Wayland that a middle click pastes. Port of
//! `src/util/Clipboard.cpp`.

use gpui::{App, ClipboardItem};

/// `crossPlatformCopy`: copies `item`, and makes it the selection too where there is one.
pub(crate) fn write(cx: &App, item: ClipboardItem) {
    select(cx, || item.clone());
    cx.write_to_clipboard(item);
}

/// `copyToSelection`: what a middle click pastes. Only Linux and FreeBSD have it.
pub(crate) fn select(cx: &App, item: impl FnOnce() -> ClipboardItem) {
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    cx.write_to_primary(item());
    #[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
    let _ = (cx, item);
}

/// The text of the selection, where there is one.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn selection(cx: &App) -> Option<String> {
    cx.read_from_primary().and_then(|item| item.text())
}
