//! Windows-specific helpers corresponding to `util/WindowsHelper.cpp`.

#[cfg(windows)]
use std::process::{Command, Stdio};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// Whether the application has a Chatterino startup entry.
#[cfg(windows)]
#[must_use]
pub fn registered_for_startup() -> bool {
    Command::new("reg")
        .args(["query", RUN_KEY, "/v", "Chatterino"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Sets or removes the Chatterino startup entry.
#[cfg(windows)]
pub fn set_registered_for_startup(executable: &str, enabled: bool) -> bool {
    let result = if enabled {
        Command::new("reg")
            .args([
                "add",
                RUN_KEY,
                "/v",
                "Chatterino",
                "/t",
                "REG_SZ",
                "/d",
                executable,
                "/f",
            ])
            .status()
    } else {
        Command::new("reg")
            .args(["delete", RUN_KEY, "/v", "Chatterino", "/f"])
            .status()
    };
    result.is_ok_and(|status| status.success())
}

/// Startup registration is unavailable on non-Windows platforms.
#[cfg(not(windows))]
#[must_use]
pub fn registered_for_startup() -> bool {
    false
}

/// Startup registration is unavailable on non-Windows platforms.
#[cfg(not(windows))]
pub fn set_registered_for_startup(_executable: &str, _enabled: bool) -> bool {
    false
}
