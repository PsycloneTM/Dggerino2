// SPDX-License-Identifier: MIT
//! Downloaded images on disk, so that they are fetched once and not at every start. As in the C++
//! (`NetworkRequest::cache`, `RunGui.cpp` `clearCache`): one file per address, removed after 14
//! days.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
    time::{Duration, SystemTime},
};

const LIFETIME: Duration = Duration::from_secs(14 * 24 * 60 * 60);

#[derive(Debug, Clone)]
pub(crate) struct ImageCache {
    /// Shared, so that a new `/cache/path` applies to the images asked for from then on.
    directory: Arc<RwLock<PathBuf>>,
}

impl ImageCache {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self {
            directory: Arc::new(RwLock::new(directory)),
        }
    }

    pub(crate) fn directory(&self) -> PathBuf {
        let directory = self.directory.read();
        directory.unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub(crate) fn set_directory(&self, directory: PathBuf) {
        let current = self.directory.write();
        *current.unwrap_or_else(PoisonError::into_inner) = directory;
    }

    /// The file of `url`: its 128-bit FNV-1a hash, which stays the same between builds.
    fn path(&self, url: &str) -> PathBuf {
        let hash = url.bytes().fold(
            0x6c62_272e_07bb_0142_62b8_2175_6295_c58d_u128,
            |hash, byte| {
                (hash ^ u128::from(byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b)
            },
        );
        self.directory().join(format!("{hash:032x}"))
    }

    pub(crate) fn read(&self, url: &str) -> Option<Vec<u8>> {
        fs::read(self.path(url))
            .ok()
            .filter(|data| !data.is_empty())
    }

    /// Writes aside and renames, so that a half-written file is never read.
    pub(crate) fn write(&self, url: &str, data: &[u8]) -> io::Result<()> {
        let path = self.path(url);
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let partial = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&partial, data)?;
        fs::rename(&partial, &path)
    }

    /// Removes the files that are too old at `now`.
    pub(crate) fn remove_old(&self, now: SystemTime) {
        for entry in cached_files(&self.directory()) {
            let old = entry
                .metadata()
                .ok()
                .filter(fs::Metadata::is_file)
                .and_then(|metadata| metadata.modified().ok())
                .and_then(|modified| now.duration_since(modified).ok())
                .is_some_and(|age| age > LIFETIME);
            if old && let Err(error) = fs::remove_file(entry.path()) {
                tracing::warn!(%error, "could not remove a cached file");
            }
        }
    }
}

/// Removes every cached image in `directory`, for "Clear Cache". C++ deletes the whole folder,
/// which would take the user's own files with it if `/cache/path` pointed at one of theirs.
pub(crate) fn clear(directory: &Path) {
    for entry in cached_files(directory) {
        if entry.metadata().is_ok_and(|metadata| metadata.is_file())
            && let Err(error) = fs::remove_file(entry.path())
        {
            tracing::warn!(%error, "could not remove a cached file");
        }
    }
}

/// The entries named as a cache names its files: a hash in hex, here or in C++.
fn cached_files(directory: &Path) -> impl Iterator<Item = fs::DirEntry> {
    let entries = fs::read_dir(directory).into_iter().flatten().flatten();
    entries.filter(|entry| {
        entry.file_name().to_str().is_some_and(|name| {
            let hash = name.split('.').next().unwrap_or(name);
            hash.len() >= 32 && hash.bytes().all(|b| b.is_ascii_hexdigit())
        })
    })
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{ImageCache, LIFETIME};

    #[test]
    fn keeps_images_until_they_are_old() {
        let directory =
            std::env::temp_dir().join(format!("dggerino-images-{}", std::process::id()));
        let cache = ImageCache::new(directory.clone());
        assert_eq!(cache.read("https://a"), None);
        cache.write("https://a", b"one").unwrap();
        cache.write("https://b", b"two").unwrap();
        assert_eq!(cache.read("https://a"), Some(b"one".to_vec()));
        assert_eq!(cache.read("https://b"), Some(b"two".to_vec()));

        cache.remove_old(SystemTime::now());
        assert!(cache.read("https://a").is_some());
        cache.remove_old(SystemTime::now() + LIFETIME + Duration::from_secs(60));
        assert_eq!(cache.read("https://a"), None);
        let _ = std::fs::remove_dir_all(directory);
    }
}
