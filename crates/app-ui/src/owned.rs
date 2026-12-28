// SPDX-License-Identifier: MIT
//! Making a window belong to another one, as the C++ dialogs belong to the main window: it has
//! no button of its own in the taskbar, stays above its owner and is minimized with it. GPUI
//! can only do this for modal dialogs, so Windows is asked directly. Other systems are left
//! as they are.

use gpui::Window;

/// The system's handle of `window`; `None` where windows can't be given an owner here.
#[cfg(windows)]
pub(crate) fn native_handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // Not `window.window_handle()`, which is GPUI's own kind of handle.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

#[cfg(not(windows))]
pub(crate) fn native_handle(_window: &Window) -> Option<isize> {
    None
}

/// Whether `window` has the keyboard. GPUI also says so of a window that Windows opened behind
/// another one, as happens when the terminal that started the app stays in front: that window
/// is never told that it lost what it never had.
pub(crate) fn is_active(window: &Window) -> bool {
    window.is_window_active() && native_handle(window).is_none_or(is_foreground)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn is_foreground(window: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    // SAFETY: the call takes nothing, and returns a handle or null.
    let front = unsafe { GetForegroundWindow() };
    front as isize == window
}

#[cfg(not(windows))]
fn is_foreground(_window: isize) -> bool {
    true
}

/// Gives the window `owned` to `owner`. The window must not be shown yet, or its taskbar
/// button stays, and this must not be called during a GPUI update, as it sends messages to
/// the window.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn give_to(owned: isize, owner: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW,
    };

    // SAFETY: the calls take no pointers, and fail for a window that is gone.
    unsafe {
        // GPUI asks for a taskbar button with this style, owner or not.
        let style = GetWindowLongPtrW(owned as _, GWL_EXSTYLE);
        SetWindowLongPtrW(owned as _, GWL_EXSTYLE, style & !(WS_EX_APPWINDOW as isize));
        // On a top-level window this sets the owner, not a parent.
        SetWindowLongPtrW(owned as _, GWLP_HWNDPARENT, owner);
    }
}

#[cfg(not(windows))]
pub(crate) fn give_to(_owned: isize, _owner: isize) {}

/// Takes the minimize and maximize buttons off `window`, which can still be resized. As
/// [`give_to`], not to be called during a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn close_button_only(window: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    };

    // SAFETY: the calls take no pointers, and fail for a window that is gone.
    unsafe {
        let style = GetWindowLongPtrW(window as _, GWL_STYLE);
        let boxes = (WS_MAXIMIZEBOX | WS_MINIMIZEBOX) as isize;
        SetWindowLongPtrW(window as _, GWL_STYLE, style & !boxes);
        // draws the title bar again
        SetWindowPos(
            window as _,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn close_button_only(_window: isize) {}

/// Makes `window` behave as a menu does: clicking it leaves the keyboard where it is, and its
/// corners are square, where Windows 11 rounds them. As [`give_to`], not to be called during
/// a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn as_menu(window: isize) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_NOACTIVATE,
    };

    let corners = DWMWCP_DONOTROUND;
    // SAFETY: the only pointer is to `corners`, whose size is given with it, and the calls
    // fail for a window that is gone.
    unsafe {
        let style = GetWindowLongPtrW(window as _, GWL_EXSTYLE);
        SetWindowLongPtrW(window as _, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
        // fails before Windows 11, which rounds nothing
        DwmSetWindowAttribute(
            window as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const corners).cast(),
            size_of_val(&corners) as u32,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn as_menu(_window: isize) {}
