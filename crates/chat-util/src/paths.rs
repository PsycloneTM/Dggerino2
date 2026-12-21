// SPDX-License-Identifier: MIT
//! Path-string helpers. Ported from `src/util/CombinePath.hpp`.
//!
//! These work on `&str`/`String`, not `Path`, because the C++ code (and the settings files that
//! store these paths) are string based, and the exact output of `QDir::cleanPath` is observable
//! (it always uses `/`, strips a trailing slash, and resolves `.` and `..`).
//!
//! `src/util/FilesystemHelpers.hpp` (`stdPathToQString`/`qStringToStdPath`) has no counterpart:
//! Rust's `Path` and `String` convert directly (`Path::to_string_lossy`, `PathBuf::from`).

/// Which platform's path rules to apply. Exposed so both can be exercised on any OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathStyle {
    /// Only `/` separates segments; `\` is an ordinary character.
    Unix,
    /// `\` is converted to `/`; `C:` and `C:/` drive prefixes and `//server` UNC prefixes are
    /// kept intact.
    Windows,
}

impl PathStyle {
    /// The style of the platform this was compiled for.
    pub const NATIVE: Self = if cfg!(windows) {
        Self::Windows
    } else {
        Self::Unix
    };
}

/// Joins `a` and `b` with a separator and normalises the result.
///
/// Ported from `combinePath`: `QDir::cleanPath(a + QDir::separator() + b)`.
///
/// Faithful quirk: an empty `a` yields an absolute path (`combine_path("", "x") == "/x"`),
/// because the separator is always inserted.
#[must_use]
pub fn combine_path(a: &str, b: &str) -> String {
    combine_path_with(a, b, PathStyle::NATIVE)
}

/// [`combine_path`] with an explicit [`PathStyle`].
#[must_use]
pub fn combine_path_with(a: &str, b: &str, style: PathStyle) -> String {
    // `QDir::separator()` is `\` on Windows, but `cleanPath` converts it to `/` straight away,
    // so inserting `/` is equivalent on both platforms.
    clean_path_with(&format!("{a}/{b}"), style)
}

/// Equivalent of `QDir::cleanPath` for the native platform.
#[must_use]
pub fn clean_path(path: &str) -> String {
    clean_path_with(path, PathStyle::NATIVE)
}

/// Equivalent of `QDir::cleanPath`: separators become `/`, duplicate separators are removed,
/// `.` and `..` segments are resolved as far as possible, and a trailing slash is dropped
/// (except for a root). Symlinks are not consulted. A relative path that cleans to nothing
/// becomes `"."`; an empty input stays empty.
#[must_use]
pub fn clean_path_with(path: &str, style: PathStyle) -> String {
    if path.is_empty() {
        return String::new();
    }

    let windows = style == PathStyle::Windows;
    let name: String = if windows {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };

    let (prefix, rest) = split_root(&name, windows);
    // A prefix that ends in `/` is a root that `..` cannot climb out of.
    let rooted = prefix.ends_with('/');

    let mut segments: Vec<&str> = Vec::new();
    for segment in rest.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.last().is_some_and(|last| *last != "..") {
                    segments.pop();
                } else if !rooted {
                    segments.push("..");
                }
                // else: `..` at a root is dropped.
            }
            other => segments.push(other),
        }
    }

    let joined = segments.join("/");
    if prefix.is_empty() && joined.is_empty() {
        return ".".to_owned();
    }
    format!("{prefix}{joined}")
}

/// Splits off the root of a normalised (`/`-only) path.
///
/// Returns `(prefix, rest)` where `prefix` is one of: `""` (relative), `"/"`, `"X:"`, `"X:/"`
/// or (Windows UNC) `"//server/"` / `"//server"`.
fn split_root(name: &str, windows: bool) -> (String, &str) {
    let bytes = name.as_bytes();

    if windows {
        // Drive letter, optionally followed by a slash: `C:` or `C:/...`.
        if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            return if bytes.get(2) == Some(&b'/') {
                (name[..3].to_owned(), &name[3..])
            } else {
                (name[..2].to_owned(), &name[2..])
            };
        }
        // UNC: exactly two leading slashes, then a server name. `///x` is not UNC.
        if bytes.len() > 2 && bytes[0] == b'/' && bytes[1] == b'/' && bytes[2] != b'/' {
            let server_end = name[2..].find('/').map_or(name.len(), |i| i + 2);
            return if server_end < name.len() {
                (name[..=server_end].to_owned(), &name[server_end + 1..])
            } else {
                (name.to_owned(), "")
            };
        }
    }

    if bytes.first() == Some(&b'/') {
        ("/".to_owned(), &name[1..])
    } else {
        (String::new(), name)
    }
}
