<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# Settings compatibility contract (WP-005 / ADR-003)

This document records the compatibility contract for the existing Dggerino settings format.
It is a specification for WP-108/WP-308; WP-108 partly implements it (load/save and backups), and WP-308 the migrations (`crates/app-core/src/migrations.rs`) and the restore dialog (`crates/app-ui/src/restore.rs`); tests not run.

## Files and paths

- Main settings file: `<settingsDirectory>/settings.json`.
- Settings directory: `<appDataRoot>/Settings`.
- Portable mode uses `--portable-directory` when supplied, otherwise the executable directory.
- Installed mode uses the platform's application-data location. The C++ Windows implementation
  adjusts the application folder name to `Chatterino2` to avoid the older Chatterino folder.
- Window layout is a separate `<settingsDirectory>/window-layout.json` file. Its root must be
  an object containing a `windows` array; it is not stored inside `settings.json`.

The source's slash paths are logical paths into a nested JSON object, not literal keys containing
slashes. For example `/x-dggerino/no-http2` corresponds to
`{"x-dggerino":{"no-http2":false}}`.

## Compatibility rules

1. Preserve existing path names, JSON types, defaults and enum string spellings from
   `src/singletons/Settings.hpp` and Appendix B of `RUST_PORT_PLAN.md`.
2. Load the entire JSON document into an extensible value tree before binding known settings.
   Unknown keys and values must survive a read/write cycle unchanged. Do not deserialize only
   into a closed Rust struct and then rewrite the file.
3. Updating a known setting changes only its path. It must not erase sibling keys or unknown
   nested objects.
4. If a known setting has an invalid type/value, retain the raw input until the migration/error
   policy for that setting is explicit; do not silently replace the entire document with defaults.
5. Writes must be crash-safe (write a temporary sibling file, flush, then replace the destination)
   and must not expose partially written JSON.
6. Do not log credential values. In particular, never log DGG login keys.

## Versioned migrations

The current C++ settings schema has `misc.settingsVersion`, default `0`.

- Migration `0 -> 1` consolidates legacy highlight settings into the unified highlight records.
- The old `/emotes/showUnlistedEmotes` value is copied to
  `/emotes/showUnlistedSevenTVEmotes` when the latter is not already enabled; the old setting
  remains in the C++ declaration for backwards compatibility and is cleaned up by the legacy
  cleanup path. A Rust migration must match the source's exact condition and removal timing.
- Run migrations in ascending version order. Update `misc.settingsVersion` only after the
  migration has completed successfully. Save after a successful migration.
- Migrations must be idempotent: rerunning after a crash must not duplicate or lose data.
- Before the first destructive migration/write, preserve a restorable copy of the original file.

Do not invent a version `2` until a Rust-only setting change actually requires it. Future schema
migrations must be explicit, ordered, tested against fixtures, and leave unknown keys intact.

## Backups and recovery

C++ settings use backups enabled with **9 slots**, named `<filename>.bkp-<n>` (for example
`settings.json.bkp-7`). The backup loader enumerates the available numbered files, checks whether
each can be read and parsed as JSON, reports corrupt/unreadable entries, and offers restoration
when the primary file cannot be loaded. The setting manager uses manual saves and skips unchanged
saves.

Rust must retain at least the same nine-generation history and suffix convention for migration
compatibility. On malformed/unreadable primary settings, do not silently overwrite the file:
surface recovery choices, allow restoring a valid backup, and allow the user to retain/discard
damaged backups explicitly. Keep backup handling independent from JSON schema decoding.

## Account data that shares this file

DGG account values are stored below `/dggAccounts`:

- `/dggAccounts/current` selects the active account.
- `/dggAccounts/uid{userID}/username`
- `/dggAccounts/uid{userID}/userID`
- `/dggAccounts/uid{userID}/loginKey`

Twitch and Kick account managers also store account state in this settings tree. Their exact key
schemas are owned by their provider WPs and must be harvested from the C++ account code rather
than guessed here.

`loginKey` is a secret. Do not include it in logs, diagnostics, crash reports, fixture output,
telemetry, or error text. Test fixtures must redact real credentials.

## Conformance tests

- Treat all 26 `tests/snapshots/Settings` snapshots as input/output compatibility fixtures.
- Add tests for unknown-key preservation at root, nested-object and array levels.
- Add tests for missing keys, wrong types, malformed JSON, empty files, interrupted writes,
  backup rotation, corrupt backup discovery and restore.
- Add golden migration tests for version `0 -> 1`, the legacy unlisted-emote setting, and an
  already-current file. Include a crash/retry test for idempotence.
- Add round-trip tests for DGG accounts with credentials replaced by synthetic test values.
- Test `window-layout.json` separately, including the root `windows` array contract.

## Source references

`src/singletons/Paths.cpp`, `src/singletons/Settings.cpp`, `src/singletons/Settings.hpp`,
`src/singletons/WindowManager.cpp`, `src/common/WindowDescriptors.cpp`,
`src/util/Backup.cpp`, `src/util/Backup.hpp`, `src/providers/dgg/DggAccount.cpp`,
and `src/providers/dgg/DggAccountManager.cpp`.
