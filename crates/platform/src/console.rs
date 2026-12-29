//! Platform console attachment helpers.

#![allow(unsafe_code)]

/// Attaches the process to its parent Windows console when possible.
#[cfg(windows)]
#[must_use]
pub fn attach_to_parent() -> bool {
    // SAFETY: AttachConsole accepts the documented parent-process sentinel and
    // does not borrow or retain any pointer supplied by the caller.
    unsafe {
        windows_sys::Win32::System::Console::AttachConsole(
            windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
        ) != 0
    }
}

/// Opens a console window of its own for the process.
#[cfg(windows)]
#[must_use]
pub fn open() -> bool {
    // SAFETY: AllocConsole takes nothing.
    unsafe { windows_sys::Win32::System::Console::AllocConsole() != 0 }
}

/// There are no such windows on other platforms.
#[cfg(not(windows))]
#[must_use]
pub fn open() -> bool {
    false
}

/// No console attachment is needed on non-Windows platforms.
#[cfg(not(windows))]
#[must_use]
pub fn attach_to_parent() -> bool {
    false
}
