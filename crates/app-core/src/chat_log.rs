// SPDX-License-Identifier: MIT
//! Chat logs on disk, port of `src/singletons/Logging.cpp`, `singletons/helper/LoggingChannel.cpp`
//! and `controllers/logging/ChannelLog.cpp` (WP-306).
//!
//! As in the C++, a channel without a platform name is not logged. Only Twitch channels have one
//! today, so destiny.gg chat is not written (see `DEVIATIONS.md`).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chat_layout::time_format::format_time;
use chat_model::channel::ChatLogger;
use chat_model::element::TimeOfDay;
use chat_model::flags::MessageFlags;
use chat_model::message::Message;
use jiff::{Timestamp, Zoned, tz::TimeZone};
use serde_json::Value;

use crate::settings::SettingsStore;

/// The `/logging/*` settings, and the two reply settings that change the logged text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSettings {
    /// `/logging/enabled`.
    pub enabled: bool,
    /// `/logging/onlyLogListedChannels`.
    pub only_listed: bool,
    /// The names in `/logging/channels`, lower-cased.
    pub listed: HashSet<String>,
    /// `/logging/separatelyStoreStreamLogs`.
    pub separate_stream_logs: bool,
    /// `/logging/logTimestampFormat`; `Disable` leaves the time out.
    pub timestamp_format: String,
    /// `/logging/tryUseTwitchTimestamps`.
    pub use_message_timestamps: bool,
    /// `/appearance/stripReplyMention`.
    pub strip_reply_mention: bool,
    /// `/appearance/hideReplyContext`.
    pub hide_reply_context: bool,
    /// Where the logs go: `/logging/path`, or the default directory if that is empty.
    pub directory: PathBuf,
}

impl LogSettings {
    /// Reads the settings; `default_directory` is [`crate::Paths::logs`].
    #[must_use]
    pub fn read(settings: &SettingsStore, default_directory: &Path) -> Self {
        let flag = |path: &str, default: bool| {
            settings
                .value(path)
                .and_then(|value| value.as_bool())
                .unwrap_or(default)
        };
        let text = |path: &str| match settings.value(path) {
            Some(Value::String(text)) => Some(text),
            _ => None,
        };
        let listed = match settings.value("/logging/channels") {
            Some(Value::Array(entries)) => entries
                .iter()
                .filter_map(|entry| entry.get("channelName")?.as_str())
                .map(str::to_lowercase)
                .collect(),
            _ => HashSet::new(),
        };
        Self {
            enabled: flag("/logging/enabled", false),
            only_listed: flag("/logging/onlyLogListedChannels", false),
            listed,
            separate_stream_logs: flag("/logging/separatelyStoreStreamLogs", false),
            timestamp_format: text("/logging/logTimestampFormat")
                .unwrap_or_else(|| "hh:mm:ss".to_owned()),
            use_message_timestamps: flag("/logging/tryUseTwitchTimestamps", false),
            strip_reply_mention: flag("/appearance/stripReplyMention", true),
            hide_reply_context: flag("/appearance/hideReplyContext", false),
            directory: text("/logging/path")
                .filter(|path| !path.is_empty())
                .map_or_else(|| default_directory.to_path_buf(), PathBuf::from),
        }
    }
}

fn date_of(time: &Zoned) -> String {
    time.strftime("%Y-%m-%d").to_string()
}

fn marker(what: &str, now: &Zoned) -> String {
    format!(
        "# {what} logging at {}\n",
        now.strftime("%Y-%m-%d %H:%M:%S %Z")
    )
}

/// A write that fails must not disturb the chat.
fn append(file: &mut File, line: &str) {
    if let Err(error) = file.write_all(line.as_bytes()) {
        tracing::debug!(%error, "cannot write to a chat log");
    }
}

/// A channel name as part of a file name. Names like `/mentions` lose their slash.
fn file_part(name: &str) -> String {
    name.trim_start_matches('/').replace(['/', '\\'], "_")
}

/// `<Platform>/<Channels/name | Whispers | …>`.
fn sub_directory(channel: &str, platform: &str) -> PathBuf {
    let mut letters = platform.chars();
    let platform: String = letters.next().map_or_else(String::new, |first| {
        first
            .to_uppercase()
            .chain(letters.flat_map(char::to_lowercase))
            .collect()
    });
    let directory = PathBuf::from(platform);
    let special = [
        ("/whispers", "Whispers"),
        ("/mentions", "Mentions"),
        ("/live", "Live"),
        ("/automod", "AutoMod"),
    ];
    match special
        .iter()
        .find(|(prefix, _)| channel.starts_with(prefix))
    {
        Some((_, name)) => directory.join(name),
        None => directory.join("Channels").join(file_part(channel)),
    }
}

/// Opens `<base>/<directory>/<channel>-<suffix>.log` for appending and writes the start line.
fn open_log(base: &Path, directory: &Path, channel: &str, suffix: &str) -> Option<File> {
    let directory = base.join(directory);
    if let Err(error) = fs::create_dir_all(&directory) {
        tracing::debug!(%error, "cannot create the logging directory");
        return None;
    }
    let path = directory.join(format!("{}-{}.log", file_part(channel), file_part(suffix)));
    match OpenOptions::new().create(true).append(true).open(&path) {
        Ok(mut file) => {
            append(&mut file, &marker("Start", &Zoned::now()));
            Some(file)
        }
        Err(error) => {
            tracing::debug!(%error, path = %path.display(), "cannot open a chat log");
            None
        }
    }
}

/// The open files of one channel (`LoggingChannel`).
struct LoggingChannel {
    name: String,
    directory: PathBuf,
    base: PathBuf,
    date: String,
    file: Option<File>,
    stream_id: String,
    stream_file: Option<File>,
}

impl LoggingChannel {
    fn new(name: &str, platform: &str, base: &Path) -> Self {
        let mut channel = Self {
            name: name.to_owned(),
            directory: sub_directory(name, platform),
            base: base.to_path_buf(),
            date: date_of(&Zoned::now()),
            file: None,
            stream_id: String::new(),
            stream_file: None,
        };
        channel.reopen();
        channel
    }

    fn reopen(&mut self) {
        self.file = open_log(&self.base, &self.directory, &self.name, &self.date);
    }

    fn add<Img, Set>(
        &mut self,
        message: &Message<Img, Set>,
        stream_id: &str,
        settings: &LogSettings,
    ) {
        let time = Some(message.timestamp_ms)
            .filter(|&ms| settings.use_message_timestamps && ms != 0)
            .and_then(|ms| Timestamp::from_millisecond(ms).ok())
            .map_or_else(Zoned::now, |at| at.to_zoned(TimeZone::system()));
        let date = date_of(&time);
        if date != self.date {
            self.date = date;
            self.reopen();
        }
        let line = format_line(&self.name, message, &time, settings);
        if let Some(file) = &mut self.file {
            append(file, &line);
        }
        if stream_id.is_empty() || !settings.separate_stream_logs {
            return;
        }
        if self.stream_id != stream_id {
            self.stream_id = stream_id.to_owned();
            self.stream_file = open_log(&self.base, &self.directory, &self.name, stream_id);
        }
        if let Some(file) = &mut self.stream_file {
            append(file, &line);
        }
    }
}

impl Drop for LoggingChannel {
    fn drop(&mut self) {
        if let Some(file) = &mut self.file {
            append(file, &marker("Stop", &Zoned::now()));
        }
    }
}

/// One line of a log, newline included.
fn format_line<Img, Set>(
    channel: &str,
    message: &Message<Img, Set>,
    time: &Zoned,
    settings: &LogSettings,
) -> String {
    let mut line = String::new();
    if channel.starts_with("/mentions") || channel.starts_with("/automod") {
        line.push('#');
        line.push_str(&message.channel_name);
        line.push(' ');
    }
    if settings.timestamp_format != "Disable" {
        let of_day = TimeOfDay {
            hour: time.hour().unsigned_abs(),
            minute: time.minute().unsigned_abs(),
            second: time.second().unsigned_abs(),
        };
        line.push('[');
        line.push_str(&format_time(of_day, &settings.timestamp_format));
        line.push_str("] ");
    }
    let mut text = if message.login_name.is_empty() {
        message.message_text.clone()
    } else if message.localized_name.is_empty() {
        format!("{}: {}", message.login_name, message.message_text)
    } else {
        format!(
            "{} {}: {}",
            message.localized_name, message.login_name, message.message_text
        )
    };
    if message.flags.contains(MessageFlags::REPLY_MESSAGE)
        && settings.strip_reply_mention
        && !settings.hide_reply_context
    {
        let parent = message.reply_parent.as_ref().or_else(|| {
            message
                .reply_thread
                .as_ref()
                .and_then(|thread| thread.root())
        });
        if let (Some(colon), Some(parent)) = (text.find(':'), parent) {
            text.insert_str(colon + 1, &format!(" @{}", parent.login_name));
        }
    }
    line.push_str(&text);
    line.push('\n');
    line
}

struct State {
    settings: LogSettings,
    /// Keyed by platform and channel.
    channels: HashMap<(String, String), LoggingChannel>,
}

/// All chat logs (`Logging`). Give it to a channel with `Channel::with_logger`.
pub struct ChatLogs {
    state: Mutex<State>,
}

impl std::fmt::Debug for ChatLogs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChatLogs").finish_non_exhaustive()
    }
}

impl ChatLogs {
    /// No file is opened until a message is logged.
    #[must_use]
    pub fn new(settings: LogSettings) -> Self {
        Self {
            state: Mutex::new(State {
                settings,
                channels: HashMap::new(),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Applies changed settings. A new directory reopens the open logs there.
    pub fn set_settings(&self, settings: LogSettings) {
        let mut state = self.state();
        if state.settings.directory != settings.directory {
            for channel in state.channels.values_mut() {
                channel.base.clone_from(&settings.directory);
                channel.reopen();
                channel.stream_id.clear();
                channel.stream_file = None;
            }
        }
        state.settings = settings;
    }
}

impl<Img, Set> ChatLogger<Img, Set> for ChatLogs {
    fn add_message(
        &self,
        channel_name: &str,
        message: &Arc<Message<Img, Set>>,
        platform: &str,
        stream_id: &str,
    ) {
        if platform.is_empty() {
            return;
        }
        let mut state = self.state();
        let State { settings, channels } = &mut *state;
        if !settings.enabled || (settings.only_listed && !settings.listed.contains(channel_name)) {
            return;
        }
        channels
            .entry((platform.to_owned(), channel_name.to_owned()))
            .or_insert_with(|| LoggingChannel::new(channel_name, platform, &settings.directory))
            .add(message, stream_id, settings);
    }

    fn close_channel(&self, channel_name: &str, platform: &str) {
        self.state()
            .channels
            .remove(&(platform.to_owned(), channel_name.to_owned()));
    }
}
