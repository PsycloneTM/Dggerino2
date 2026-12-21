// SPDX-License-Identifier: MIT
//! Storage of the destiny.gg accounts below `/dggAccounts`.
//!
//! [`AccountManager::to_settings`] only has what it understands, so it is merged into the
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
    let Value::Object(wanted) = manager.to_settings() else {
        return Ok(());
    };
    // entries of accounts that are gone; ones we couldn't read are not ours to delete
    if let Some(Value::Object(existing)) = settings.value(ROOT) {
        for (key, entry) in existing {
            if !wanted.contains_key(&key) && DggAccountData::from_settings(&entry).is_some() {
                settings.remove(&format!("{ROOT}/{key}"))?;
            }
        }
    }
    for (key, value) in wanted {
        match value {
            Value::Object(fields) => {
                for (field, value) in fields {
                    settings.set_value(&format!("{ROOT}/{key}/{field}"), value)?;
                }
            }
            value => settings.set_value(&format!("{ROOT}/{key}"), value)?,
        }
    }
    Ok(())
}
