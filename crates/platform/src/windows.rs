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

/// What Windows knows the application by (`Version::appUserModelID`), for its taskbar button and
/// notifications.
pub const APP_ID: &str = "DGG.Dggerino";

/// Adds the application to the start menu, as `WinToast` does: Windows shows notifications only
/// of applications that it finds there. Replaces a shortcut to another place.
///
/// # Errors
/// If the shortcut can't be saved.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn create_shortcut() -> Result<(), String> {
    use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        IPersistFile,
    };
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    let programs = std::env::var_os("APPDATA").ok_or("no APPDATA folder")?;
    let programs = std::path::Path::new(&programs).join(r"Microsoft\Windows\Start Menu\Programs");
    let file = programs.join(format!("{NAME}.lnk"));
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    // The installer (tools/beta/windows.iss) already made an entry with the ID.
    if executable.ends_with("dggerino-beta.exe") && programs.join("Dggerino Beta.lnk").exists() {
        return Ok(());
    }
    let folder = executable.parent().unwrap_or(&executable);
    let made = || -> windows::core::Result<()> {
        // SAFETY: the arguments live through the calls. COM may have been started otherwise on
        // this thread, which works too.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(executable.as_path()))?;
            link.SetWorkingDirectory(&HSTRING::from(folder))?;
            let properties: IPropertyStore = link.cast()?;
            properties.SetValue(&PKEY_AppUserModel_ID, &PROPVARIANT::from(APP_ID))?;
            properties.Commit()?;
            let saved: IPersistFile = link.cast()?;
            saved.Save(&HSTRING::from(file.as_path()), true)
        }
    };
    made().map_err(|error| error.to_string())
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
