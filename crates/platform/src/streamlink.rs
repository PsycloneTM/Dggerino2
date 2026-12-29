// SPDX-License-Identifier: MIT
//! Starting Streamlink on a stream. Port of `util/StreamLink.cpp`. With the quality `Choose`
//! the caller asks [`qualities`] what there is, and then [`open`]s the one that was picked.

use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const BINARY: &str = if cfg!(windows) {
    "streamlink.exe"
} else {
    "streamlink"
};

/// The `/external/streamlink` settings.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The directory the executable is in; `None` to look it up on the path.
    pub custom_directory: Option<String>,
    /// `preferredQuality` as it is saved.
    pub quality: String,
    /// Further options, as typed on a command line.
    pub options: String,
}

impl Settings {
    fn program(&self) -> PathBuf {
        match &self.custom_directory {
            Some(directory) => PathBuf::from(directory.trim()).join(BINARY),
            None => PathBuf::from(BINARY),
        }
    }

    /// Whether the user is to be asked for the quality: the default, also for an unknown value.
    #[must_use]
    pub fn asks_for_quality(&self) -> bool {
        !matches!(
            self.quality.to_ascii_lowercase().as_str(),
            "source" | "high" | "medium" | "low" | "audio only" | "audioonly"
        )
    }

    /// The program and what goes before its arguments. In a Flatpak it is run on the host.
    fn command(&self, flatpak: bool) -> Command {
        let mut command = if flatpak {
            let mut command = Command::new("flatpak-spawn");
            command.arg("--host").arg(self.program());
            command
        } else {
            Command::new(self.program())
        };
        command.stdin(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;

            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command
    }

    fn arguments(&self, url: &str) -> Vec<String> {
        let (exclude, quality) = match self.quality.to_ascii_lowercase().as_str() {
            "high" => (Some(">720p30"), "high,best"),
            "medium" => (Some(">540p30"), "medium,best"),
            "low" => (Some(">360p30"), "low,best"),
            "audio only" | "audioonly" => (None, "audio,audio_only"),
            _ => (None, "best"),
        };
        let mut arguments = Vec::new();
        if let Some(exclude) = exclude {
            arguments.extend(["--stream-sorting-excludes".to_owned(), exclude.to_owned()]);
        }
        arguments.extend(self.chosen_arguments(url, quality));
        arguments
    }

    /// The arguments for a quality in Streamlink's own words.
    fn chosen_arguments(&self, url: &str, quality: &str) -> Vec<String> {
        let mut arguments = vec![url.to_owned(), quality.to_owned()];
        arguments.extend(split_command(&self.options));
        arguments
    }
}

/// `QProcess::splitCommand`: split at spaces, except between double quotes. Three quotes in a
/// row stand for one.
fn split_command(command: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut argument = String::new();
    let mut quotes = 0;
    let mut quoted = false;
    for c in command.chars() {
        if c == '"' {
            quotes += 1;
            if quotes == 3 {
                quotes = 0;
                argument.push(c);
            }
            continue;
        }
        if quotes == 1 {
            quoted = !quoted;
        }
        quotes = 0;
        if !quoted && c.is_whitespace() {
            if !argument.is_empty() {
                arguments.push(std::mem::take(&mut argument));
            }
        } else {
            argument.push(c);
        }
    }
    if !argument.is_empty() {
        arguments.push(argument);
    }
    arguments
}

/// Why Streamlink did not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// It could not be started; a sentence for the user.
    NotStarted(String),
    /// It ran and reported an error; what it printed.
    Output(String),
}

/// The qualities in the last line of what `streamlink <url>` prints, best first.
fn parse_qualities(output: &str) -> Option<Vec<String>> {
    let last = output.trim().lines().last()?.trim();
    let list = last.strip_prefix("Available streams: ")?;
    let mut names: Vec<&str> = list.split(", ").collect();
    let mut qualities = Vec::new();
    while let Some(mut name) = names.pop() {
        // one quality can be both: "900p60 (worst, best)"
        if name == "best)" {
            name = names.pop()?;
        }
        let name = name
            .strip_suffix(" (worst)")
            .or_else(|| name.strip_suffix(" (best)"))
            .or_else(|| name.strip_suffix(" (worst"))
            .unwrap_or(name);
        qualities.push(name.to_owned());
    }
    Some(qualities)
}

/// Runs Streamlink and gives its exit status and everything it printed.
fn run(mut command: Command, custom: bool) -> Result<(bool, String), Failure> {
    match command.output() {
        Ok(output) => {
            let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&output.stderr));
            Ok((output.status.success(), text))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Err(Failure::NotStarted(
            if custom {
                "Unable to find Streamlink executable. Make sure your custom path is \
                     pointing to the directory where the streamlink executable is located."
            } else {
                "Unable to find Streamlink executable. If you have Streamlink installed, \
                     you might need to enable the custom path option."
            }
            .to_owned(),
        )),
        Err(error) => Err(Failure::NotStarted(format!(
            "Could not start Streamlink: {error}"
        ))),
    }
}

fn in_thread(work: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("streamlink".to_owned())
        .spawn(work);
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start a thread for Streamlink");
    }
}

fn flatpak() -> bool {
    Path::new("/.flatpak-info").exists()
}

/// Runs Streamlink on `url` in a thread of its own, in `quality` if one was picked and else as
/// the settings say. `failed` is called if it can't be started or ends with an error.
pub fn open(
    settings: &Settings,
    url: &str,
    quality: Option<&str>,
    failed: impl FnOnce(Failure) + Send + 'static,
) {
    let mut command = settings.command(flatpak());
    command.args(match quality {
        Some(quality) => settings.chosen_arguments(url, quality),
        None => settings.arguments(url),
    });
    let custom = settings.custom_directory.is_some();
    in_thread(move || match run(command, custom) {
        Ok((true, _)) => {}
        Ok((false, text)) => failed(Failure::Output(text)),
        Err(failure) => failed(failure),
    });
}

/// Asks Streamlink, in a thread of its own, which qualities `url` has.
pub fn qualities(
    settings: &Settings,
    url: &str,
    done: impl FnOnce(Result<Vec<String>, Failure>) + Send + 'static,
) {
    let mut command = settings.command(flatpak());
    command.args([url, "--default-stream=KKona"]);
    let custom = settings.custom_directory.is_some();
    in_thread(move || {
        // as in C++, the list counts even if Streamlink ends with an error
        done(
            run(command, custom)
                .and_then(|(_, text)| parse_qualities(&text).ok_or(Failure::Output(text))),
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(quality: &str, options: &str) -> Vec<String> {
        let settings = Settings {
            quality: quality.to_owned(),
            options: options.to_owned(),
            ..Settings::default()
        };
        settings.arguments("URL")
    }

    #[test]
    fn quality_becomes_streamlinks_terms() {
        assert_eq!(arguments("Choose", ""), ["URL", "best"]);
        assert_eq!(arguments("Audio only", ""), ["URL", "audio,audio_only"]);
        assert_eq!(
            arguments("Medium", ""),
            ["--stream-sorting-excludes", ">540p30", "URL", "medium,best"]
        );
    }

    #[test]
    fn qualities_are_listed_best_first() {
        let output =
            "[cli] Found plugin\nAvailable streams: audio_only, 360p (worst), 720p60 (best)\n";
        assert_eq!(
            parse_qualities(output).unwrap(),
            ["720p60", "360p", "audio_only"]
        );
        assert_eq!(
            parse_qualities("Available streams: 900p60 (worst, best)").unwrap(),
            ["900p60"]
        );
        assert_eq!(parse_qualities("error: No playable streams found"), None);
    }

    #[test]
    fn asks_only_when_no_quality_is_chosen() {
        let asks = |quality: &str| {
            Settings {
                quality: quality.to_owned(),
                ..Settings::default()
            }
            .asks_for_quality()
        };
        assert!(asks("") && asks("Choose") && asks("nonsense"));
        assert!(!asks("Source") && !asks("Audio only") && !asks("high"));
    }

    #[test]
    fn a_flatpak_runs_streamlink_on_the_host() {
        let command = Settings::default().command(true);
        assert_eq!(command.get_program(), "flatpak-spawn");
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["--host", BINARY]);
    }

    #[test]
    fn options_split_like_a_command_line() {
        assert_eq!(
            split_command(r#"  --player "C:\Program Files\mpv.exe"  -a """x""" "#),
            ["--player", r"C:\Program Files\mpv.exe", "-a", "\"x\""]
        );
    }
}
