// SPDX-License-Identifier: MIT
//! Making a window belong to another one, as the C++ dialogs belong to the main window: it has
//! no button of its own in the taskbar, stays above its owner and is minimized with it. GPUI
//! can only do this for modal dialogs, so Windows and X11 are asked directly. Other systems are
//! left as they are.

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

/// Whether `window` is shown. Windows gives a new one another size until then.
pub(crate) fn is_shown(window: &Window) -> bool {
    native_handle(window).is_none_or(is_visible)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn is_visible(window: isize) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;

    // SAFETY: the call takes no pointers, and says no for a window that is gone.
    unsafe { IsWindowVisible(window as _) != 0 }
}

#[cfg(not(windows))]
fn is_visible(_window: isize) -> bool {
    true
}

/// Gives the window `owned` to `owner`. The window must not be shown yet, or its taskbar
/// button stays, and this must not be called during a GPUI update, as it sends messages to
/// the window.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn give_to(owned: isize, owner: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowLongPtrW, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_TOPMOST,
    };

    // SAFETY: the calls take no pointers, and fail for a window that is gone.
    unsafe {
        // GPUI asks for a taskbar button with this style, owner or not.
        let style = GetWindowLongPtrW(owned as _, GWL_EXSTYLE);
        SetWindowLongPtrW(owned as _, GWL_EXSTYLE, style & !(WS_EX_APPWINDOW as isize));
        // On a top-level window this sets the owner, not a parent.
        SetWindowLongPtrW(owned as _, GWLP_HWNDPARENT, owner);
        // Asked of the window, not of the setting: other programs can keep a window on top too,
        // and what it owns would open under it.
        if GetWindowLongPtrW(owner as _, GWL_EXSTYLE) & WS_EX_TOPMOST as isize != 0 {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            SetWindowPos(owned as _, HWND_TOPMOST, 0, 0, 0, 0, flags);
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn give_to(owned: isize, owner: isize) {
    let (Ok(owned), Ok(owner)) = (u32::try_from(owned), u32::try_from(owner)) else {
        return;
    };
    if let Err(error) = set_transient(owned, owner) {
        tracing::warn!(%error, "could not give a window its owner");
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn set_transient(owned: u32, owner: u32) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::protocol::xproto::{AtomEnum, PropMode};
    use x11rb::wrapper::ConnectionExt as _;

    let (connection, _) = x11rb::connect(None)?;
    connection
        .change_property32(
            PropMode::REPLACE,
            owned,
            AtomEnum::WM_TRANSIENT_FOR,
            AtomEnum::WINDOW,
            &[owner],
        )?
        .check()?;
    Ok(())
}

#[cfg(not(any(windows, target_os = "linux", target_os = "freebsd")))]
pub(crate) fn give_to(_owned: isize, _owner: isize) {}

/// The handle of `window` for [`give_to`]; `None` where windows can't be given an owner here.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn owner_handle(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => isize::try_from(handle.window.get()).ok(),
        _ => None,
    }
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
pub(crate) fn owner_handle(window: &Window) -> Option<isize> {
    native_handle(window)
}

/// What the place given to [`place`] is the corner of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Corner {
    /// The window with its title bar (`QWidget::move`).
    Frame,
    /// What is inside of that (`QWidget::setGeometry`).
    Content,
}

/// Puts a new `window` at `corner`. X11 window managers choose a place themselves unless they
/// are told that this one was chosen, which GPUI doesn't do.
#[cfg(any(target_os = "linux", target_os = "freebsd"))]
pub(crate) fn place(window: &Window, corner: gpui::Point<gpui::Pixels>, of: Corner) {
    let Some(id) = owner_handle(window).and_then(|id| u32::try_from(id).ok()) else {
        return;
    };
    let scale = window.scale_factor();
    #[allow(clippy::cast_possible_truncation)]
    let whole = |side: gpui::Pixels| (f32::from(side) * scale).round() as i32;
    if let Err(error) = ask_to_move(id, whole(corner.x), whole(corner.y), of) {
        tracing::warn!(%error, "could not move a new window");
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
fn ask_to_move(window: u32, x: i32, y: i32, of: Corner) -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{ClientMessageEvent, ConnectionExt as _, EventMask, Gravity};

    let (connection, screen) = x11rb::connect(None)?;
    let root = connection
        .setup()
        .roots
        .get(screen)
        .ok_or("no screen")?
        .root;
    let message = connection
        .intern_atom(false, b"_NET_MOVERESIZE_WINDOW")?
        .reply()?
        .atom;
    let gravity = u32::from(match of {
        Corner::Frame => Gravity::NORTH_WEST,
        Corner::Content => Gravity::STATIC,
    });
    // that x and y are given, by an application
    let flags = gravity | 1 << 8 | 1 << 9 | 1 << 12;
    let data = [flags, x.cast_unsigned(), y.cast_unsigned(), 0, 0];
    let event = ClientMessageEvent::new(32, window, message, data);
    let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
    connection.send_event(false, root, mask, event)?.check()?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "freebsd")))]
pub(crate) fn place(_window: &Window, _corner: gpui::Point<gpui::Pixels>, _of: Corner) {}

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

/// How far above the place asked for GPUI opens a window without a title bar: it allows for
/// half of the frame above it, where such a window has none.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn popup_slip(window: &Window) -> gpui::Pixels {
    use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SM_CXPADDEDBORDER, SM_CYSIZEFRAME};

    let Some(handle) = native_handle(window) else {
        return gpui::px(0.0);
    };
    // SAFETY: the calls take no pointers, and return 0 for a window that is gone.
    let frame = unsafe {
        let dpi = GetDpiForWindow(handle as _);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    };
    gpui::px((frame / 2) as f32 / window.scale_factor())
}

#[cfg(not(windows))]
pub(crate) fn popup_slip(_window: &Window) -> gpui::Pixels {
    gpui::px(0.0)
}

/// Takes the frame off `window`, and with it the shadow that Windows draws, leaving its
/// contents where they are. As [`give_to`], not to be called during a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn without_frame(window: isize) {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetClientRect, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE,
        SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_THICKFRAME,
    };

    let mut inside = RECT::default();
    let mut corner = POINT::default();
    // SAFETY: the pointers are to locals of the types asked for, and the calls fail for a
    // window that is gone.
    unsafe {
        if GetClientRect(window as _, &raw mut inside) == 0
            || ClientToScreen(window as _, &raw mut corner) == 0
        {
            return;
        }
        let style = GetWindowLongPtrW(window as _, GWL_STYLE);
        let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
        SetWindowLongPtrW(window as _, GWL_STYLE, style & !frame);
        SetWindowPos(
            window as _,
            std::ptr::null_mut(),
            corner.x,
            corner.y,
            inside.right,
            inside.bottom,
            SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn without_frame(_window: isize) {}

/// Lets the mouse through `window`, to what is behind it. As [`give_to`], not to be called
/// during a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn let_clicks_through(window: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW,
        WS_EX_LAYERED, WS_EX_TRANSPARENT,
    };

    // SAFETY: the calls take no pointers, and fail for a window that is gone.
    unsafe {
        let style = GetWindowLongPtrW(window as _, GWL_EXSTYLE);
        let through = (WS_EX_LAYERED | WS_EX_TRANSPARENT) as isize;
        SetWindowLongPtrW(window as _, GWL_EXSTYLE, style | through);
        // a layered window is not shown before this
        SetLayeredWindowAttributes(window as _, 0, 255, LWA_ALPHA);
    }
}

#[cfg(not(windows))]
pub(crate) fn let_clicks_through(_window: isize) {}

/// Shows `window` with this size beside the pointer, inside the screen the pointer is on, and
/// leaves the keyboard where it is. All in pixels of the screen. As [`give_to`], not to be
/// called during a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn show_at_pointer(window: isize, size: gpui::Size<f32>, distance: f32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut pointer = POINT { x: 0, y: 0 };
    let mut screen = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the pointers are to locals of the types asked for, with the size set.
    let known = unsafe {
        GetCursorPos(&raw mut pointer) != 0
            && GetMonitorInfoW(
                MonitorFromPoint(pointer, MONITOR_DEFAULTTONEAREST),
                &raw mut screen,
            ) != 0
    };
    if !known {
        return;
    }
    let work = screen.rcWork;
    let area = gpui::Bounds::new(
        gpui::point(work.left as f32, work.top as f32),
        gpui::size(
            (work.right - work.left) as f32,
            (work.bottom - work.top) as f32,
        ),
    );
    let pointer = gpui::point(pointer.x as f32, pointer.y as f32);
    let at = crate::tooltip::beside(pointer, size, area, distance);
    let (x, y) = (at.x.round() as i32, at.y.round() as i32);
    let (width, height) = (size.width.ceil() as i32, size.height.ceil() as i32);
    // Twice if needed: coming from a screen with another zoom, the window resizes itself.
    for _ in 0..2 {
        place_content(window, (x, y), (width, height));
        if content_of(window).is_some_and(|content| content.size == (width, height)) {
            break;
        }
    }
}

/// The part of a window that the application draws, on the screen, and the room its frame
/// takes. Windows keeps such a frame, which can't be seen, also around a window without a title.
#[cfg(windows)]
struct Content {
    size: (i32, i32),
    /// From the window's corner to the content's.
    offset: (i32, i32),
    /// What the window is wider and higher.
    frame: (i32, i32),
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn content_of(window: isize) -> Option<Content> {
    use windows_sys::Win32::Foundation::{POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowRect};

    let (mut outer, mut inner) = (RECT::default(), RECT::default());
    let mut corner = POINT { x: 0, y: 0 };
    // SAFETY: the pointers are to locals, and the calls fail for a window that is gone.
    let known = unsafe {
        GetWindowRect(window as _, &raw mut outer) != 0
            && GetClientRect(window as _, &raw mut inner) != 0
            && ClientToScreen(window as _, &raw mut corner) != 0
    };
    known.then(|| Content {
        size: (inner.right, inner.bottom),
        offset: (corner.x - outer.left, corner.y - outer.top),
        frame: (
            outer.right - outer.left - inner.right,
            outer.bottom - outer.top - inner.bottom,
        ),
    })
}

/// Shows `window` above the others so that its content is at `at` with this size.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn place_content(window: isize, at: (i32, i32), size: (i32, i32)) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowPos,
    };

    let Some(content) = content_of(window) else {
        return;
    };
    // SAFETY: the call takes no pointers, and fails for a window that is gone.
    unsafe {
        SetWindowPos(
            window as _,
            HWND_TOPMOST,
            at.0 - content.offset.0,
            at.1 - content.offset.1,
            size.0 + content.frame.0,
            size.1 + content.frame.1,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

#[cfg(not(windows))]
pub(crate) fn show_at_pointer(_window: isize, _size: gpui::Size<f32>, _distance: f32) {}

/// Hides `window`. As [`give_to`], not to be called during a GPUI update.
#[cfg(windows)]
#[allow(unsafe_code)]
pub(crate) fn hide(window: isize) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};

    // SAFETY: the call takes no pointers, and fails for a window that is gone.
    unsafe { ShowWindow(window as _, SW_HIDE) };
}

#[cfg(not(windows))]
pub(crate) fn hide(_window: isize) {}

#[cfg(all(test, windows))]
#[allow(unsafe_code)]
mod tests {
    use super::give_to;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW,
        WS_EX_TOPMOST, WS_POPUP,
    };

    /// A window that is never shown.
    fn hidden(style: u32) -> isize {
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        // SAFETY: the class name ends in a zero and outlives the call; the rest may be null.
        let window = unsafe {
            CreateWindowExW(
                style,
                class.as_ptr(),
                std::ptr::null(),
                WS_POPUP,
                0,
                0,
                10,
                10,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        assert!(!window.is_null());
        window as isize
    }

    #[test]
    fn what_a_window_kept_on_top_owns_is_kept_on_top_too() {
        for (style, on_top) in [(0, false), (WS_EX_TOPMOST, true)] {
            let (owner, dialog) = (hidden(style), hidden(0));
            give_to(dialog, owner);
            // SAFETY: the windows are this test's own.
            unsafe {
                assert_eq!(GetWindow(dialog as _, GW_OWNER) as isize, owner);
                let style = GetWindowLongPtrW(dialog as _, GWL_EXSTYLE);
                assert_eq!(style & WS_EX_TOPMOST as isize != 0, on_top);
                DestroyWindow(dialog as _);
                DestroyWindow(owner as _);
            }
        }
    }
}
