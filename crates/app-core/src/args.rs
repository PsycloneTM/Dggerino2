// SPDX-License-Identifier: MIT
//! Command line, port of `common/Args.cpp`.

use std::path::PathBuf;

/// `t:name` or `name`. Other platforms are rejected.
fn parse_activate(value: String) -> Option<String> {
    match value.split_once(':') {
        None => Some(value),
        Some(("t", name)) => Some(name.to_owned()),
        Some(_) => None,
    }
}

/// `t:a;b;...`. C++ searches each entry for `(.):(.*)`, so the platform is the one character
/// before the first colon that has one.
fn parse_channels(value: &str) -> Vec<String> {
    value
        .split(';')
        .filter(|entry| !entry.is_empty())
        .filter_map(|entry| {
            let Some((colon, _)) = entry.match_indices(':').find(|(i, _)| *i > 0) else {
                return Some(entry.to_owned());
            };
            let platform = entry[..colon].chars().next_back();
            (platform == Some('t')).then(|| entry[colon + 1..].to_owned())
        })
        .collect()
}

/// The parsed command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Args {
    /// `-V`, `--version`.
    pub print_version: bool,
    /// `-h`, `--help`.
    pub help: bool,
    /// `-v`, `--verbose`.
    pub verbose: bool,
    /// `--safe-mode`.
    pub safe_mode: bool,
    /// `--login <username>`.
    pub initial_login: Option<String>,
    /// `-c`, `--channels`: the Twitch channel names; other platforms are dropped, as in C++.
    pub channels: Vec<String>,
    /// `-a`, `--activate`: a Twitch channel name.
    pub activate: Option<String>,
    /// `--portable`.
    pub portable: bool,
    /// `--portable-dir <directory>`, made absolute.
    pub portable_directory: Option<PathBuf>,
    /// The browser started us as its native messaging host.
    pub run_browser_extension_host: bool,
    /// `--crash-recovery`.
    pub crash_recovery: bool,
    /// `--cr-exception-code <code>`; 0 if it isn't a number.
    pub exception_code: Option<u32>,
    /// `--cr-exception-message <message>`.
    pub exception_message: Option<String>,
    /// `--x-attach-split-to-window <id>`: run frameless inside that window, without the main
    /// window; 0 if it isn't a number.
    pub parent_window_id: Option<u64>,
    /// `--use-old-scaling`.
    pub use_old_scaling: bool,
    /// `--use-local-eventsub`, debug builds only.
    pub use_local_eventsub: bool,
    /// Set by options that must not change what is saved.
    pub dont_save_settings: bool,
    /// Options that weren't understood. The caller logs them once logging is set up.
    pub unknown: Vec<String>,
}

impl Args {
    /// Parses the arguments after the program name. Never fails: like the C++ app, unknown
    /// options are collected and ignored.
    #[must_use]
    pub fn parse<I>(args: I) -> Self
    where
        I: IntoIterator<Item = String>,
    {
        let mut out = Self::default();
        let mut args = args.into_iter();
        let mut first_positional: Option<String> = None;
        while let Some(arg) = args.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) if name.starts_with('-') => (name, Some(value.to_owned())),
                _ => (arg.as_str(), None),
            };
            let mut value = || inline.clone().or_else(|| args.next());
            match name {
                "-V" | "--version" => out.print_version = true,
                "-h" | "--help" => out.help = true,
                "-v" | "--verbose" => out.verbose = true,
                "--safe-mode" => out.safe_mode = true,
                "--portable" => out.portable = true,
                // passed by browsers during native messaging; ignored
                "--parent-window" => {}
                "--crash-recovery" => out.crash_recovery = true,
                "--cr-exception-code" => {
                    out.exception_code = value().map(|v| v.parse().unwrap_or(0));
                }
                "--cr-exception-message" => out.exception_message = value(),
                "--x-attach-split-to-window" => {
                    out.parent_window_id = value().map(|v| v.parse().unwrap_or(0));
                }
                "--use-old-scaling" => out.use_old_scaling = true,
                "--use-local-eventsub" if cfg!(debug_assertions) => out.use_local_eventsub = true,
                "--login" => out.initial_login = value(),
                "-a" | "--activate" => out.activate = value().and_then(parse_activate),
                "-c" | "--channels" => {
                    out.channels = value().map(|v| parse_channels(&v)).unwrap_or_default();
                }
                "--portable-dir" => {
                    out.portable_directory = value()
                        .map(|v| std::path::absolute(&v).unwrap_or_else(|_| PathBuf::from(v)));
                }
                "--" => {
                    first_positional = first_positional.or_else(|| args.next());
                    break;
                }
                option if option.starts_with('-') => out.unknown.push(option.to_owned()),
                // `arg`, not `name`: a positional argument may contain `=`
                _ => {
                    first_positional.get_or_insert_with(|| arg.clone());
                }
            }
        }
        out.run_browser_extension_host = first_positional
            .is_some_and(|p| p.starts_with("chrome-extension://") || p.ends_with(".json"));
        out.dont_save_settings = !out.channels.is_empty() || out.parent_window_id.is_some();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Args;

    fn parse(line: &str) -> Args {
        Args::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn reads_flags_and_values() {
        let args = parse("-v --login=Cyclone --portable --portable-dir /tmp/x --safe-mode");
        assert!(args.verbose && args.portable && args.safe_mode);
        assert_eq!(args.initial_login.as_deref(), Some("Cyclone"));
        // Windows puts the current drive in front of a rooted path
        let dir = std::path::absolute("/tmp/x").unwrap();
        assert_eq!(args.portable_directory, Some(dir));
        assert!(!args.dont_save_settings);
    }

    #[test]
    fn custom_channels_stop_saving_and_unknown_options_are_kept() {
        let args = parse("-c t:forsen --nope");
        assert!(args.dont_save_settings);
        assert_eq!(args.unknown, ["--nope"]);
        assert_eq!(args.channels, ["forsen"]);
    }

    #[test]
    fn channels_and_activate_follow_cpp_prefixes() {
        let args = parse("--channels=t:a;;b;k:c;xt:d -a t:e");
        assert_eq!(args.channels, ["a", "b", "d"]);
        assert_eq!(args.activate.as_deref(), Some("e"));
        let args = parse("-c k:c -a k:e");
        assert!(args.channels.is_empty() && args.activate.is_none());
        assert!(!args.dont_save_settings);
    }

    #[test]
    fn values_and_repeats_behave_like_qt() {
        let args = parse("--login -x --login last");
        assert_eq!(args.initial_login.as_deref(), Some("last"));
        assert_eq!(parse("--login -x").initial_login.as_deref(), Some("-x"));
        assert_eq!(parse("--login").initial_login, None);
        assert!(!parse("-- --portable").portable);
    }

    #[test]
    fn hidden_options_take_their_values() {
        let args = parse(
            "--crash-recovery --cr-exception-code 5 --cr-exception-message x.json \
             --x-attach-split-to-window 42 --parent-window",
        );
        assert!(args.crash_recovery && args.dont_save_settings);
        assert_eq!(args.exception_code, Some(5));
        assert_eq!(args.parent_window_id, Some(42));
        assert!(!args.run_browser_extension_host && args.unknown.is_empty());
    }

    #[test]
    fn parent_window_is_ignored_in_both_forms() {
        // It is a flag in C++, but browsers send `=<handle>`, which C++ only warns about.
        for line in ["--parent-window", "--parent-window=7"] {
            assert_eq!(parse(line), Args::default(), "{line}");
        }
        // the bare flag takes no value
        assert!(parse("--parent-window --portable").portable);
    }

    #[test]
    fn browser_extension_host_is_detected_from_the_first_positional() {
        for line in ["chrome-extension://abc/", "/x/manifest.json ext@id"] {
            assert!(parse(line).run_browser_extension_host, "{line}");
        }
        assert!(!parse("other x.json").run_browser_extension_host);
    }
}
