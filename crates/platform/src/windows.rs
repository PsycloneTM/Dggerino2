//! Windows-specific helpers corresponding to `util/WindowsHelper.cpp`.

#[cfg(windows)]
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
// Preserve the existing Rust application's entry, separate from a C++ installation.
#[cfg(windows)]
const NAME: &str = "Dggerino";

#[cfg(windows)]
fn reg(args: &[&str]) -> Option<std::process::Output> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("reg")
        .args(args)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
}

/// Whether the application has a nonempty startup entry.
#[cfg(windows)]
#[must_use]
pub fn registered_for_startup() -> bool {
    reg(&["query", RUN_KEY, "/v", NAME]).is_some_and(|output| {
        String::from_utf8_lossy(&output.stdout).lines().any(|line| {
            line.split_once("REG_SZ")
                .is_some_and(|(_, value)| !value.trim().is_empty())
        })
    })
}

#[cfg(any(windows, test))]
fn startup_command(executable: &str) -> String {
    format!("\"{}\" --autorun", executable.replace('/', "\\"))
}

/// Sets or removes this application's startup entry. `executable` is an unquoted path.
#[cfg(windows)]
pub fn set_registered_for_startup(executable: &str, enabled: bool) -> bool {
    let result = if enabled {
        reg(&[
            "add",
            RUN_KEY,
            "/v",
            NAME,
            "/t",
            "REG_SZ",
            "/d",
            &startup_command(executable),
            "/f",
        ])
    } else {
        reg(&["delete", RUN_KEY, "/v", NAME, "/f"])
    };
    result.is_some()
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

#[cfg(test)]
mod tests {
    #[test]
    fn startup_quotes_paths_and_passes_autorun() {
        assert_eq!(
            super::startup_command("C:/Program Files/Dggerino/app.exe"),
            r#""C:\Program Files\Dggerino\app.exe" --autorun"#
        );
    }
}
