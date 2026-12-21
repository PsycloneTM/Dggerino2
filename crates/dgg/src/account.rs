// SPDX-License-Identifier: MIT
//! Destiny.gg accounts. Port of `DggAccount.*` and `DggAccountManager.*`.
//!
//! Persistence is the job of `app-core` (WP-108): this module reads and writes the existing
//! `/dggAccounts` settings object as a [`serde_json::Value`] (ADR-003: same format as the C++
//! client), and tells the caller when something must be saved.

use serde_json::{Map, Value};

/// What is persisted for a destiny.gg account.
///
/// `login_key` is the key created under "Dgg App Connections" on
/// <https://www.destiny.gg/profile/developer>. It is stored in plain text in the settings file,
/// like the Twitch and Kick tokens. It authenticates the chat socket (as the `authtoken` cookie)
/// and nothing else: it is never sent to a site URL. Never log it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct DggAccountData {
    /// The name as the site spells it (`Destiny`). The account compares and keys it in lower case,
    /// and shows it as it is.
    pub username: String,
    /// The site's id of the user.
    pub user_id: u64,
    /// The login key.
    pub login_key: String,
}

impl std::fmt::Debug for DggAccountData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggAccountData")
            .field("username", &self.username)
            .field("user_id", &self.user_id)
            .field("login_key", &"<redacted>")
            .finish()
    }
}

impl DggAccountData {
    /// Reads one `/dggAccounts/<key>` settings entry. `None` if it lacks a name, an id or a key.
    #[must_use]
    pub fn from_settings(entry: &Value) -> Option<Self> {
        let username = entry
            .get("username")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let user_id = entry.get("userID").and_then(Value::as_u64).unwrap_or(0);
        let login_key = entry
            .get("loginKey")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        if username.is_empty() || user_id == 0 || login_key.is_empty() {
            return None;
        }
        Some(Self {
            username: username.to_owned(),
            user_id,
            login_key: login_key.to_owned(),
        })
    }

    /// The settings entry (`username`, `userID`, `loginKey`).
    #[must_use]
    pub fn to_settings(&self) -> Value {
        let mut map = Map::new();
        // as spelled; the account makes the lower case key of it
        map.insert("username".to_owned(), Value::from(self.username.clone()));
        map.insert("userID".to_owned(), Value::from(self.user_id));
        map.insert("loginKey".to_owned(), Value::from(self.login_key.clone()));
        Value::Object(map)
    }

    /// The key of the entry under `/dggAccounts`.
    #[must_use]
    pub fn settings_key(&self) -> String {
        format!("uid{}", self.user_id)
    }
}

/// What [`DggAccount::update`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountUpdate {
    /// The name, id or key changed: the chat must reconnect for it.
    pub changed: bool,
    /// The stored data differs and should be written.
    pub save: bool,
}

/// A destiny.gg account, or the anonymous (guest) one.
#[derive(Clone, PartialEq, Eq)]
pub struct DggAccount {
    username: String,
    display_name: String,
    user_id: u64,
    login_key: String,
}

impl std::fmt::Debug for DggAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggAccount")
            .field("username", &self.username)
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Display for DggAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.username)
    }
}

impl DggAccount {
    /// The account for `data`.
    #[must_use]
    pub fn new(data: &DggAccountData) -> Self {
        Self {
            username: data.username.to_lowercase(),
            display_name: data.username.trim().to_owned(),
            user_id: data.user_id,
            login_key: data.login_key.clone(),
        }
    }

    /// The guest account.
    #[must_use]
    pub fn anonymous() -> Self {
        Self::new(&DggAccountData::default())
    }

    /// Whether this is the guest account.
    #[must_use]
    pub fn is_anonymous(&self) -> bool {
        self.user_id == 0
    }

    /// Lower case: for comparing and as the key. Show [`Self::display_name`].
    #[must_use]
    pub fn username(&self) -> &str {
        &self.username
    }

    /// The name as the site spells it, for showing. Accounts saved before this was kept only have
    /// the lower case one, until the chat connects and the site tells the spelling (see
    /// [`Self::set_display_name`]).
    #[must_use]
    pub fn display_name(&self) -> &str {
        if self.display_name.is_empty() {
            &self.username
        } else {
            &self.display_name
        }
    }

    /// The site's id of the user (0 for the guest).
    #[must_use]
    pub fn user_id(&self) -> u64 {
        self.user_id
    }

    /// The login key. Never log it.
    #[must_use]
    pub fn login_key(&self) -> &str {
        &self.login_key
    }

    /// The data to persist.
    #[must_use]
    pub fn to_data(&self) -> DggAccountData {
        DggAccountData {
            username: self.display_name().to_owned(),
            user_id: self.user_id,
            login_key: self.login_key.clone(),
        }
    }

    /// Updates the stored data from `data`.
    pub fn update(&mut self, data: &DggAccountData) -> AccountUpdate {
        let mut changed = false;
        let mut save = false;

        if !self.username.eq_ignore_ascii_case(&data.username)
            && self.username != data.username.to_lowercase()
        {
            changed = true;
            self.username = data.username.to_lowercase();
            self.display_name = data.username.trim().to_owned();
        } else if data.username != data.username.to_lowercase()
            && data.username.trim() != self.display_name
        {
            // Only the spelling differs. A name saved in lower case says nothing about it, so
            // only one with capitals is taken. Not a change of the account: the chat is not
            // reconnected for it.
            self.display_name = data.username.trim().to_owned();
            save = true;
        }
        if self.user_id != data.user_id {
            changed = true;
            self.user_id = data.user_id;
        }
        if self.login_key != data.login_key {
            changed = true;
            self.login_key.clone_from(&data.login_key);
        }
        AccountUpdate {
            changed,
            save: save || changed,
        }
    }

    /// Takes the spelling the site uses, if it is the same name in another case. Returns whether it
    /// changed (and should be saved).
    pub fn set_display_name(&mut self, name: &str) -> bool {
        let trimmed = name.trim();
        if self.is_anonymous()
            || trimmed.is_empty()
            || trimmed == self.display_name()
            || trimmed.to_lowercase() != self.username
        {
            return false;
        }
        self.display_name = trimmed.to_owned();
        true
    }
}

/// What [`AccountManager::add`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddResponse {
    /// Already there with the same data.
    AlreadyExists,
    /// Already there; its data changed.
    Updated,
    /// A new account.
    Added,
}

/// The accounts and which one is current.
#[derive(Debug, Clone)]
pub struct AccountManager {
    accounts: Vec<DggAccount>,
    current: String,
    anonymous: DggAccount,
}

impl Default for AccountManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AccountManager {
    /// No accounts: everything is a guest.
    #[must_use]
    pub fn new() -> Self {
        Self {
            accounts: Vec::new(),
            current: String::new(),
            anonymous: DggAccount::anonymous(),
        }
    }

    /// Reads the `/dggAccounts` settings object (`{"current": "name", "uid1": {...}, ...}`).
    /// Entries that are incomplete are skipped.
    #[must_use]
    pub fn load(settings: &Value) -> Self {
        let mut manager = Self::new();
        if let Some(map) = settings.as_object() {
            for (key, entry) in map {
                if key == "current" {
                    continue;
                }
                if let Some(data) = DggAccountData::from_settings(entry) {
                    // Never log data.login_key.
                    manager.add(&data);
                }
            }
        }
        if let Some(current) = settings.get("current").and_then(Value::as_str) {
            manager.set_current(current);
        }
        manager
    }

    /// The settings object to store under `/dggAccounts`.
    #[must_use]
    pub fn to_settings(&self) -> Value {
        let mut map = Map::new();
        map.insert("current".to_owned(), Value::from(self.current.clone()));
        for account in &self.accounts {
            let data = account.to_data();
            map.insert(data.settings_key(), data.to_settings());
        }
        Value::Object(map)
    }

    /// The active account, or the anonymous (guest) account.
    #[must_use]
    pub fn current(&self) -> &DggAccount {
        self.find_by_username(&self.current)
            .unwrap_or(&self.anonymous)
    }

    /// Whether a real account is active.
    #[must_use]
    pub fn is_logged_in(&self) -> bool {
        !self.current().is_anonymous()
    }

    /// The accounts, as they should be shown.
    #[must_use]
    pub fn usernames(&self) -> Vec<String> {
        self.accounts
            .iter()
            .map(|a| a.display_name().to_owned())
            .collect()
    }

    /// All the accounts.
    #[must_use]
    pub fn accounts(&self) -> &[DggAccount] {
        &self.accounts
    }

    /// The account of that name (case-insensitive).
    #[must_use]
    pub fn find_by_username(&self, username: &str) -> Option<&DggAccount> {
        let lower = username.to_lowercase();
        self.accounts.iter().find(|a| a.username() == lower)
    }

    /// Whether there is an account of that name.
    #[must_use]
    pub fn user_exists(&self, username: &str) -> bool {
        self.find_by_username(username).is_some()
    }

    /// Switches to the account (case-insensitive), or to the guest if there is none of that name.
    pub fn set_current(&mut self, username: &str) {
        let lower = username.to_lowercase();
        self.current = if self.accounts.iter().any(|a| a.username() == lower) {
            lower
        } else {
            String::new()
        };
    }

    /// Adds the account, or updates it if it exists.
    pub fn add(&mut self, data: &DggAccountData) -> AddResponse {
        let lower = data.username.to_lowercase();
        if let Some(account) = self.accounts.iter_mut().find(|a| a.username() == lower) {
            return if account.update(data).changed {
                AddResponse::Updated
            } else {
                AddResponse::AlreadyExists
            };
        }
        self.accounts.push(DggAccount::new(data));
        self.accounts.sort_by(|a, b| a.username().cmp(b.username()));
        AddResponse::Added
    }

    /// Adds the account (or updates its key if it exists) and makes it the current account. Called
    /// by the login page after the key has been verified. Returns `None` for incomplete data;
    /// otherwise whether the active account got a new key and the chat must reconnect even though
    /// the current name did not change.
    pub fn add_and_activate(&mut self, data: &DggAccountData) -> Option<bool> {
        if data.username.is_empty() || data.user_id == 0 || data.login_key.trim().is_empty() {
            return None;
        }
        let response = self.add(data);
        let was_current = self.current == data.username.to_lowercase();
        self.set_current(&data.username);
        Some(response == AddResponse::Updated && was_current)
    }

    /// Removes the account; falls back to the guest if it was the current one. Returns whether
    /// there was one.
    pub fn remove(&mut self, username: &str) -> bool {
        let lower = username.to_lowercase();
        let before = self.accounts.len();
        self.accounts.retain(|a| a.username() != lower);
        if self.current == lower {
            self.current.clear();
        }
        self.accounts.len() != before
    }

    /// Applies a display name the site reported for the current account. Returns whether it
    /// changed (and settings should be saved).
    pub fn set_current_display_name(&mut self, name: &str) -> bool {
        let current = self.current.clone();
        self.accounts
            .iter_mut()
            .find(|a| a.username() == current)
            .is_some_and(|a| a.set_display_name(name))
    }
}
