// SPDX-License-Identifier: MIT
//! Port of `tests/src/Settings.cpp`: the migration and clean-up snapshots.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::Path;

use app_core::migrations;
use serde_json::Value;

/// Runs every snapshot in `category`, as the C++ fixtures describe.
fn check(category: &str, clean_up: bool) {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/snapshots/Settings")
        .join(category);
    let mut checked = 0;
    for file in std::fs::read_dir(directory).unwrap() {
        let path = file.unwrap().path();
        let snapshot: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let mut got = snapshot["input"].clone();
        if snapshot["params"]["runMigrations"].as_bool() != Some(false) {
            migrations::migrate(&mut got, |prefix, n| format!("{prefix}-{n}"));
        }
        if clean_up {
            migrations::clean_up(&mut got);
        }
        migrations::rename_unlisted_emotes(&mut got);
        assert_eq!(got, snapshot["output"], "{}", path.display());
        checked += 1;
    }
    assert_eq!(checked, 13, "snapshots in {category}");
}

#[test]
fn migration_snapshots() {
    check("migration", false);
}

#[test]
fn cleanup_snapshots() {
    check("cleanup", true);
}
