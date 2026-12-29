// SPDX-License-Identifier: MIT
//! The few things the window itself remembers in `settings.json`.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard};

use app_core::{SettingsStore, accounts};
use chat_rules::{
    commands::{Command, UserCommands},
    filters::{FilterRecord, SavedFilter},
    highlights::{BlacklistedSender, Highlights, SavedHighlight},
    ignores::{IgnorePhrase, is_blocked},
    keymap::Keymap,
    muted::MutedChannels,
    nicknames::Nickname,
};
use dgg::AccountManager;
use serde_json::Value;
use twitch_chat::accounts::AccountManager as TwitchAccounts;

use crate::appearance::Saved;

/// The id of the dismissed pinned message, where the C++ keeps it.
const DISMISSED_PIN: &str = "/dgg/dismissedPin";

/// Where the C++ keeps the nicknames, the highlights and who never highlights.
pub(crate) const NICKNAMES: &str = "/nicknames";
const HIGHLIGHTS: &str = "/highlighting/highlights2";
pub(crate) const BLACKLIST: &str = "/highlighting/blacklist";
const IGNORES: &str = "/ignore/phrases";
const MUTED: &str = "/pings/muted";
pub(crate) const FILTERS: &str = "/filtering/filters";
pub(crate) const EXCLUDE_OWN: &str = "/filtering/excludeUserMessages";
pub(crate) const ALWAYS_PLAY_SOUND: &str = "/highlighting/alwaysPlaySound";
pub(crate) const LONG_ALERTS: &str = "/highlighting/alerts";
const STREAMER_MODE: &str = "/streamerMode/enabled";
const MUTE_MENTIONS: &str = "/streamerMode/muteMentions";
const KEEP_SOUND_OPEN: &str = "/sound/miniaudio/keepEngineAlive";

/// When streamer mode is on (`StreamerModeSetting`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StreamerMode {
    #[default]
    Off,
    On,
    /// While broadcasting software runs: the C++ default.
    Detect,
}

impl StreamerMode {
    /// The C++ saves the choice as a number.
    fn from_number(number: u64) -> Self {
        match number {
            0 => Self::Off,
            1 => Self::On,
            _ => Self::Detect,
        }
    }
}

/// The saved rules for chat messages.
#[derive(Debug, Default)]
pub(crate) struct Rules {
    /// The user's own commands, from `commands.json`.
    pub commands: RwLock<UserCommands>,
    /// `/hotkeys`, with the defaults the file has not seen.
    pub hotkeys: RwLock<Keymap>,
    /// In order: the first that applies wins.
    /// Behind a lock: the settings window changes them while the chat thread reads them.
    pub nicknames: RwLock<Vec<Nickname>>,
    /// In order: it decides which colour and sound win.
    pub highlights: RwLock<Vec<SavedHighlight>>,
    pub blacklist: RwLock<Vec<BlacklistedSender>>,
    pub ignores: RwLock<Vec<IgnorePhrase>>,
    /// The saved filters, which splits pick from.
    filters: RwLock<Vec<FilterRecord>>,
    /// Filters never hide the user's own messages.
    exclude_own: AtomicBool,
    /// Counts the changes to the highlights and the blacklist.
    revision: AtomicU64,
    /// The channels that make no sound and don't flash.
    pub muted: MutedChannels,
    /// Play highlight sounds while the application has the focus too.
    always_play_sound: AtomicBool,
    /// The window asks for attention until it gets the focus.
    long_alerts: AtomicBool,
    /// Don't close the audio device between sounds.
    pub keep_sound_open: bool,
    /// The number of a [`StreamerMode`].
    streamer_mode: AtomicU8,
    /// Streamer mode silences highlights.
    mute_mentions: AtomicBool,
}

/// The entries of a list that can be read.
macro_rules! entries {
    ($list:expr) => {
        $list
            .iter()
            .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
            .collect()
    };
}

/// The filters in a saved list, parsed.
fn filter_records(list: &[Value]) -> Vec<FilterRecord> {
    let saved: Vec<SavedFilter> = entries!(list);
    saved.into_iter().map(FilterRecord::from).collect()
}

fn replace<T>(lock: &RwLock<T>, value: T) {
    *lock.write().unwrap_or_else(PoisonError::into_inner) = value;
}

impl Rules {
    pub(crate) fn hotkeys(&self) -> RwLockReadGuard<'_, Keymap> {
        self.hotkeys.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn filters(&self) -> RwLockReadGuard<'_, Vec<FilterRecord>> {
        self.filters.read().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn excludes_own(&self) -> bool {
        self.exclude_own.load(Ordering::Acquire)
    }

    pub(crate) fn set_excludes_own(&self, on: bool) {
        self.exclude_own.store(on, Ordering::Release);
    }

    pub(crate) fn always_plays_sound(&self) -> bool {
        self.always_play_sound.load(Ordering::Acquire)
    }

    pub(crate) fn long_alerts(&self) -> bool {
        self.long_alerts.load(Ordering::Acquire)
    }

    /// Takes the value of [`ALWAYS_PLAY_SOUND`] or [`LONG_ALERTS`].
    pub(crate) fn set_alert_option(&self, path: &str, on: bool) {
        match path {
            ALWAYS_PLAY_SOUND => self.always_play_sound.store(on, Ordering::Release),
            LONG_ALERTS => self.long_alerts.store(on, Ordering::Release),
            _ => {}
        }
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub(crate) fn highlighter(&self, username: Option<&str>) -> Highlights {
        let saved = self.highlights.read();
        let blacklist = self.blacklist.read();
        Highlights::new(
            username,
            &saved.unwrap_or_else(PoisonError::into_inner),
            blacklist.unwrap_or_else(PoisonError::into_inner).clone(),
        )
    }

    /// Whether an ignored phrase hides a user's message. Notices have no sender.
    pub(crate) fn blocks(&self, sender: &str, text: &str) -> bool {
        let ignores = self.ignores.read();
        !sender.is_empty() && is_blocked(&ignores.unwrap_or_else(PoisonError::into_inner), text)
    }

    /// Puts an edited list in use. Lists that nothing reads yet are left alone.
    pub(crate) fn set_list(&self, path: &str, list: &[Value]) {
        match path {
            NICKNAMES => replace(&self.nicknames, entries!(list)),
            HIGHLIGHTS => replace(&self.highlights, entries!(list)),
            BLACKLIST => replace(&self.blacklist, entries!(list)),
            IGNORES => replace(&self.ignores, entries!(list)),
            FILTERS => replace(&self.filters, filter_records(list)),
            _ => return,
        }
        self.revision.fetch_add(1, Ordering::AcqRel);
    }

    /// Puts the commands in use and returns what to save: every entry, also those that can't
    /// be read, with the names and texts trimmed as they run.
    pub(crate) fn set_commands(&self, list: &[Value]) -> Value {
        replace(&self.commands, UserCommands::new(entries!(list)));
        let mut stored = list.to_vec();
        for entry in stored.iter_mut().filter_map(Value::as_object_mut) {
            for key in ["name", "func"] {
                if let Some(Value::String(text)) = entry.get_mut(key) {
                    *text = text.trim().to_owned();
                }
            }
        }
        Value::Array(stored)
    }

    pub(crate) fn set_hotkeys(&self, saved: &Value) {
        let keymap = Keymap::load(Some(saved), cfg!(target_os = "macos"));
        replace(&self.hotkeys, keymap);
    }

    /// Whether streamer mode is on now.
    pub(crate) fn is_streaming(&self) -> bool {
        match StreamerMode::from_number(u64::from(self.streamer_mode.load(Ordering::Relaxed))) {
            StreamerMode::Off => false,
            StreamerMode::On => true,
            StreamerMode::Detect => platform::streaming::is_broadcasting(),
        }
    }

    /// Whether highlights are to stay silent because of streamer mode.
    pub(crate) fn mutes_for_streaming(&self) -> bool {
        self.mute_mentions.load(Ordering::Relaxed) && self.is_streaming()
    }

    /// Takes the streamer mode settings as changed on the General page.
    pub(crate) fn set_streaming(&self, mode: u64, mute_mentions: bool) {
        // only 0, 1 and 2 are saved; anything else detects
        let mode = u8::try_from(mode).unwrap_or(2);
        self.streamer_mode.store(mode, Ordering::Relaxed);
        self.mute_mentions.store(mute_mentions, Ordering::Relaxed);
    }
}

/// The rules in the settings. An entry that can't be read is left out.
pub(crate) fn rules(saved: &Saved) -> Rules {
    let list = |path: &str| match saved.settings.value(path) {
        Some(Value::Array(entries)) => entries,
        _ => Vec::new(),
    };
    let flag = |path: &str| saved.settings.value(path) == Some(Value::Bool(true));
    Rules {
        commands: RwLock::new(commands(saved)),
        hotkeys: RwLock::new(Keymap::load(
            saved.settings.value("/hotkeys").as_ref(),
            cfg!(target_os = "macos"),
        )),
        nicknames: RwLock::new(
            list(NICKNAMES)
                .into_iter()
                .filter_map(|entry| serde_json::from_value(entry).ok())
                .collect(),
        ),
        highlights: RwLock::new(entries!(list(HIGHLIGHTS))),
        blacklist: RwLock::new(entries!(list(BLACKLIST))),
        ignores: RwLock::new(entries!(list(IGNORES))),
        filters: RwLock::new(filter_records(&list(FILTERS))),
        exclude_own: AtomicBool::new(flag(EXCLUDE_OWN)),
        revision: AtomicU64::new(0),
        muted: MutedChannels::new(
            list(MUTED)
                .into_iter()
                .filter_map(|entry| serde_json::from_value(entry).ok())
                .collect(),
        ),
        always_play_sound: AtomicBool::new(flag(ALWAYS_PLAY_SOUND)),
        long_alerts: AtomicBool::new(flag(LONG_ALERTS)),
        keep_sound_open: flag(KEEP_SOUND_OPEN),
        streamer_mode: AtomicU8::new(
            saved
                .settings
                .value(STREAMER_MODE)
                .and_then(|v| v.as_u64())
                .and_then(|mode| u8::try_from(mode).ok())
                .unwrap_or(2),
        ),
        // on unless turned off
        mute_mentions: AtomicBool::new(
            saved.settings.value(MUTE_MENTIONS) != Some(Value::Bool(false)),
        ),
    }
}

/// What `commands.json`, beside `settings_file`, holds. Empty if it can't be read.
pub(crate) fn command_entries(settings_file: &Path) -> Vec<Value> {
    let file = settings_file.with_file_name("commands.json");
    match SettingsStore::load(&file) {
        Ok(store) => match store.value("/commands") {
            Some(Value::Array(entries)) => entries,
            _ => Vec::new(),
        },
        Err(error) => {
            tracing::warn!(%error, "could not read the commands");
            Vec::new()
        }
    }
}

/// The commands that run. An entry that can't be read is left out.
fn commands(saved: &Saved) -> UserCommands {
    UserCommands::new(
        command_entries(saved.settings.file())
            .into_iter()
            .filter_map(|entry| serde_json::from_value::<Command>(entry).ok())
            .collect(),
    )
}

/// The pin that was dismissed earlier; empty if none.
pub(crate) fn dismissed_pin(saved: &Saved) -> String {
    match saved.settings.value(DISMISSED_PIN) {
        Some(Value::String(uuid)) => uuid,
        _ => String::new(),
    }
}

/// Remembers the dismissed pin. The file is read again first, so that what was changed in it
/// since the start is kept.
pub(crate) fn save_dismissed_pin(file: &Path, uuid: &str) {
    let result = SettingsStore::load(file).and_then(|settings| {
        settings.set_value(DISMISSED_PIN, Value::from(uuid))?;
        settings.save()
    });
    if let Err(error) = result {
        tracing::warn!(%error, "could not remember the dismissed pin");
    }
}

/// One value of the file, as it is now. `None` if it has none or can't be read.
pub(crate) fn read_value(file: &Path, path: &str) -> Option<Value> {
    match SettingsStore::load(file) {
        Ok(settings) => settings.value(path),
        Err(error) => {
            tracing::warn!(%error, path, "could not read a setting");
            None
        }
    }
}

/// Changes one setting, keeping what else is in the file.
pub(crate) fn save_value(file: &Path, path: &str, value: Value) {
    let result = SettingsStore::load(file).and_then(|settings| {
        settings.set_value(path, value)?;
        settings.save()
    });
    if let Err(error) = result {
        tracing::warn!(%error, path, "could not save a setting");
    }
}

/// Writes the accounts where the C++ keeps them.
pub(crate) fn save_accounts(file: &Path, manager: &AccountManager) {
    let result = SettingsStore::load(file).and_then(|settings| {
        accounts::store(&settings, manager)?;
        settings.save()
    });
    if let Err(error) = result {
        tracing::warn!(%error, "could not save the accounts");
    }
}

/// Saves the Twitch accounts where the C++ keeps them. The file is read again first.
pub(crate) fn save_twitch_accounts(file: &Path, manager: &TwitchAccounts) {
    let result = SettingsStore::load(file).and_then(|settings| {
        let Value::Object(wanted) = manager.to_settings() else {
            return Ok(());
        };
        // entries of accounts that are gone; ones that can't be read are left
        if let Some(Value::Object(existing)) = settings.value("/accounts") {
            for (key, entry) in existing {
                let single = serde_json::json!({ key.clone(): entry });
                let readable = !TwitchAccounts::load(&single).accounts().is_empty();
                if !wanted.contains_key(&key) && readable {
                    settings.remove(&format!("/accounts/{key}"))?;
                }
            }
        }
        for (key, value) in wanted {
            match value {
                Value::Object(fields) => {
                    for (field, value) in fields {
                        settings.set_value(&format!("/accounts/{key}/{field}"), value)?;
                    }
                }
                value => settings.set_value(&format!("/accounts/{key}"), value)?,
            }
        }
        settings.save().map(drop)
    });
    if let Err(error) = result {
        tracing::warn!(%error, "could not save the Twitch accounts");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_rules::nicknames::nickname_for;
    use serde_json::json;

    #[test]
    fn rules_are_read_and_bad_entries_left_out() {
        let dir = std::env::temp_dir().join(format!("dggerino-rules-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(
            &file,
            r#"{"nicknames":[5,{"name":"Alice","replace":"Al","isRegex":false,"isCaseSensitive":false}],
                "highlighting":{"highlights2":[{"id":"yourusername","enabled":false}]}}"#,
        )
        .unwrap();
        let settings = SettingsStore::load(&file).unwrap();
        let saved = Saved::new(settings, file, dir.join("themes"), false);
        let rules = rules(&saved);
        let nicknames = rules.nicknames.read().unwrap();
        assert_eq!(nicknames.len(), 1);
        assert_eq!(nickname_for(&nicknames, "alice").as_deref(), Some("Al"));
        assert_eq!(rules.highlights.read().unwrap()[0].enabled, Some(false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_commands_keeps_unread_entries_and_keys() {
        let list = [
            serde_json::json!(5),
            serde_json::json!({"name": " /hi ", "func": " hello ", "extra": 1}),
        ];
        let rules = Rules::default();
        let stored = rules.set_commands(&list);
        assert_eq!(
            stored,
            serde_json::json!([5, {"name": "/hi", "func": "hello", "extra": 1}])
        );
        assert_eq!(rules.commands.read().unwrap().list().len(), 1);
    }

    #[test]
    fn commands_are_read_from_their_own_file() {
        let dir = std::env::temp_dir().join(format!("dggerino-commands-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(
            dir.join("commands.json"),
            r#"{"commands":[5,{"name":"/hi","func":"hello {1}"}]}"#,
        )
        .unwrap();
        let settings = SettingsStore::load(&file).unwrap();
        let saved = Saved::new(settings, file, dir.join("themes"), false);
        let commands = rules(&saved).commands.into_inner().unwrap();
        assert_eq!(
            commands.run("/hi you", &Default::default()).as_deref(),
            Some("hello you")
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn dismissing_keeps_the_other_settings() {
        let dir = std::env::temp_dir().join(format!("dggerino-pin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        std::fs::write(&file, r#"{"other":1}"#).unwrap();
        save_dismissed_pin(&file, "abc");
        let settings = SettingsStore::load(&file).unwrap();
        assert_eq!(settings.value(DISMISSED_PIN), Some(json!("abc")));
        assert_eq!(settings.value("/other"), Some(json!(1)));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
