// SPDX-License-Identifier: MIT
//! Settings and account storage against ADR-003.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use app_core::settings::{BACKUP_SLOTS, NO_HTTP2, SettingsError};
use app_core::{Paths, SettingsStore, accounts};
use dgg::DggAccountData;
use serde_json::{Value, json};

/// A fresh directory per test, removed afterwards.
struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "app-core-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn settings(&self, contents: &str) -> PathBuf {
        let file = self.0.join("settings.json");
        std::fs::write(&file, contents).unwrap();
        file
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn read(file: &std::path::Path) -> Value {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

#[test]
fn unknown_keys_survive_and_only_changes_are_written() {
    let dir = Dir::new();
    let original =
        json!({"mystery": [1, {"deep": null}], "x-dggerino": {"other": 18446744073709551615_u64}});
    let file = dir.settings(&original.to_string());
    let store = SettingsStore::load(&file).unwrap();
    assert!(!store.get(&NO_HTTP2));
    assert!(!store.save().unwrap(), "nothing changed");
    store.set(&NO_HTTP2, &true).unwrap();
    assert!(store.save().unwrap());
    let mut expected = original;
    expected["x-dggerino"]["no-http2"] = json!(true);
    assert_eq!(read(&file), expected);
}

#[test]
fn wrong_types_read_as_default_and_are_not_clobbered() {
    let dir = Dir::new();
    let file = dir.settings(r#"{"x-dggerino": "surprise"}"#);
    let store = SettingsStore::load(&file).unwrap();
    assert!(!store.get(&NO_HTTP2));
    assert!(matches!(
        store.set(&NO_HTTP2, &true),
        Err(SettingsError::Blocked(_))
    ));
    assert_eq!(store.value("/x-dggerino"), Some(json!("surprise")));
}

#[test]
fn damaged_files_are_reported_and_can_be_restored() {
    let dir = Dir::new();
    for contents in ["", "[]", "{broken"] {
        let file = dir.settings(contents);
        assert!(matches!(
            SettingsStore::load(&file),
            Err(SettingsError::Invalid(_))
        ));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), contents);
    }
    let file = dir.settings("{broken");
    let backup = dir.0.join("settings.json.bkp-1");
    std::fs::write(&backup, r#"{"a": 1}"#).unwrap();
    std::fs::write(dir.0.join("settings.json.bkp-2"), "nope").unwrap();
    let usable: Vec<bool> = SettingsStore::backups(&file).iter().map(|b| b.1).collect();
    assert_eq!(usable, [true, false]);
    SettingsStore::restore(&file, &backup).unwrap();
    assert_eq!(read(&file), json!({"a": 1}));
    assert!(dir.0.join("settings.json.damaged").exists());
}

#[test]
fn nine_backups_are_kept_newest_first() {
    let dir = Dir::new();
    let file = dir.settings(r#"{"n": 0}"#);
    let store = SettingsStore::load(&file).unwrap();
    for n in 1..=12 {
        store.set_value("/n", json!(n)).unwrap();
        store.save().unwrap();
    }
    let backups = SettingsStore::backups(&file);
    assert_eq!(backups.len(), BACKUP_SLOTS as usize);
    assert_eq!(read(&backups[0].0)["n"], 11);
    assert_eq!(read(&backups[8].0)["n"], 3);
    assert!(!dir.0.join("settings.json.tmp").exists());
}

#[cfg(unix)]
#[test]
fn files_holding_keys_are_private_and_symlinks_are_kept() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = Dir::new();
    let target = dir.0.join("real.json");
    std::fs::write(&target, "{}").unwrap();
    let link = dir.0.join("settings.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let store = SettingsStore::load(&link).unwrap();
    store.set_value("/n", json!(1)).unwrap();
    store.save().unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    for file in [target, dir.0.join("settings.json.bkp-1")] {
        assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }
}

#[test]
fn listeners_hear_related_changes_until_dropped() {
    let dir = Dir::new();
    let store = SettingsStore::load(&dir.0.join("settings.json")).unwrap();
    let calls = Arc::new(AtomicU32::new(0));
    let seen = Arc::clone(&calls);
    let subscription = store.subscribe("/x-dggerino", move || {
        seen.fetch_add(1, Ordering::Relaxed);
    });
    store.set(&NO_HTTP2, &true).unwrap();
    store.set(&NO_HTTP2, &true).unwrap();
    store.set_value("/x-dggerinoX", json!(1)).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    drop(subscription);
    store.set(&NO_HTTP2, &false).unwrap();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn accounts_round_trip_without_losing_what_they_do_not_know() {
    let dir = Dir::new();
    let file = dir.settings(
        &json!({"dggAccounts": {
            "current": "cyclone",
            "uid1": {"username": "Cyclone", "userID": 1, "loginKey": "synthetic-1", "extra": true},
            "uid2": {"username": "half"},
            "uid3": {"username": "Gone", "userID": 3, "loginKey": "synthetic-3"}
        }})
        .to_string(),
    );
    let store = SettingsStore::load(&file).unwrap();
    let mut manager = accounts::load(&store);
    assert_eq!(manager.current().display_name(), "Cyclone");
    assert!(manager.remove("gone"));
    manager.add(&DggAccountData {
        username: "New".into(),
        user_id: 4,
        login_key: "synthetic-4".into(),
    });
    accounts::store(&store, &manager).unwrap();
    store.save().unwrap();
    let saved = read(&file)["dggAccounts"].clone();
    assert_eq!(saved["uid1"]["extra"], true);
    assert_eq!(saved["uid2"], json!({"username": "half"}));
    assert!(saved.get("uid3").is_none());
    assert_eq!(saved["uid4"]["loginKey"], "synthetic-4");
    assert_eq!(saved["current"], "cyclone");
}

#[test]
fn twitch_accounts_round_trip_without_losing_what_they_do_not_know() {
    let dir = Dir::new();
    let entry = |name: &str, id: &str| json!({"username": name, "userID": id, "clientID": "client", "oauthToken": "synthetic"});
    let mut first = entry("cyclone", "1");
    first["extra"] = json!(true);
    let file = dir.settings(
        &json!({"accounts": {
            "current": "cyclone",
            "uid1": first,
            "uid2": {"username": "half"},
            "uid3": entry("gone", "3"),
        }})
        .to_string(),
    );
    let store = SettingsStore::load(&file).unwrap();
    let mut manager = accounts::twitch::load(&store);
    assert_eq!(manager.current().username, "cyclone");
    manager.remove("gone");
    accounts::twitch::store(&store, &manager).unwrap();
    store.save().unwrap();
    let saved = read(&file)["accounts"].clone();
    assert_eq!(saved["uid1"]["extra"], true);
    assert_eq!(saved["uid2"], json!({"username": "half"}));
    assert!(saved.get("uid3").is_none());
    assert_eq!(saved["current"], "cyclone");
}

#[test]
fn the_directory_tree_is_created() {
    let dir = Dir::new();
    let paths = Paths::create(&dir.0.join("root")).unwrap();
    assert!(paths.settings.is_dir() && paths.logs.is_dir() && paths.cache.is_dir());
    assert_eq!(
        paths.settings_file(),
        paths.root.join("Settings/settings.json")
    );
}

#[cfg(unix)]
#[test]
fn restore_writes_through_a_symlink_like_save_does() {
    let dir = Dir::new();
    let target = dir.0.join("real.json");
    std::fs::write(&target, "{broken").unwrap();
    let link = dir.0.join("settings.json");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let backup = dir.0.join("settings.json.bkp-1");
    std::fs::write(&backup, r#"{"a": 1}"#).unwrap();
    SettingsStore::restore(&link, &backup).unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(read(&target), json!({"a": 1}));
}

#[test]
fn setters_decode_json_pointer_escapes_like_getters() {
    let dir = Dir::new();
    let store = SettingsStore::load(&dir.0.join("settings.json")).unwrap();
    store.set_value("/a~1b/c~0d", json!(1)).unwrap();
    assert_eq!(store.value("/a~1b/c~0d"), Some(json!(1)));
    assert_eq!(store.value(""), Some(json!({"a/b": {"c~d": 1}})));
    store.remove("/a~1b/c~0d").unwrap();
    assert_eq!(store.value("/a~1b"), Some(json!({})));
}

/// Loading and saving must not lose anything from real C++ documents. This does not test
/// migrations or cleanup (WP-304/308), so the snapshots' `output` is not compared.
#[test]
fn cpp_settings_snapshot_inputs_survive_a_save() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/snapshots/Settings");
    let mut seen = 0;
    for group in ["cleanup", "migration"] {
        for entry in std::fs::read_dir(root.join(group)).unwrap() {
            let path = entry.unwrap().path();
            let mut expected = read(&path)["input"].clone();
            let dir = Dir::new();
            let file = dir.settings(&expected.to_string());
            let store = SettingsStore::load(&file).unwrap();
            store.set_value("/zz-marker", json!(true)).unwrap();
            store.save().unwrap();
            expected["zz-marker"] = json!(true);
            assert_eq!(read(&file), expected, "{}", path.display());
            seen += 1;
        }
    }
    assert_eq!(seen, 26);
}

#[test]
fn cpp_directory_layout_and_cache_override() {
    let dir = Dir::new();
    let paths = Paths::create(&dir.0.join("root")).unwrap();
    assert!(paths.twitch_profile_avatars.is_dir());
    assert_eq!(
        paths.twitch_profile_avatars,
        paths.root.join("ProfileAvatars").join("twitch")
    );
    if cfg!(windows) {
        assert_eq!(paths.ipc, paths.root.join("IPC"));
        assert!(paths.ipc.is_dir());
    } else {
        assert_eq!(paths.ipc, PathBuf::from("/tmp"));
    }
    let store = SettingsStore::load(&paths.settings_file()).unwrap();
    assert_eq!(paths.cache_directory(&store), paths.cache);
    let custom = dir.0.join("elsewhere");
    store
        .set_value("/cache/path", json!(custom.to_str().unwrap()))
        .unwrap();
    assert_eq!(paths.cache_directory(&store), custom);
    assert!(custom.is_dir());
    store.set_value("/cache/path", json!("")).unwrap();
    assert_eq!(paths.cache_directory(&store), paths.cache);
}

#[cfg(unix)]
#[test]
fn dangling_symlinks_are_kept_by_save_and_restore() {
    let dir = Dir::new();
    let target = dir.0.join("real.json");
    let link = dir.0.join("settings.json");
    // relative, and through a second link
    std::os::unix::fs::symlink("real.json", dir.0.join("middle")).unwrap();
    std::os::unix::fs::symlink("middle", &link).unwrap();

    let store = SettingsStore::load(&link).unwrap();
    store.set_value("/n", json!(1)).unwrap();
    store.save().unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(read(&target), json!({"n": 1}));

    std::fs::remove_file(&target).unwrap();
    let backup = dir.0.join("settings.json.bkp-1");
    std::fs::write(&backup, r#"{"a": 1}"#).unwrap();
    SettingsStore::restore(&link, &backup).unwrap();
    assert!(link.symlink_metadata().unwrap().is_symlink());
    assert_eq!(read(&target), json!({"a": 1}));
}

#[cfg(unix)]
#[test]
fn symlink_loops_are_an_error_and_are_left_alone() {
    let dir = Dir::new();
    let link = dir.0.join("settings.json");
    std::os::unix::fs::symlink("settings.json", &link).unwrap();
    let backup = dir.0.join("settings.json.bkp-1");
    std::fs::write(&backup, "{}").unwrap();
    assert!(SettingsStore::restore(&link, &backup).is_err());
    assert!(link.symlink_metadata().unwrap().is_symlink());
}
