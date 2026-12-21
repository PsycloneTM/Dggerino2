// SPDX-License-Identifier: MIT
//! Environment variables, port of `common/Env.cpp` (only what the Rust client reads so far).
//! `CHATTERINO2_PROXY_URL` is read by `chat-net` itself.

use std::path::PathBuf;

/// The environment settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// `CHATTERINO_LOG_TO_FILE`: also write the log to this file.
    pub log_to_file: Option<PathBuf>,
}

impl Env {
    /// Reads the process environment.
    #[must_use]
    pub fn from_process() -> Self {
        Self {
            log_to_file: std::env::var_os("CHATTERINO_LOG_TO_FILE")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
        }
    }
}
