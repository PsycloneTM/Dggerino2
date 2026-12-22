// SPDX-License-Identifier: MIT
//! Native window calls that GPUI 0.3.0 has no API for (WP-004 gate 5).

use gpui::{App, Window};

/// Why a request could not be applied, for the spike's status line.
pub(crate) type Outcome = Result<(), &'static str>;

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Applies "always on top" and "frameless" outside GPUI's update, as Win32 calls back into it.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn apply(window: &Window, on_top: bool, frameless: bool, cx: &mut App) -> Outcome {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let h = hwnd(window).ok_or("no native window handle")?;
    cx.spawn(async move |_| {
        // SAFETY: the handle belongs to the main window, which outlives this task.
        unsafe {
            let h = h as _;
            let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            let style = if frameless {
                style & !frame
            } else {
                style | frame
            };
            SetWindowLongPtrW(h, GWL_STYLE, style);
            let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED;
            SetWindowPos(h, after, 0, 0, 0, 0, flags);
        }
    })
    .detach();
    Ok(())
}

/// Sets the window level, and hides the title bar while keeping the window able to take focus.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
pub(crate) fn apply(window: &Window, on_top: bool, frameless: bool, cx: &mut App) -> Outcome {
    use objc2::{msg_send, runtime::AnyObject};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let view = match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::AppKit(h)) => h.ns_view.as_ptr().cast::<AnyObject>(),
        _ => return Err("no native window handle"),
    };
    cx.spawn(async move |_| {
        // SAFETY: `view` is the main window's NSView, which outlives this task, and this
        // runs on the main thread. The selectors and argument types match AppKit's.
        unsafe {
            let ns_window: *mut AnyObject = msg_send![view, window];
            if ns_window.is_null() {
                return;
            }
            // NSFloatingWindowLevel = 3, NSNormalWindowLevel = 0.
            let level: isize = if on_top { 3 } else { 0 };
            let _: () = msg_send![ns_window, setLevel: level];
            // NSWindowStyleMaskFullSizeContentView = 1 << 15.
            let mask: usize = msg_send![ns_window, styleMask];
            let full = 1usize << 15;
            let mask = if frameless { mask | full } else { mask & !full };
            let _: () = msg_send![ns_window, setStyleMask: mask];
            let _: () = msg_send![ns_window, setTitlebarAppearsTransparent: frameless];
            // NSWindowTitleHidden = 1, NSWindowTitleVisible = 0.
            let title: isize = if frameless { 1 } else { 0 };
            let _: () = msg_send![ns_window, setTitleVisibility: title];
            // Close, miniaturise and zoom buttons.
            for kind in 0..3usize {
                let button: *mut AnyObject = msg_send![ns_window, standardWindowButton: kind];
                if !button.is_null() {
                    let _: () = msg_send![button, setHidden: frameless];
                }
            }
        }
    })
    .detach();
    Ok(())
}

/// Frameless goes through GPUI. Always on top is an X11 window-manager request;
/// Wayland has no protocol that lets an application ask for it.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn apply(window: &Window, on_top: bool, frameless: bool, _: &mut App) -> Outcome {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    window.request_decorations(if frameless {
        gpui::WindowDecorations::Client
    } else {
        gpui::WindowDecorations::Server
    });
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xcb(h)) => {
            // GPUI keeps the title bar without a compositor, so ask the window manager directly.
            x11_decorations(h.window.get(), !frameless)
                .map_err(|_| "X11 decoration request failed")?;
            x11_above(h.window.get(), on_top).map_err(|_| "X11 always-on-top request failed")
        }
        _ if on_top => Err("always on top is not available on Wayland"),
        _ => Ok(()),
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn x11_decorations(window: u32, show: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    let (conn, _) = x11rb::connect(None)?;
    let hints = conn.intern_atom(false, b"_MOTIF_WM_HINTS")?.reply()?.atom;
    // Flag 2 says the decorations word is set.
    let data = [2, 0, u32::from(show), 0, 0];
    conn.change_property32(PropMode::REPLACE, window, hints, hints, &data)?;
    conn.flush()?;
    Ok(())
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn x11_above(window: u32, on: bool) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt, EventMask};

    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots.get(screen).ok_or("no screen")?.root;
    let atom = |name: &[u8]| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name)?.reply()?.atom)
    };
    // _NET_WM_STATE: 1 adds, 0 removes; the fourth word says a normal application asked.
    let data = [u32::from(on), atom(b"_NET_WM_STATE_ABOVE")?, 0, 1, 0];
    let event = ClientMessageEvent::new(32, window, atom(b"_NET_WM_STATE")?, data);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    conn.send_event(false, root, mask, event)?;
    conn.flush()?;
    Ok(())
}

#[cfg(not(any(
    windows,
    target_os = "macos",
    target_os = "linux",
    target_os = "freebsd"
)))]
pub(crate) fn apply(_: &Window, _: bool, _: bool, _: &mut App) -> Outcome {
    Err("not supported on this platform")
}

/// The handles needed to keep this window on the right edge of another application's window,
/// as C++ `AttachedWindow` does for browsers.
#[derive(Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Attachment {
    own: isize,
    target: isize,
}

/// Picks the foreground window as the target.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn attachment(own: Option<isize>) -> Result<Attachment, &'static str> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let own = own.ok_or("no native window handle")?;
    // SAFETY: takes no arguments and returns a handle or null.
    let target = unsafe { GetForegroundWindow() } as isize;
    if target == 0 || target == own {
        return Err("focus another application before the countdown ends");
    }
    Ok(Attachment { own, target })
}

#[cfg(not(windows))]
pub(crate) fn attachment(_: Option<isize>) -> Result<Attachment, &'static str> {
    Err("attaching is Windows only, as in the C++ client")
}

#[cfg(windows)]
pub(crate) fn own_handle(window: &Window) -> Option<isize> {
    hwnd(window)
}

#[cfg(not(windows))]
pub(crate) fn own_handle(_: &Window) -> Option<isize> {
    None
}

/// Moves the window to the target once. Returns `false` when the target has gone.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn follow(a: Attachment) -> bool {
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    // SAFETY: every call accepts a stale handle and reports failure; the RECTs are local.
    unsafe {
        let (own, target) = (a.own as HWND, a.target as HWND);
        let empty = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let (mut to, mut me) = (empty, empty);
        if GetWindowRect(target, &mut to) == 0 || GetWindowRect(own, &mut me) == 0 {
            return false;
        }
        // Sit directly above the target in the z-order.
        let above = GetWindow(target, GW_HWNDPREV);
        let mut flags = SWP_NOACTIVATE;
        if above == own {
            flags |= SWP_NOZORDER;
        }
        let after = if above.is_null() { HWND_TOP } else { above };
        let width = me.right - me.left;
        let height = to.bottom - to.top;
        SetWindowPos(own, after, to.right - width, to.top, width, height, flags);
    }
    true
}

#[cfg(not(windows))]
pub(crate) fn follow(_: Attachment) -> bool {
    false
}

/// Makes `child` a child window of `parent`, or a top-level window again.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn embed(
    child: Option<isize>,
    parent: Option<isize>,
    on: bool,
    cx: &mut App,
) -> Outcome {
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let child = child.ok_or("open the second window first")?;
    let parent = parent.ok_or("no native window handle")?;
    cx.spawn(async move |_| {
        // SAFETY: every call accepts a stale handle and reports failure.
        unsafe {
            let child = child as HWND;
            let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
            let style = GetWindowLongPtrW(child, GWL_STYLE);
            let flags = SWP_FRAMECHANGED | SWP_SHOWWINDOW;
            if on {
                let style = (style & !(frame | WS_POPUP as isize)) | WS_CHILD as isize;
                SetWindowLongPtrW(child, GWL_STYLE, style);
                SetParent(child, parent as HWND);
                SetWindowPos(child, HWND_TOP, 20, 60, 320, 200, flags);
            } else {
                SetParent(child, std::ptr::null_mut());
                let style = (style & !(WS_CHILD as isize)) | frame;
                SetWindowLongPtrW(child, GWL_STYLE, style);
                SetWindowPos(child, HWND_TOP, 100, 100, 320, 200, flags);
            }
        }
    })
    .detach();
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn embed(_: Option<isize>, _: Option<isize>, _: bool, _: &mut App) -> Outcome {
    Err("embedding is Windows only in this spike")
}

/// Keeps animations running while the title bar is held still. Windows stops dispatching messages
/// there until the mouse moves, so post a movement, as winit does.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn keep_animating_on_title_bar_press(window: &Window) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HTCAPTION, PostMessageW, WM_MOUSEMOVE, WM_NCLBUTTONDOWN,
    };

    unsafe extern "system" fn proc(
        h: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: Windows calls this with the live handle of the subclassed window.
        unsafe {
            if msg == WM_NCLBUTTONDOWN && wparam == HTCAPTION as WPARAM {
                PostMessageW(h, WM_MOUSEMOVE, 0, 0);
            }
            DefSubclassProc(h, msg, wparam, lparam)
        }
    }

    if let Some(h) = hwnd(window) {
        // SAFETY: called on the window's own thread; `proc` is a plain function with no state.
        unsafe { SetWindowSubclass(h as _, Some(proc), 1, 0) };
    }
}
#[cfg(not(windows))]
pub(crate) fn keep_animating_on_title_bar_press(_: &Window) {}
