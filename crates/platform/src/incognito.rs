// SPDX-License-Identifier: MIT
//! Opening a link in a private window of the default browser. Port of `util/IncognitoBrowser.cpp`.
//!
//! Discovery uses the registry on Windows, XDG mimeapps lists on Unix, and LaunchServices
//! metadata on macOS. See the parity notes for native-platform verification limits.

use std::{
    process::{Command, Stdio},
    sync::OnceLock,
};

/// The default browser and its option for a private window.
struct Browser {
    executable: String,
    private_switch: &'static str,
}

fn browser() -> Option<&'static Browser> {
    static BROWSER: OnceLock<Option<Browser>> = OnceLock::new();
    BROWSER
        .get_or_init(|| {
            let executable = default_browser()?;
            let private_switch = private_switch(&executable)?;
            Some(Browser {
                executable,
                private_switch,
            })
        })
        .as_ref()
}

/// Whether the default browser is one whose private windows are known. Looked up once.
#[must_use]
pub fn is_supported() -> bool {
    browser().is_some()
}

/// Opens `link` in a private window. False if that could not be started.
pub fn open(link: &str) -> bool {
    // without a scheme the browser could take it for an option
    if !link.contains(':') || link.starts_with('-') {
        return false;
    }
    let Some(browser) = browser() else {
        return false;
    };
    let spawned = Command::new(&browser.executable)
        .args([browser.private_switch, link])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(mut child) => {
            // Collects the child when it ends, so that no zombie is left.
            let _ = std::thread::Builder::new()
                .name("browser-wait".to_owned())
                .spawn(move || child.wait());
            true
        }
        Err(error) => {
            tracing::warn!(%error, "could not start the browser");
            false
        }
    }
}

/// `getPrivateSwitch`: by the executable's name, without its directory and extension.
fn private_switch(executable: &str) -> Option<&'static str> {
    let file = executable.rsplit(['/', '\\']).next().unwrap_or(executable);
    let name = file.split('.').next().unwrap_or(file).to_lowercase();
    match name.as_str() {
        "librewolf" | "waterfox" | "icecat" | "zen" => Some("-private-window"),
        "chrome"
        | "google chrome"
        | "google chrome beta"
        | "google chrome canary"
        | "google-chrome-stable"
        | "chromium"
        | "vivaldi"
        | "opera"
        | "brave"
        | "brave browser" => Some("-incognito"),
        "msedge" | "microsoft edge" => Some("-inprivate"),
        _ if name.starts_with("firefox") => Some("-private-window"),
        _ => None,
    }
}

/// The program of a command line such as `"C:\a b\x.exe" -- %1` or `/usr/bin/x %u`.
#[cfg(windows)]
fn program(command: &str) -> Option<String> {
    let command = command.trim();
    let program = if let Some(quoted) = command.strip_prefix('"') {
        quoted.split('"').next()
    } else if cfg!(windows)
        && let Some(at) = command.to_ascii_lowercase().find(".exe")
    {
        // an unquoted Windows path can have spaces in it
        command.get(..at + ".exe".len())
    } else {
        command.split_whitespace().next()
    };
    program.filter(|p| !p.is_empty()).map(str::to_owned)
}

#[cfg(windows)]
fn default_browser() -> Option<String> {
    /// The text of a `REG_SZ` or `REG_EXPAND_SZ` value in what `reg query` prints.
    fn query(key: &str, value: &[&str]) -> Option<String> {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let output = Command::new("reg")
            .args(["query", key])
            .args(value)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .output()
            .ok()
            .filter(|output| output.status.success())?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.lines().find_map(|line| {
            ["REG_EXPAND_SZ", "REG_SZ"]
                .iter()
                .find_map(|kind| line.split_once(kind))
                .map(|(_, data)| data.trim().to_owned())
        })
    }

    // by protocol, else by the file extension, as C++
    let chosen = ["http", "https"].iter().find_map(|protocol| {
        let key = format!(
            r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\{protocol}\UserChoice"
        );
        query(&key, &["/v", "ProgId"])
    });
    let ids = chosen.into_iter().chain(
        [".html", ".htm"]
            .iter()
            .filter_map(|extension| query(&format!(r"HKCR\{extension}"), &["/ve"])),
    );
    ids.filter_map(|id| query(&format!(r"HKCR\{id}\shell\open\command"), &["/ve"]))
        .find_map(|command| program(&command))
}

#[cfg(not(any(windows, target_os = "macos")))]
fn default_browser() -> Option<String> {
    let file = super::xdg::default_browser_desktop_file()?;
    // desktop_exec already extracts the program; parsing again truncates quoted paths with spaces.
    super::xdg::desktop_exec(&file)
}

#[cfg(target_os = "macos")]
fn default_browser() -> Option<String> {
    let handlers = Command::new("defaults")
        .args([
            "read",
            "com.apple.LaunchServices/com.apple.launchservices.secure",
            "LSHandlers",
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let text = String::from_utf8_lossy(&handlers.stdout);
    let bundle = text
        .lines()
        .skip_while(|line| !line.contains("LSHandlerURLScheme = http"))
        .find_map(|line| line.split_once("LSHandlerBundleIdentifier = "))
        .and_then(|(_, value)| value.split([';', '"']).next())
        .map(str::trim)
        .filter(|value| !value.is_empty())?;
    let app = Command::new("mdfind")
        .args([
            "-onlyin",
            "/Applications",
            &format!("kMDItemCFBundleIdentifier == '{bundle}'"),
        ])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let app_output = String::from_utf8_lossy(&app.stdout);
    let app = app_output.lines().next()?.trim();
    let executable = Command::new("mdls")
        .args(["-raw", "-name", "kMDItemCFBundleExecutable", app])
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let executable = String::from_utf8_lossy(&executable.stdout)
        .trim()
        .to_owned();
    (!executable.is_empty()).then(|| format!("{app}/Contents/MacOS/{executable}"))
}

#[cfg(test)]
mod tests {
    use super::private_switch;

    /// Ported from tests/src/IncognitoBrowser.cpp::getPrivateSwitch (every assertion).
    #[test]
    fn get_private_switch() {
        for (executable, expected) in [
            ("firefox.exe", Some("-private-window")),
            ("firefox", Some("-private-window")),
            ("firefox-forsen-version", Some("-private-window")),
            ("zen.exe", Some("-private-window")),
            ("chrome.exe", Some("-incognito")),
            ("google-chrome-stable", Some("-incognito")),
            ("Google Chrome", Some("-incognito")),
            ("opera.exe", Some("-incognito")),
            ("msedge.exe", Some("-inprivate")),
            ("Microsoft Edge", Some("-inprivate")),
            ("unsupportedBrowser.exe", None),
        ] {
            assert_eq!(private_switch(executable), expected, "{executable}");
        }
    }

    #[test]
    fn knows_private_switches_by_executable_name() {
        assert_eq!(
            private_switch(r"C:\Program Files\Mozilla Firefox\firefox.exe"),
            Some("-private-window")
        );
        assert_eq!(
            private_switch("/usr/bin/google-chrome-stable"),
            Some("-incognito")
        );
        assert_eq!(private_switch("msedge.exe"), Some("-inprivate"));
        assert_eq!(private_switch("flatpak"), None);
    }
}
