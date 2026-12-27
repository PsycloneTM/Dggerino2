// SPDX-License-Identifier: MIT
//! "Start with Windows": the value under the user's `Run` key that the C++ keeps in
//! `WindowsHelper.cpp`, under this app's own name. `reg.exe` reads and writes it.

#[cfg(windows)]
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
#[cfg(windows)]
const NAME: &str = "Dggerino";

/// Runs `reg.exe` without a console window; true if it succeeded.
#[cfg(windows)]
fn reg(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Whether the app is registered to start at sign-in.
#[cfg(windows)]
pub(crate) fn is_on() -> bool {
    reg(&["query", KEY, "/v", NAME])
}

/// Registers this program to start at sign-in, or removes that; true if it was done.
#[cfg(windows)]
pub(crate) fn set(on: bool) -> bool {
    let done = if on {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        let command = format!("\"{}\" --autorun", exe.display());
        reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &command, "/f"])
    } else {
        reg(&["delete", KEY, "/v", NAME, "/f"])
    };
    if !done {
        tracing::warn!("could not change whether the app starts with Windows");
    }
    done
}

#[cfg(not(windows))]
pub(crate) fn is_on() -> bool {
    false
}

#[cfg(not(windows))]
pub(crate) fn set(_on: bool) -> bool {
    false
}
