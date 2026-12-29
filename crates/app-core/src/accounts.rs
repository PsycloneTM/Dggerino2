// SPDX-License-Identifier: MIT
//! Storage of the destiny.gg accounts below `/dggAccounts` and the Twitch ones below `/accounts`.
//!
//! What `to_settings` gives only has what the managers understand, so it is merged into the
//! document: incomplete entries and unknown keys stay.

use dgg::{AccountManager, DggAccountData};
use serde_json::Value;

use crate::settings::{SettingsError, SettingsStore};

const ROOT: &str = "/dggAccounts";

/// Reads the accounts.
#[must_use]
pub fn load(settings: &SettingsStore) -> AccountManager {
    AccountManager::load(&settings.value(ROOT).unwrap_or(Value::Null))
}

/// Writes the accounts into `settings` (call [`SettingsStore::save`] afterwards).
///
/// # Errors
/// If `/dggAccounts` or an entry in it is not an object.
pub fn store(settings: &SettingsStore, manager: &AccountManager) -> Result<(), SettingsError> {
    let is_account = |_: &str, entry: &Value| DggAccountData::from_settings(entry).is_some();
    merge(settings, ROOT, manager.to_settings(), is_account)
}

/// Writes `wanted` below `root`. Removes entries that are gone, if they were accounts that we
/// could read. The others are not ours to delete.
fn merge(
    settings: &SettingsStore,
    root: &str,
    wanted: Value,
    is_account: impl Fn(&str, &Value) -> bool,
) -> Result<(), SettingsError> {
    let Value::Object(wanted) = wanted else {
        return Ok(());
    };
    if let Some(Value::Object(existing)) = settings.value(root) {
        for (key, entry) in existing {
            if !wanted.contains_key(&key) && is_account(&key, &entry) {
                settings.remove(&format!("{root}/{key}"))?;
            }
        }
    }
    for (key, value) in wanted {
        match value {
            Value::Object(fields) => {
                for (field, value) in fields {
                    settings.set_value(&format!("{root}/{key}/{field}"), value)?;
                }
            }
            value => settings.set_value(&format!("{root}/{key}"), value)?,
        }
    }
    Ok(())
}

/// The Twitch accounts, below `/accounts`.
pub mod twitch {
    use serde_json::{Value, json};
    use twitch_chat::accounts::AccountManager;

    use crate::settings::{SettingsError, SettingsStore};

    const ROOT: &str = "/accounts";

    /// Reads the accounts.
    #[must_use]
    pub fn load(settings: &SettingsStore) -> AccountManager {
        AccountManager::load(&settings.value(ROOT).unwrap_or(Value::Null))
    }

    /// Writes the accounts into `settings` (call [`SettingsStore::save`] afterwards).
    ///
    /// # Errors
    /// If `/accounts` or an entry in it is not an object.
    pub fn store(settings: &SettingsStore, manager: &AccountManager) -> Result<(), SettingsError> {
        let is_account = |key: &str, entry: &Value| {
            let alone = AccountManager::load(&json!({ key: entry }));
            !alone.accounts().is_empty()
        };
        super::merge(settings, ROOT, manager.to_settings(), is_account)
    }
}
