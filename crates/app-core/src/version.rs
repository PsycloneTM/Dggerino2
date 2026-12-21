// SPDX-License-Identifier: MIT
//! Version strings.

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What `--version` prints.
#[must_use]
pub fn full_version() -> String {
    let debug = if cfg!(debug_assertions) { " DEBUG" } else { "" };
    format!("Chatterino DGG {VERSION}{debug}")
}
