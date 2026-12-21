// SPDX-License-Identifier: MIT
//! Data directories, port of `singletons/Paths.cpp`. They must match the C++ app, which
//! shares them.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

use crate::settings::SettingsStore;

/// Where `QStandardPaths::AppDataLocation` puts the C++ app (no organization name is set),
/// including the Windows rename to `Chatterino2`. `var` looks up an environment variable.
#[must_use]
pub fn installed_root(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let dir = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        Some(dir("APPDATA")?.join("Chatterino2"))
    } else if cfg!(target_os = "macos") {
        Some(dir("HOME")?.join("Library/Application Support/chatterino"))
    } else {
        dir("XDG_DATA_HOME")
            .or_else(|| dir("HOME").map(|home| home.join(".local/share")))
            .map(|base| base.join("chatterino"))
    }
}

/// The directories of one installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// The root of everything.
    pub root: PathBuf,
    /// `settings.json`, `window-layout.json`, ...
    pub settings: PathBuf,
    /// Default cache directory (the `/cache/path` setting overrides it).
    pub cache: PathBuf,
    /// Chat logs.
    pub logs: PathBuf,
    /// Anything else.
    pub misc: PathBuf,
    /// Themes.
    pub themes: PathBuf,
    /// Crash dumps.
    pub crashes: PathBuf,
    /// Spelling dictionaries.
    pub dictionaries: PathBuf,
    /// `ProfileAvatars/twitch`.
    pub twitch_profile_avatars: PathBuf,
    /// Shared memory files: `IPC` on Windows (created), `/tmp` elsewhere.
    pub ipc: PathBuf,
}

impl Paths {
    /// Creates the directory tree below `root`.
    ///
    /// # Errors
    /// If a directory can't be created.
    pub fn create(root: &Path) -> io::Result<Self> {
        let make = |name: &str| -> io::Result<PathBuf> {
            let path = root.join(name);
            std::fs::create_dir_all(&path)?;
            Ok(path)
        };
        Ok(Self {
            root: root.to_path_buf(),
            settings: make("Settings")?,
            cache: make("Cache")?,
            logs: make("Logs")?,
            misc: make("Misc")?,
            themes: make("Themes")?,
            crashes: make("Crashes")?,
            dictionaries: make("Dictionaries")?,
            twitch_profile_avatars: make("ProfileAvatars/twitch")?,
            ipc: if cfg!(windows) {
                make("IPC")?
            } else {
                PathBuf::from("/tmp")
            },
        })
    }

    /// The cache directory in use: `/cache/path` if set (and then created, best effort),
    /// else [`Self::cache`].
    #[must_use]
    pub fn cache_directory(&self, settings: &SettingsStore) -> PathBuf {
        let custom = settings.value("/cache/path");
        match custom.as_ref().and_then(|v| v.as_str()) {
            Some(path) if !path.is_empty() => {
                if let Err(error) = std::fs::create_dir_all(path) {
                    tracing::warn!(%error, path, "cannot create the cache directory");
                }
                PathBuf::from(path)
            }
            _ => self.cache.clone(),
        }
    }

    /// The main settings file.
    #[must_use]
    pub fn settings_file(&self) -> PathBuf {
        self.settings.join("settings.json")
    }
}

/// The data root: portable installations use `--portable-dir` or the executable's directory,
/// others the platform location. `None` if the environment doesn't say where that is.
#[must_use]
pub fn root(
    portable: bool,
    portable_directory: Option<&Path>,
    executable_dir: &Path,
    var: impl Fn(&str) -> Option<OsString>,
) -> Option<PathBuf> {
    if portable {
        Some(portable_directory.unwrap_or(executable_dir).to_path_buf())
    } else {
        installed_root(var)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::root;

    #[test]
    fn portable_and_installed_roots() {
        let exe = Path::new("/opt/app");
        let none = |_: &str| None;
        assert_eq!(root(true, None, exe, none), Some(exe.into()));
        let chosen = Path::new("/data");
        assert_eq!(root(true, Some(chosen), exe, none), Some(chosen.into()));
        assert_eq!(root(false, Some(chosen), exe, none), None);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn linux_location_matches_qt() {
        let home = |name: &str| (name == "HOME").then(|| "/home/u".into());
        assert_eq!(
            super::installed_root(home),
            Some("/home/u/.local/share/chatterino".into())
        );
    }
}
