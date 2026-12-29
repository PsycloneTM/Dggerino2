// SPDX-License-Identifier: MIT
//! Starting Streamlink on a stream. Port of `openStreamlink` in `util/StreamLink.cpp`. Flatpak
//! isn't handled.

use std::{
    io::Read,
    path::PathBuf,
    process::{Command, Stdio},
};

use chat_util::command_line::split_command;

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
    /// Whether the user picks the quality of each stream, which is so unless they chose one.
    #[must_use]
    pub fn asks_for_quality(&self) -> bool {
        self.quality.is_empty() || self.quality.eq_ignore_ascii_case("choose")
    }

    fn program(&self) -> PathBuf {
        match &self.custom_directory {
            Some(directory) => PathBuf::from(directory.trim()).join(BINARY),
            None => PathBuf::from(BINARY),
        }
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
        arguments.extend([url.to_owned(), quality.to_owned()]);
        arguments.extend(split_command(&self.options));
        arguments
    }
}

/// Why nothing was opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Streamlink could not be started, most likely as it isn't there.
    NotStarted,
    /// It ended with an error, or offered no streams. This is all that it printed.
    Output(String),
}

/// Runs Streamlink on `url` with the preferred quality, in a thread of its own. `failed` gets
/// what went wrong, if anything did.
pub fn open(settings: &Settings, url: &str, failed: impl FnOnce(Failure) + Send + 'static) {
    play(settings, settings.arguments(url), failed);
}

/// The same with one of the [`qualities`].
pub fn open_with(
    settings: &Settings,
    url: &str,
    quality: &str,
    failed: impl FnOnce(Failure) + Send + 'static,
) {
    let mut arguments = vec![url.to_owned(), quality.to_owned()];
    arguments.extend(split_command(&settings.options));
    play(settings, arguments, failed);
}

fn play(
    settings: &Settings,
    arguments: Vec<String>,
    failed: impl FnOnce(Failure) + Send + 'static,
) {
    run(settings, arguments, move |ended| match ended {
        Ok((true, _)) => {}
        Ok((false, output)) => failed(Failure::Output(output)),
        Err(failure) => failed(failure),
    });
}

/// Asks Streamlink which qualities the stream at `url` has, in the order of the C++. `done` is
/// called in another thread.
pub fn qualities(
    settings: &Settings,
    url: &str,
    done: impl FnOnce(Result<Vec<String>, Failure>) + Send + 'static,
) {
    // no stream has this name, so it answers with those that there are
    let arguments = vec![url.to_owned(), "--default-stream=KKona".to_owned()];
    run(settings, arguments, move |ended| {
        done(ended.and_then(|(_, output)| offered(&output).ok_or(Failure::Output(output))));
    });
}

/// The qualities in the last line of what Streamlink printed.
fn offered(output: &str) -> Option<Vec<String>> {
    let last = output.trim().lines().last()?.trim();
    let mut listed = last.strip_prefix("Available streams: ")?.rsplit(", ");
    let mut found = Vec::new();
    while let Some(option) = listed.next() {
        // the only quality is "720p (worst, best)"
        let option = if option == "best)" {
            listed.next()?
        } else {
            option
        };
        let end = [" (worst)", " (best)", " (worst"]
            .into_iter()
            .find_map(|mark| option.strip_suffix(mark));
        found.push(end.unwrap_or(option).to_owned());
    }
    Some(found)
}

/// Runs Streamlink to its end in a thread of its own. `done` gets whether it ended well and all
/// that it printed.
fn run(
    settings: &Settings,
    arguments: Vec<String>,
    done: impl FnOnce(Result<(bool, String), Failure>) + Send + 'static,
) {
    let mut command = Command::new(settings.program());
    command.args(arguments).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let spawned = std::thread::Builder::new()
        .name("streamlink".to_owned())
        .spawn(move || {
            done(ended(command).map_err(|error| {
                tracing::warn!(%error, "could not run Streamlink");
                Failure::NotStarted
            }));
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start a thread for Streamlink");
    }
}

fn ended(mut command: Command) -> std::io::Result<(bool, String)> {
    // one pipe, so that errors stay between the other lines (`MergedChannels`)
    let (mut output, input) = std::io::pipe()?;
    command.stdout(input.try_clone()?).stderr(input);
    let mut child = command.spawn()?;
    // reading ends once no one can write
    drop(command);
    let mut printed = Vec::new();
    output.read_to_end(&mut printed)?;
    let status = child.wait()?;
    Ok((
        status.success(),
        String::from_utf8_lossy(&printed).into_owned(),
    ))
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
        assert_eq!(arguments("Best", ""), ["URL", "best"]);
        assert_eq!(arguments("Audio only", ""), ["URL", "audio,audio_only"]);
        assert_eq!(
            arguments("Medium", ""),
            ["--stream-sorting-excludes", ">540p30", "URL", "medium,best"]
        );
    }

    #[test]
    fn offered_qualities_are_read_from_the_last_line() {
        let line = "error: no such stream.\n Available streams: audio_only, 160p (worst), \
                    720p60, 1080p60 (best)\n";
        let found = offered(line).unwrap();
        assert_eq!(found, ["1080p60", "720p60", "160p", "audio_only"]);
        let only = offered("Available streams: audio_only, 900p60 (worst, best)").unwrap();
        assert_eq!(only, ["900p60", "audio_only"]);
        assert_eq!(
            offered("error: No playable streams found on this URL"),
            None
        );
        assert_eq!(offered("Available streams: best)"), None);
    }

    #[test]
    fn a_missing_program_is_told() {
        let settings = Settings {
            custom_directory: Some("/no/such/directory".to_owned()),
            ..Settings::default()
        };
        assert!(settings.asks_for_quality());
        let (sender, answer) = std::sync::mpsc::channel();
        open(&settings, "URL", move |failure| {
            sender.send(failure).unwrap()
        });
        assert_eq!(answer.recv(), Ok(Failure::NotStarted));
    }
}
