// SPDX-License-Identifier: MIT
//! Asking for the user's attention, as `WindowManager::sendAlert` does with
//! `QApplication::alert`: for 2.5 seconds, or with `/highlighting/alerts` until the window gets
//! the focus. GPUI takes no duration and flashes a Windows button once, so Windows is asked
//! directly. Elsewhere GPUI decides how long it lasts.

use gpui::{App, Window};

/// How often the taskbar button flashes, and how long each flash takes, for the short alert.
#[cfg(any(windows, test))]
const SHORT_FLASHES: (u32, u32) = (5, 500);

/// Draws attention to `window`, unless it has the focus.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn request(window: &Window, until_focused: bool, cx: &mut App) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx,
    };

    if crate::owned::is_active(window) {
        return;
    }
    let Some(hwnd) = crate::owned::native_handle(window) else {
        return;
    };
    let (count, timeout) = SHORT_FLASHES;
    let (flags, count) = if until_focused {
        // the count is not used: it flashes until the window comes to the front
        (FLASHW_TRAY | FLASHW_TIMERNOFG, 0)
    } else {
        (FLASHW_TRAY, count)
    };
    // Later, as the call sends messages to the window.
    cx.foreground_executor()
        .spawn(async move {
            let info = FLASHWINFO {
                cbSize: size_of::<FLASHWINFO>() as u32,
                hwnd: hwnd as _,
                dwFlags: flags,
                uCount: count,
                dwTimeout: timeout,
            };
            // SAFETY: `info` is a whole `FLASHWINFO` that lives through the call, which does
            // nothing for a window that is gone.
            unsafe { FlashWindowEx(&raw const info) };
        })
        .detach();
}

/// Draws attention to `window`, unless it has the focus.
#[cfg(not(windows))]
pub(crate) fn request(window: &Window, _until_focused: bool, _cx: &mut App) {
    // does nothing for a focused window, and on Wayland
    window.request_attention();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_short_alert_lasts_as_long_as_in_cpp() {
        let (count, each) = SHORT_FLASHES;
        assert_eq!(count * each, 2500);
    }
}
