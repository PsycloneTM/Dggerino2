// SPDX-License-Identifier: MIT
//! Keeping a window above the others (`/appearance/windowAlwaysOnTop`). GPUI has no option for
//! it on a normal window, so each system is asked directly. Wayland offers applications no way
//! to ask.

use gpui::{App, Window};

/// Lets the mouse through `window` to what is under it, or takes it again
/// (`Qt::WindowTransparentForInput`).
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn set_click_through(window: &Window, on: bool, cx: &mut App) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    let Some(hwnd) = hwnd(window) else {
        return;
    };
    cx.foreground_executor()
        .spawn(async move {
            let through = (WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize;
            // SAFETY: the calls take no pointers, and fail for a window that is gone.
            unsafe {
                let style = GetWindowLongPtrW(hwnd as _, GWL_EXSTYLE);
                let style = if on {
                    style | through
                } else {
                    style & !through
                };
                SetWindowLongPtrW(hwnd as _, GWL_EXSTYLE, style);
                // A layered window shows nothing until it is told how opaque it is.
                if on && SetLayeredWindowAttributes(hwnd as _, 0, 0xff, LWA_ALPHA) == 0 {
                    tracing::warn!("could not let the mouse through the window");
                }
            }
        })
        .detach();
}

/// Lets the mouse through `window` to what is under it, or takes it again.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn set_click_through(window: &Window, on: bool, _cx: &mut App) {
    use objc2::{msg_send, runtime::AnyObject, runtime::Bool};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        tracing::warn!("no native window to let the mouse through");
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: as in `set_on_top`; `setIgnoresMouseEvents:` takes a `BOOL`.
    unsafe {
        let native: *mut AnyObject = msg_send![view, window];
        let _: () = msg_send![native, setIgnoresMouseEvents: Bool::new(on)];
    }
}

/// Lets the mouse through `window` to what is under it, or takes it again. Only for X11
/// windows, including those under `XWayland`: an empty input shape takes no clicks.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn set_click_through(window: &Window, on: bool, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        tracing::warn!("no native window to let the mouse through");
        return;
    };
    let RawWindowHandle::Xcb(handle) = handle.as_raw() else {
        tracing::warn!("this window system can't let the mouse through a window");
        return;
    };
    let id = handle.window.get();
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = shape_input(id, on) {
                tracing::warn!(%error, "could not let the mouse through the window");
            }
        })
        .detach();
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn shape_input(window: u32, through: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
    use x11rb::protocol::xproto::ClipOrdering;

    let (connection, _) = x11rb::connect(None)?;
    if through {
        connection
            .shape_rectangles(
                SO::SET,
                SK::INPUT,
                ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &[],
            )?
            .check()?;
    } else {
        connection
            .shape_mask(SO::SET, SK::INPUT, window, 0, 0, x11rb::NONE)?
            .check()?;
    }
    connection.flush()?;
    Ok(())
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd"
)))]
pub(crate) fn set_click_through(_window: &Window, _on: bool, _cx: &mut App) {
    tracing::warn!("click-through is not done on this system");
}

/// Fits the frame of a new overlay. On Windows its maximize box goes, so that a double click
/// doesn't fill the screen with it.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn frame_overlay(window: &Window, cx: &mut App) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_MAXIMIZEBOX,
    };

    let Some(hwnd) = hwnd(window) else {
        return;
    };
    cx.foreground_executor()
        .spawn(async move {
            // SAFETY: the calls take no pointers, and fail for a window that is gone.
            unsafe {
                let style = GetWindowLongPtrW(hwnd as _, GWL_STYLE);
                SetWindowLongPtrW(hwnd as _, GWL_STYLE, style & !(WS_MAXIMIZEBOX as isize));
            }
        })
        .detach();
}

/// On X11 the title bar and border go. GPUI leaves them where there is no compositor, and Qt
/// takes them away everywhere.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn frame_overlay(window: &Window, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Xcb(handle) = handle.as_raw() else {
        return;
    };
    let id = handle.window.get();
    cx.background_executor()
        .spawn(async move {
            if let Err(error) = remove_decorations(id) {
                tracing::warn!(%error, "could not remove the overlay's title bar");
            }
        })
        .detach();
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn remove_decorations(window: u32) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ConnectionExt as _, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    let (connection, _) = x11rb::connect(None)?;
    let hints = connection
        .intern_atom(false, b"_MOTIF_WM_HINTS")?
        .reply()?
        .atom;
    // the flags say that the decorations field counts, and it is 0
    let value: [u32; 5] = [1 << 1, 0, 0, 0, 0];
    connection
        .change_property32(PropMode::REPLACE, window, hints, hints, &value)?
        .check()?;
    connection.flush()?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "freebsd")))]
pub(crate) fn frame_overlay(_window: &Window, _cx: &mut App) {}

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // Not `window.window_handle()`, which is GPUI's own kind of handle.
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Puts `window` above all windows that aren't kept on top themselves, or stops doing so.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn set_on_top(window: &Window, on: bool, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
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
    let place = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    // Later: the call sends messages to the window, which GPUI can't take during an update.
    cx.foreground_executor()
        .spawn(async move {
            // SAFETY: the call takes no pointers, and fails for a window that is gone.
            let done = unsafe {
                SetWindowPos(
                    hwnd as _,
                    place,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                )
            };
            if done == 0 {
                tracing::warn!("could not change whether the window stays on top");
            }
        })
        .detach();
}

/// Puts `window` above all windows that aren't kept on top themselves, or stops doing so.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn set_on_top(window: &Window, on: bool, _cx: &mut App) {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    // `NSWindowCollectionBehavior`
    const MANAGED: usize = 1 << 2;
    const TRANSIENT: usize = 1 << 3;
    const STATIONARY: usize = 1 << 4;
    // `NSFloatingWindowLevel` or `NSNormalWindowLevel`
    let level: isize = if on { 3 } else { 0 };

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        tracing::warn!("no native window to keep on top");
        return;
    };
    let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
        return;
    };
    let view = handle.ns_view.as_ptr().cast::<AnyObject>();
    // SAFETY: the handle holds the live `NSView` of `window`, which is borrowed here, and
    // GPUI calls this on the main thread. `window` returns an `NSWindow` or nil, and a
    // message to nil does nothing. `setLevel:` takes an `NSInteger`.
    unsafe {
        let native: *mut AnyObject = msg_send![view, window];
        let _: () = msg_send![native, setLevel: level];
        // `setMacOSWindowManaged`: a window kept on top still takes part in Mission Control
        // and the window cycle, which a raised level would otherwise take it out of.
        if on && !native.is_null() {
            let behavior: usize = msg_send![native, collectionBehavior];
            let behavior = (behavior & !(TRANSIENT | STATIONARY)) | MANAGED;
            let _: () = msg_send![native, setCollectionBehavior: behavior];
        }
    }
}

/// Puts `window` above all windows that aren't kept on top themselves, or stops doing so. Only X11 windows,
/// including those under `XWayland`, can be.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn set_on_top(window: &Window, on: bool, cx: &mut App) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        tracing::warn!("no native window to keep on top");
        return;
    };
    let RawWindowHandle::Xcb(handle) = handle.as_raw() else {
        tracing::warn!("this window system can't keep a window on top");
        return;
    };
    let id = handle.window.get();
    // The window manager only listens for a window that is shown, which this one is not yet.
    let shown = cx.background_executor().timer(MAP_DELAY);
    cx.background_executor()
        .spawn(async move {
            shown.await;
            if let Err(error) = ask_for_above(id, on) {
                tracing::warn!(%error, "could not keep the window on top");
            }
        })
        .detach();
}

/// How long the new window gets to appear.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
const MAP_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// Asks the window manager to add `_NET_WM_STATE_ABOVE` to the window, or to remove it.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn ask_for_above(window: u32, on: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask};

    // `_NET_WM_STATE_ADD` or `_NET_WM_STATE_REMOVE`
    let action = u32::from(on);
    /// The request comes from a normal application.
    const APPLICATION: u32 = 1;

    let (connection, screen) = x11rb::connect(None)?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or("the X server has no such screen")?
        .root;
    let atom = |name: &[u8]| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(connection.intern_atom(false, name)?.reply()?.atom)
    };
    let event = ClientMessageEvent::new(
        32,
        window,
        atom(b"_NET_WM_STATE")?,
        [action, atom(b"_NET_WM_STATE_ABOVE")?, 0, APPLICATION, 0],
    );
    connection
        .send_event(
            false,
            root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        )?
        .check()?;
    connection.flush()?;
    Ok(())
}

/// Puts `window` above all windows that aren't kept on top themselves, or stops doing so.
#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd"
)))]
pub(crate) fn set_on_top(_window: &Window, _on: bool, _cx: &mut App) {
    tracing::warn!("always on top is not done on this system");
}
