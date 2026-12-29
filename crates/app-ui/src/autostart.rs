// SPDX-License-Identifier: MIT
//! Settings-page adapter for the shared Windows startup helper.

/// Whether the app is registered to start at sign-in.
pub(crate) fn is_on() -> bool {
    platform::windows::registered_for_startup()
}

/// Registers this program to start at sign-in, or removes that; true if it was done.
pub(crate) fn set(on: bool) -> bool {
    let executable = if on {
        let Ok(exe) = std::env::current_exe() else {
            return false;
        };
        exe.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    let done = platform::windows::set_registered_for_startup(&executable, on);
    if !done {
        tracing::warn!("could not change whether the app starts with Windows");
    }
    done
}
