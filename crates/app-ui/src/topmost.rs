// SPDX-License-Identifier: MIT
//! Keeping a window above the others (`/appearance/windowAlwaysOnTop`). GPUI has no option for
//! it, so it is asked of Windows directly. Other systems are not done yet.

use gpui::{App, Window};

/// Puts `window` above all windows that aren't kept on top themselves.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn keep_on_top(window: &Window, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
    };

    // Not `window.window_handle()`, which is GPUI's own kind of handle.
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        tracing::warn!("no native window to keep on top");
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = handle.hwnd.get();
    // Later: the call sends messages to the window, which GPUI can't take during an update.
    cx.foreground_executor()
        .spawn(async move {
            // SAFETY: the call takes no pointers, and fails for a window that is gone.
            let done = unsafe {
                SetWindowPos(
                    hwnd as _,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            if done == 0 {
                tracing::warn!("could not keep the window on top");
            }
        })
        .detach();
}

/// Puts `window` above all windows that aren't kept on top themselves.
#[cfg(not(windows))]
pub(crate) fn keep_on_top(_window: &Window, _cx: &mut App) {
    tracing::warn!("always on top is only done on Windows so far");
}
