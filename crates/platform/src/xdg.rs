//! Freedesktop XDG directory and desktop-file helpers.

use std::{
    env, fs,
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
    let (user_var, user_default, system_var, system_default) = match kind {
        DirectoryKind::Config => ("XDG_CONFIG_HOME", ".config", "XDG_CONFIG_DIRS", "/etc/xdg"),
        DirectoryKind::Data => (
            "XDG_DATA_HOME",
            ".local/share",
            "XDG_DATA_DIRS",
            "/usr/local/share:/usr/share",
        ),
    };
    let user = env::var_os(user_var)
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(user_default)))
        .into_iter();
    let system = env::var_os(system_var)
        .map(|value| env::split_paths(&value).collect::<Vec<_>>())
        .unwrap_or_else(|| env::split_paths(system_default).collect());
    user.chain(system).collect()
}

/// Reads the `Exec` command from a desktop file's `[Desktop Entry]` group.
#[must_use]
pub fn desktop_exec(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if in_entry && let Some(value) = line.strip_prefix("Exec=") {
            return parse_exec_program(value);
        }
    }
    None
}

/// Finds an application desktop file by its desktop-file ID.
#[must_use]
pub fn find_desktop_file(id: &str) -> Option<PathBuf> {
    if id.is_empty() || id.contains('/') || id.contains('\\') {
        return None;
    }
    directories(DirectoryKind::Data)
        .into_iter()
        .map(|directory| directory.join("applications").join(id))
        .find(|path| path.is_file())
}

fn parse_exec_program(command: &str) -> Option<String> {
    let command = command.trim();
    if let Some(quoted) = command.strip_prefix('"') {
        return quoted
            .split('"')
            .next()
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
    }
    command.split_whitespace().next().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::desktop_exec;
    use std::fs;

    #[test]
    fn reads_desktop_entry_exec_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("browser.desktop");
        fs::write(
            &path,
            "[Other]\nExec=no\n[Desktop Entry]\nExec=\"/opt/My Browser/browser\" -- %u\n",
        )
        .unwrap();
        assert_eq!(
            desktop_exec(&path).as_deref(),
            Some("/opt/My Browser/browser")
        );
    }

    #[test]
    fn rejects_desktop_file_path_traversal() {
        assert!(super::find_desktop_file("../browser.desktop").is_none());
        assert!(super::find_desktop_file("nested/browser.desktop").is_none());
    }
}
