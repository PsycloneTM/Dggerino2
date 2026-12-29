// SPDX-License-Identifier: MIT
//! Keeps what providers answered, for when they can't be reached. Ported from
//! `readProviderEmotesCache` in `src/util/Helpers.cpp`. The files are those of the C++ app.

use std::io::{Read, Write};
use std::path::PathBuf;

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use serde_json::Value;

/// No answer of a provider is longer than this.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

/// The folder with the answers.
#[derive(Debug, Clone, Default)]
pub(crate) struct ResponseCache {
    /// None to keep nothing.
    pub(crate) folder: Option<PathBuf>,
}

impl ResponseCache {
    fn path(&self, id: &str, provider: &str) -> Option<PathBuf> {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '.';
        let is_safe = !id.is_empty() && id.chars().all(is_plain);
        let folder = self.folder.as_ref().filter(|_| is_safe)?;
        Some(folder.join(format!("{id}.{provider}")))
    }

    pub(crate) fn read(&self, id: &str, provider: &str) -> Option<Value> {
        let bytes = std::fs::read(self.path(id, provider)?).ok()?;
        let answer = decompress(&bytes)
            .and_then(|answer| serde_json::from_slice(&answer).map_err(std::io::Error::other));
        answer
            .inspect_err(|error| {
                tracing::warn!(target: "emotes", "can't read cached {id}.{provider}: {error}");
            })
            .ok()
    }

    /// Writes in the background. Call it on a Tokio runtime.
    pub(crate) fn write(&self, id: &str, provider: &str, answer: &[u8]) {
        let Some(path) = self.path(id, provider) else {
            return;
        };
        let answer = answer.to_vec();
        tokio::task::spawn_blocking(move || {
            let written = compress(&answer).and_then(|bytes| std::fs::write(&path, bytes));
            if let Err(error) = written {
                tracing::warn!(target: "emotes", "can't write {}: {error}", path.display());
            }
        });
    }
}

/// Like `qCompress`: the length in big endian, then zlib data.
fn compress(answer: &[u8]) -> std::io::Result<Vec<u8>> {
    let length = u32::try_from(answer.len()).map_err(std::io::Error::other)?;
    let mut encoder = ZlibEncoder::new(length.to_be_bytes().to_vec(), Compression::default());
    encoder.write_all(answer)?;
    encoder.finish()
}

fn decompress(bytes: &[u8]) -> std::io::Result<Vec<u8>> {
    let data = bytes.get(4..).unwrap_or_default();
    let mut answer = Vec::new();
    ZlibDecoder::new(data)
        .take(MAX_BYTES)
        .read_to_end(&mut answer)?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn reads_what_qt_writes() {
        // qCompress("[1]")
        let bytes = [
            0, 0, 0, 3, 0x78, 0x9c, 0x8b, 0x36, 0x8c, 0x05, 0x00, 0x01, 0xd3, 0x00, 0xea,
        ];
        assert_eq!(decompress(&bytes).unwrap(), b"[1]");
        let written = compress(b"[1]").unwrap();
        assert_eq!(&written[..6], &bytes[..6]);
        assert_eq!(decompress(&written).unwrap(), b"[1]");
        assert!(decompress(b"not zlib data").is_err());
    }

    #[test]
    fn only_plain_ids_are_file_names() {
        let folder = Some(PathBuf::from("cache"));
        let cache = ResponseCache { folder };
        assert!(cache.path("../12", "seventv").is_none());
        assert!(cache.path("", "seventv").is_none());
        let path = cache.path("kick.12", "seventv").unwrap();
        assert!(path.ends_with("kick.12.seventv"));
    }
}
