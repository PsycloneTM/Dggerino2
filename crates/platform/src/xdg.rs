// SPDX-License-Identifier: MIT
//! Freedesktop helpers, ported from `src/util/XDG{Directory,DesktopFile,Helper}.cpp`.

use std::{
    collections::{HashMap, HashSet},
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
};

/// The XDG directory families used by the application.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DirectoryKind {
    /// User and system configuration directories.
    Config,
    /// User and system application-data directories.
    Data,
}

/// Returns the user directory followed by the system directories for `kind`.
#[must_use]
pub fn directories(kind: DirectoryKind) -> Vec<PathBuf> {
    directories_with(kind, &|name| env::var_os(name))
}

fn directories_with(kind: DirectoryKind, env: &impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let mut paths = user_directories_with(kind, env);
    paths.extend(base_directories_with(kind, env));
    paths
}

/// Returns the user directory. An explicitly empty override is preserved, as in C++.
#[must_use]
pub fn user_directories(kind: DirectoryKind) -> Vec<PathBuf> {
    user_directories_with(kind, &|name| env::var_os(name))
}

fn user_directories_with(
    kind: DirectoryKind,
    env: &impl Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    let (user_var, user_default) = match kind {
        DirectoryKind::Config => ("XDG_CONFIG_HOME", ".config"),
        DirectoryKind::Data => ("XDG_DATA_HOME", ".local/share"),
    };
    env(user_var)
        .map(PathBuf::from)
        .or_else(|| {
            let home = env("HOME").map(PathBuf::from);
            // as `QDir::homePath`: the account's entry when the variable is missing
            home.or_else(std::env::home_dir)
                .map(|home| home.join(user_default))
        })
        .into_iter()
        .collect()
}

/// Returns system directories, skipping empty components and falling back when none remain.
#[must_use]
pub fn base_directories(kind: DirectoryKind) -> Vec<PathBuf> {
    base_directories_with(kind, &|name| env::var_os(name))
}

fn base_directories_with(
    kind: DirectoryKind,
    env: &impl Fn(&str) -> Option<OsString>,
) -> Vec<PathBuf> {
    let (name, default) = match kind {
        DirectoryKind::Config => ("XDG_CONFIG_DIRS", "/etc/xdg"),
        DirectoryKind::Data => ("XDG_DATA_DIRS", "/usr/local/share/:/usr/share/"),
    };
    let value = env(name).unwrap_or_default();
    let split = |value: &str| {
        value
            .split(':')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect::<Vec<_>>()
    };
    let paths = split(&value.to_string_lossy());
    if paths.is_empty() {
        split(default)
    } else {
        paths
    }
}

/// Desktop/mimeapps groups. Duplicate groups merge; the first duplicate key wins
/// (`unordered_map::emplace` in `src/util/XDGDesktopFile.cpp`).
#[derive(Debug, Default)]
pub struct DesktopFile {
    groups: HashMap<String, HashMap<String, String>>,
}

impl DesktopFile {
    /// Reads a desktop file. Unreadable files are absent, while an empty file is valid.
    pub fn read(path: &Path) -> std::io::Result<Self> {
        fs::read(path).map(|bytes| Self::parse(&String::from_utf8_lossy(&bytes)))
    }

    /// Parses groups, comments and trimmed key/value pairs using the C++ rules.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut file = Self::default();
        let mut group = None;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(header) = line.strip_prefix('[') {
                if let Some((name, _)) = header.split_once(']')
                    && !name.is_empty()
                {
                    file.groups.entry(name.to_owned()).or_default();
                    group = Some(name);
                }
                continue;
            }
            if let Some(group) = group
                && let Some((key, value)) = line.split_once('=')
            {
                file.groups
                    .entry(group.to_owned())
                    .or_default()
                    .entry(key.trim().to_owned())
                    .or_insert_with(|| value.trim().to_owned());
            }
        }
        file
    }

    /// Returns entries for a group, or `None` when the group is absent.
    #[must_use]
    pub fn entries(&self, group: &str) -> Option<&HashMap<String, String>> {
        self.groups.get(group)
    }
}

/// Reads the `Exec` command from a desktop file's `[Desktop Entry]` group.
#[must_use]
pub fn desktop_exec(path: &Path) -> Option<String> {
    let file = DesktopFile::read(path).ok()?;
    parse_exec_program(file.entries("Desktop Entry")?.get("Exec")?.trim())
}

/// Finds an application desktop file by its desktop-file ID.
#[must_use]
pub fn find_desktop_file(id: &str) -> Option<PathBuf> {
    find_desktop_file_in(id, &directories(DirectoryKind::Data))
}

fn find_desktop_file_in(id: &str, data: &[PathBuf]) -> Option<PathBuf> {
    if id.is_empty() || id.contains('/') || id.contains('\\') {
        return None;
    }
    data.iter()
        .map(|directory| directory.join("applications").join(id))
        .find(|path| path.is_file() && fs::File::open(path).is_ok())
}

/// Extracts the executable, applying both desktop-string and Exec reserved-character escaping.
/// Ported from `src/util/XDGHelper.cpp::parseDesktopExecProgram`.
#[must_use]
pub fn parse_exec_program(command: &str) -> Option<String> {
    let command = command.replace("\\\\", "\\");
    let program = if let Some(quoted) = command.strip_prefix('"') {
        quoted.split('"').next().unwrap_or_default()
    } else {
        command.split(' ').next().unwrap_or_default()
    };
    let mut result = String::new();
    let mut chars = program.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\'
            && chars
                .peek()
                .is_some_and(|c| matches!(c, '"' | '`' | '$' | '\\'))
        {
            if let Some(escaped) = chars.next() {
                result.push(escaped);
            }
        } else {
            result.push(ch);
        }
    }
    (!result.is_empty()).then_some(result)
}

/// Finds the preferred browser in mimeapps lists, then falls back to `xdg-settings`.
/// Ported from `src/util/XDGHelper.cpp::getDefaultBrowserDesktopFile`.
#[must_use]
pub fn default_browser_desktop_file() -> Option<PathBuf> {
    let config = directories(DirectoryKind::Config);
    let data = directories(DirectoryKind::Data);
    let desktops = env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    browser_from_mimeapps(&config, &data, &desktops).or_else(|| {
        use std::{
            process::{Command, Stdio},
            time::{Duration, Instant},
        };
        // C++ limits xdg-settings to one second. Keep output in a temporary file so a
        // full pipe cannot deadlock the child while we wait for it to finish.
        let mut output = tempfile::tempfile().ok()?;
        let mut child = Command::new("xdg-settings")
            .args(["get", "default-web-browser"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(output.try_clone().ok()?)
            .spawn()
            .ok()?;
        let deadline = Instant::now() + Duration::from_secs(1);
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => break,
                Ok(Some(_)) => return None,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(10))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        }
        use std::io::{Read, Seek};
        output.rewind().ok()?;
        let mut id = String::new();
        output.take(4096).read_to_string(&mut id).ok()?;
        find_desktop_file_in(id.trim(), &data)
    })
}

fn browser_from_mimeapps(config: &[PathBuf], data: &[PathBuf], desktops: &str) -> Option<PathBuf> {
    let mut associations = Vec::new();
    let mut denied = HashSet::new();
    let filenames: Vec<_> = desktops
        .split(':')
        .filter(|name| !name.is_empty())
        .map(|name| format!("{name}-mimeapps.list"))
        .chain(std::iter::once("mimeapps.list".to_owned()))
        .collect();
    for directory in config
        .iter()
        .cloned()
        .chain(data.iter().map(|dir| dir.join("applications")))
    {
        for filename in &filenames {
            let Ok(file) = DesktopFile::read(&directory.join(filename)) else {
                continue;
            };
            let ids = |group| {
                file.entries(group)
                    .and_then(|entries| entries.get("x-scheme-handler/https"))
                    .map(String::as_str)
                    .unwrap_or_default()
                    .split(';')
                    .filter(|id| !id.is_empty())
                    .map(str::trim)
            };
            for id in ids("Default Applications") {
                if !denied.contains(id)
                    && let Some(path) = find_desktop_file_in(id, data)
                {
                    return Some(path);
                }
            }
            denied.extend(ids("Removed Associations").map(str::to_owned));
            associations.extend(ids("Added Associations").map(str::to_owned));
        }
    }
    // C++ deliberately does not consult the deny list in this fallback.
    associations
        .iter()
        .find_map(|id| find_desktop_file_in(id, data))
}

#[cfg(test)]
mod tests;
