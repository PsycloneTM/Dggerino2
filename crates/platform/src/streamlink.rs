// SPDX-License-Identifier: MIT
//! Starting Streamlink on a stream. Port of `openStreamlink` in `util/StreamLink.cpp`. The
//! quality popup isn't ported, so `Choose` plays the best quality; Flatpak isn't handled.

use std::{
    path::PathBuf,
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

/// Runs Streamlink on `url` in a thread of its own. `failed` gets a message for the user if it
/// can't be started or ends with an error.
pub fn open(settings: &Settings, url: &str, failed: impl FnOnce(String) + Send + 'static) {
    let mut command = Command::new(settings.program());
    command.args(settings.arguments(url)).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let custom = settings.custom_directory.is_some();
    let spawned = std::thread::Builder::new()
        .name("streamlink".to_owned())
        .spawn(move || match command.output() {
            Ok(output) if output.status.success() => {}
            Ok(output) => {
                let text = String::from_utf8_lossy(&output.stdout);
                let errors = String::from_utf8_lossy(&output.stderr);
                let last = text
                    .lines()
                    .chain(errors.lines())
                    .rfind(|line| !line.trim().is_empty())
                    .unwrap_or("no output");
                failed(format!("Streamlink failed: {last}"));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                failed(if custom {
                    "Unable to find Streamlink. Make sure your custom path is the directory the \
                     executable is in."
                        .to_owned()
                } else {
                    "Unable to find Streamlink. If it is installed, you might need to enable \
                     the custom path option."
                        .to_owned()
                });
            }
            Err(error) => failed(format!("Could not start Streamlink: {error}")),
        });
    if let Err(error) = spawned {
        tracing::warn!(%error, "could not start a thread for Streamlink");
    }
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
    fn options_split_like_a_command_line() {
        assert_eq!(
            split_command(r#"  --player "C:\Program Files\mpv.exe"  -a """x""" "#),
            ["--player", r"C:\Program Files\mpv.exe", "-a", "\"x\""]
        );
    }
}
