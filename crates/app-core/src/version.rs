// SPDX-License-Identifier: MIT
//! Version strings.

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The version of a nightly build, which `build.yml` names when it makes one.
const NIGHTLY: Option<&str> = option_env!("DGGERINO_NIGHTLY");

/// What `--version` prints and the title bar shows (`Version::fullVersion`).
#[must_use]
pub fn full_version() -> String {
    let debug = if cfg!(debug_assertions) { " DEBUG" } else { "" };
    named(NIGHTLY) + debug
}

fn named(nightly: Option<&str>) -> String {
    match nightly.filter(|version| !version.is_empty()) {
        Some(version) => format!("Dggerino Nightly {version}"),
        None => format!("Dggerino {VERSION}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_nightly_build_says_so() {
        assert_eq!(named(Some("0.0.57")), "Dggerino Nightly 0.0.57");
        assert_eq!(named(None), format!("Dggerino {VERSION}"));
        assert_eq!(named(Some("")), format!("Dggerino {VERSION}"));
    }
}
