// SPDX-License-Identifier: MIT
//! The `modes` file next to the executable, port of `common/Modes.cpp`.

use std::path::Path;

/// How this installation behaves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modes {
    /// Keep all data next to the executable (or in `--portable-dir`).
    pub portable: bool,
    /// Updates are handled by a package manager.
    pub externally_packaged: bool,
}

impl Modes {
    /// Reads `<executable_dir>/modes`; `portable_flag` is `--portable`.
    #[must_use]
    pub fn load(executable_dir: &Path, portable_flag: bool) -> Self {
        let text = std::fs::read_to_string(executable_dir.join("modes")).unwrap_or_default();
        let has = |mode| text.lines().any(|line| line.trim() == mode);
        Self {
            portable: portable_flag || has("portable"),
            externally_packaged: has("externally-packaged"),
        }
    }
}
