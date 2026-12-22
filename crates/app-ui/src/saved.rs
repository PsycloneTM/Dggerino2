// SPDX-License-Identifier: MIT
//! The few things the window itself remembers in `settings.json`.

use std::path::Path;

use app_core::SettingsStore;
use serde_json::Value;

use crate::appearance::Saved;

/// The id of the dismissed pinned message, where the C++ keeps it.
const DISMISSED_PIN: &str = "/dgg/dismissedPin";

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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
