// SPDX-License-Identifier: MIT
//! Version strings.

use std::cmp::Ordering;

/// The version of this build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The versions that `build.yml` names when it makes a nightly build or a release.
const NIGHTLY: Option<&str> = option_env!("DGGERINO_NIGHTLY");
const RELEASE: Option<&str> = option_env!("DGGERINO_RELEASE");

/// Where a build comes from, with its version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Build {
    /// Made from a commit.
    Nightly(&'static str),
    /// Made from a version tag.
    Release(&'static str),
    /// Made by hand: there is nothing to update it to.
    Local,
}

/// What this build is.
#[must_use]
pub fn build() -> Build {
    match (named(NIGHTLY), named(RELEASE)) {
        (Some(version), _) => Build::Nightly(version),
        (None, Some(version)) => Build::Release(version),
        (None, None) => Build::Local,
    }
}

/// A workflow sets the one that does not apply to nothing.
fn named(version: Option<&'static str>) -> Option<&'static str> {
    version.filter(|version| !version.is_empty())
}

/// Whether a release counts as a beta: all do before 1.0.
#[must_use]
pub fn is_beta(version: &str) -> bool {
    parse(version).is_none_or(|(numbers, before)| numbers[0] == 0 || !before.is_empty())
}

/// What `--version` prints and the title bar shows (`Version::fullVersion`).
#[must_use]
pub fn full_version() -> String {
    let debug = if cfg!(debug_assertions) { " DEBUG" } else { "" };
    title(build()) + debug
}

fn title(build: Build) -> String {
    match build {
        Build::Nightly(version) => format!("Dggerino Nightly {version}"),
        Build::Release(version) if is_beta(version) => format!("Dggerino Beta {version}"),
        Build::Release(version) => format!("Dggerino {version}"),
        Build::Local => format!("Dggerino {VERSION}"),
    }
}

/// The three numbers of a version, and what follows a `-`.
fn parse(version: &str) -> Option<([u64; 3], &str)> {
    let version = version.split('+').next()?;
    let (numbers, before) = version.split_once('-').unwrap_or((version, ""));
    let mut numbers = numbers.split('.').map(|number| number.parse().ok());
    let parsed = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some((parsed, before))
}

/// How two semantic versions compare, or `None` if one of them isn't one.
#[must_use]
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let ((a, a_before), (b, b_before)) = (parse(a)?, parse(b)?);
    Some(a.cmp(&b).then_with(|| {
        match (a_before.is_empty(), b_before.is_empty()) {
            (true, true) => Ordering::Equal,
            // a version comes after its own betas
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => compare_before(a_before, b_before),
        }
    }))
}

fn compare_before(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.split('.'), b.split('.'));
    loop {
        let order = match (a.next(), b.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (Some(a), Some(b)) => match (a.parse::<u64>(), b.parse::<u64>()) {
                (Ok(a), Ok(b)) => a.cmp(&b),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => a.cmp(b),
            },
        };
        if order != Ordering::Equal {
            return order;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_says_what_kind_of_build_it_is() {
        assert_eq!(title(Build::Nightly("0.0.57")), "Dggerino Nightly 0.0.57");
        assert_eq!(title(Build::Release("0.1.0")), "Dggerino Beta 0.1.0");
        assert_eq!(
            title(Build::Release("1.0.0-beta.1")),
            "Dggerino Beta 1.0.0-beta.1"
        );
        assert_eq!(title(Build::Release("1.0.0")), "Dggerino 1.0.0");
        assert_eq!(title(Build::Local), format!("Dggerino {VERSION}"));
        assert_eq!(named(Some("")), None);
    }

    /// `Updates.MustBeDowngrade`
    #[test]
    fn must_be_downgrade() {
        for (online, current) in [
            ("1.0.0", "2.4.5"),
            ("2.0.0", "2.4.5"),
            ("2.4.0", "2.4.5"),
            ("2.4.4-beta", "2.4.5"),
            ("2.4.5-beta", "2.4.5"),
            ("2.4.5-beta.1", "2.4.5-beta.2"),
            ("2.4.5-beta", "2.4.5-beta.2"),
            ("2.4.5-beta.2", "2.4.6-beta.1"),
            ("2.5.4", "2.5.5-beta.1"),
        ] {
            assert_eq!(compare(online, current), Some(Ordering::Less), "{online}");
        }
    }

    /// `Updates.MustNotBeDowngrade`
    #[test]
    fn must_not_be_downgrade() {
        assert_eq!(compare("2.4.5", "2.4.5"), Some(Ordering::Equal));
        assert_eq!(compare("2.4.5", "2.4.5-beta"), Some(Ordering::Greater));
        assert_eq!(
            compare("2.4.5-beta.10", "2.4.5-beta.9"),
            Some(Ordering::Greater)
        );
    }

    /// `Updates.ValidateCurrentVersion`
    #[test]
    fn the_current_version_is_valid() {
        assert!(parse(VERSION).is_some());
        for wrong in ["nightly-build", "1.2", "1.2.3.4", "", "a.b.c"] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }
}
