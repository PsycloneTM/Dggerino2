// SPDX-License-Identifier: MIT
//! `settings.json`, following ADR-003: the whole document is kept, so keys this client doesn't
//! know survive; saving is atomic and keeps nine backups.
//!
//! Older files are upgraded by [`SettingsStore::upgrade`] (WP-308).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use crate::migrations;

/// How many `settings.json.bkp-<n>` files are kept.
pub const BACKUP_SLOTS: u32 = 9;

/// Why settings couldn't be loaded or changed.
#[derive(Debug)]
pub enum SettingsError {
    /// Reading or writing failed.
    Io(io::Error),
    /// The file isn't a JSON object. It is left untouched; see [`SettingsStore::backups`].
    Invalid(String),
    /// A value on the way to this path isn't an object, so writing would destroy it.
    Blocked(String),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => write!(f, "settings I/O error: {e}"),
            Self::Invalid(why) => write!(f, "settings file is invalid: {why}"),
            Self::Blocked(path) => write!(f, "cannot set {path}: a parent is not an object"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<io::Error> for SettingsError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// A typed setting: a path like `/x-dggerino/no-http2` and the value used when it is absent or
/// of the wrong type.
#[derive(Debug, Clone, Copy)]
pub struct Setting<T> {
    /// JSON pointer into the document.
    pub path: &'static str,
    /// The default.
    pub default: T,
}

/// `/x-dggerino/no-http2`.
pub const NO_HTTP2: Setting<bool> = Setting {
    path: "/x-dggerino/no-http2",
    default: false,
};

type Listener = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct Listeners {
    next_id: u64,
    entries: Vec<(u64, String, Listener)>,
}

/// Keeps a listener registered; dropping it unsubscribes.
#[must_use = "the listener is removed when this is dropped"]
pub struct Subscription {
    id: u64,
    listeners: Weak<Mutex<Listeners>>,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(listeners) = self.listeners.upgrade() {
            lock(&listeners).entries.retain(|(id, ..)| *id != self.id);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether one path contains the other.
fn related(a: &str, b: &str) -> bool {
    let within = |a: &str, b: &str| {
        a.strip_prefix(b)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    };
    within(a, b) || within(b, a)
}

fn parse(text: &[u8]) -> Result<Value, SettingsError> {
    match serde_json::from_slice::<Value>(text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        Ok(_) => Err(SettingsError::Invalid(
            "the root is not an object".to_owned(),
        )),
        // serde_json reports the position, never the contents (which hold login keys)
        Err(e) => Err(SettingsError::Invalid(e.to_string())),
    }
}

/// Where writing to `path` should go: the end of its symlink chain, whether or not that file
/// exists yet. Renaming onto the result leaves the links in place.
fn link_target(path: &Path) -> io::Result<PathBuf> {
    let mut target = path.to_path_buf();
    for _ in 0..40 {
        match fs::read_link(&target) {
            // `join` keeps an absolute destination as it is
            Ok(next) => target = target.parent().unwrap_or_else(|| Path::new("")).join(next),
            // not a link, or nothing there
            Err(_) => return Ok(target),
        }
    }
    Err(io::Error::other("too many symbolic links"))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Replaces `path` atomically, keeping [`BACKUP_SLOTS`] backups of what was there.
pub(crate) fn replace_with_backups(path: &Path, contents: &[u8]) -> io::Result<()> {
    // write through a symlink instead of replacing it
    let file = link_target(path)?;
    let temporary = with_suffix(&file, ".tmp");
    write_private(&temporary, contents)?;
    if file.exists() {
        for n in (1..BACKUP_SLOTS).rev() {
            let from = with_suffix(path, &format!(".bkp-{n}"));
            if from.exists() {
                fs::rename(from, with_suffix(path, &format!(".bkp-{}", n + 1)))?;
            }
        }
        // a copy, so the file never goes missing
        write_private(&with_suffix(path, ".bkp-1"), &fs::read(&file)?)?;
    }
    fs::rename(&temporary, &file)
}

/// Writes a new file holding login keys. On Unix only the user can read it (mode 0600); on
/// Windows it inherits the directory's ACL, which is not changed or checked here.
fn write_private(path: &Path, contents: &[u8]) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file: File = options.open(path)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// The settings document and its file. Share it with [`Arc`].
pub struct SettingsStore {
    file: PathBuf,
    state: Mutex<State>,
    listeners: Arc<Mutex<Listeners>>,
}

struct State {
    root: Value,
    dirty: bool,
}

impl std::fmt::Debug for SettingsStore {
    // the document holds secrets
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsStore")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl SettingsStore {
    /// Loads `file`. A missing file gives empty settings.
    ///
    /// # Errors
    /// If the file can't be read or isn't a JSON object. It is never overwritten in that case,
    /// because there is no store to save.
    pub fn load(file: &Path) -> Result<Self, SettingsError> {
        let root = match fs::read(file) {
            Ok(text) => parse(&text)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Value::Object(Map::new()),
            Err(e) => return Err(e.into()),
        };
        Ok(Self {
            file: file.to_path_buf(),
            state: Mutex::new(State { root, dirty: false }),
            listeners: Arc::default(),
        })
    }

    /// Empty settings that [`Self::save`] writes to `file`, whatever is there now. The file
    /// isn't read.
    #[must_use]
    pub fn empty(file: &Path) -> Self {
        Self {
            file: file.to_path_buf(),
            state: Mutex::new(State {
                root: Value::Object(Map::new()),
                dirty: false,
            }),
            listeners: Arc::default(),
        }
    }

    /// Gives up on a `file` that can't be loaded, so that empty settings can be saved in its
    /// place. It is kept as `<file>.damaged` and the backups stay. A missing file is fine.
    ///
    /// # Errors
    /// If a file operation fails; `file` is then still there.
    pub fn discard(file: &Path) -> io::Result<()> {
        // a symlink stays, only what it points to goes
        let target = link_target(file)?;
        if !target.exists() {
            return Ok(());
        }
        write_private(&with_suffix(file, ".damaged"), &fs::read(&target)?)?;
        fs::remove_file(&target)
    }

    /// The backups of `file` that exist, newest first, each with whether it can be loaded.
    #[must_use]
    pub fn backups(file: &Path) -> Vec<(PathBuf, bool)> {
        (1..=BACKUP_SLOTS)
            .map(|n| with_suffix(file, &format!(".bkp-{n}")))
            .filter(|path| path.exists())
            .map(|path| {
                let ok = fs::read(&path).is_ok_and(|text| parse(&text).is_ok());
                (path, ok)
            })
            .collect()
    }

    /// Replaces `file` with `backup`. The replaced file is kept as `<file>.damaged`.
    ///
    /// # Errors
    /// If the backup isn't loadable or a file operation fails.
    pub fn restore(file: &Path, backup: &Path) -> Result<(), SettingsError> {
        let contents = fs::read(backup)?;
        parse(&contents)?;
        // write through a symlink instead of replacing it, as `save` does; the side files
        // stay next to the link
        let target = link_target(file)?;
        if file.exists() {
            write_private(&with_suffix(file, ".damaged"), &fs::read(file)?)?;
        }
        let temporary = with_suffix(&target, ".tmp");
        write_private(&temporary, &contents)?;
        // replaces an existing file, on Windows too
        fs::rename(&temporary, &target)?;
        Ok(())
    }

    /// Runs the migrations and the clean-up of the C++ start-up (see [`migrations`]). Returns
    /// whether anything changed; [`Self::save`] then writes it, keeping the old file as a
    /// backup. Call it before subscribing: listeners are not told.
    pub fn upgrade(&self) -> bool {
        let mut state = lock(&self.state);
        let mut root = state.root.clone();
        migrations::migrate(&mut root, |_, _| migrations::random_id());
        migrations::clean_up(&mut root);
        migrations::rename_unlisted_emotes(&mut root);
        let changed = root != state.root;
        if changed {
            state.root = root;
            state.dirty = true;
        }
        changed
    }

    /// The file these settings are kept in.
    #[must_use]
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// The raw value at `path`.
    #[must_use]
    pub fn value(&self, path: &str) -> Option<Value> {
        lock(&self.state).root.pointer(path).cloned()
    }

    /// The value of `setting`. A value of the wrong type reads as the default and stays in the
    /// file.
    #[must_use]
    pub fn get<T: DeserializeOwned + Clone>(&self, setting: &Setting<T>) -> T {
        self.value(setting.path)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_else(|| setting.default.clone())
    }

    /// Sets `setting`.
    ///
    /// # Errors
    /// See [`Self::set_value`].
    pub fn set<T: Serialize>(&self, setting: &Setting<T>, value: &T) -> Result<(), SettingsError> {
        let value =
            serde_json::to_value(value).map_err(|e| SettingsError::Invalid(e.to_string()))?;
        self.set_value(setting.path, value)
    }

    /// Sets the value at `path`, creating objects on the way, and tells the listeners if it
    /// changed. `path` is a JSON pointer, so `~1` stands for `/` and `~0` for `~` in a key.
    ///
    /// # Errors
    /// If something on the way is not an object.
    pub fn set_value(&self, path: &str, value: Value) -> Result<(), SettingsError> {
        self.change(path, |parent, key| {
            if parent.get(key) == Some(&value) {
                return false;
            }
            parent.insert(key.to_owned(), value);
            true
        })
    }

    /// Removes the value at `path`.
    ///
    /// # Errors
    /// See [`Self::set_value`].
    pub fn remove(&self, path: &str) -> Result<(), SettingsError> {
        if self.value(path).is_none() {
            return Ok(());
        }
        self.change(path, |parent, key| parent.remove(key).is_some())
    }

    fn change(
        &self,
        path: &str,
        edit: impl FnOnce(&mut Map<String, Value>, &str) -> bool,
    ) -> Result<(), SettingsError> {
        let blocked = || SettingsError::Blocked(path.to_owned());
        // the same decoding as `Value::pointer`
        let mut parents: Vec<String> = path
            .strip_prefix('/')
            .ok_or_else(blocked)?
            .split('/')
            .map(|part| part.replace("~1", "/").replace("~0", "~"))
            .collect();
        let key = parents.pop().ok_or_else(blocked)?;
        {
            let mut state = lock(&self.state);
            let mut node = &mut state.root;
            for part in parents {
                node = node
                    .as_object_mut()
                    .ok_or_else(blocked)?
                    .entry(part)
                    .or_insert_with(|| Value::Object(Map::new()));
            }
            if !edit(node.as_object_mut().ok_or_else(blocked)?, &key) {
                return Ok(());
            }
            state.dirty = true;
        }
        // outside the locks, so a listener may read or write settings
        let interested: Vec<Listener> = lock(&self.listeners)
            .entries
            .iter()
            .filter(|(_, watched, _)| related(watched, path))
            .map(|(.., listener)| Arc::clone(listener))
            .collect();
        for listener in interested {
            listener();
        }
        Ok(())
    }

    /// Calls `listener` whenever something at, above or below `path` changes.
    pub fn subscribe(
        &self,
        path: &str,
        listener: impl Fn() + Send + Sync + 'static,
    ) -> Subscription {
        let mut listeners = lock(&self.listeners);
        listeners.next_id += 1;
        let id = listeners.next_id;
        listeners
            .entries
            .push((id, path.to_owned(), Arc::new(listener)));
        Subscription {
            id,
            listeners: Arc::downgrade(&self.listeners),
        }
    }

    /// Writes the file if anything changed since loading or the last save. Returns whether it
    /// wrote. Does not run at drop: call it.
    ///
    /// # Errors
    /// If writing fails; the old file is then still in place.
    pub fn save(&self) -> Result<bool, SettingsError> {
        // held while writing, so concurrent saves can't interleave
        let mut state = lock(&self.state);
        if !state.dirty {
            return Ok(false);
        }
        let contents = serde_json::to_vec_pretty(&state.root)
            .map_err(|e| SettingsError::Invalid(e.to_string()))?;
        replace_with_backups(&self.file, &contents)?;
        state.dirty = false;
        Ok(true)
    }
}
