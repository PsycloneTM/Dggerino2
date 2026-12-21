<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# ADR-003: Settings JSON compatibility and unknown-key preservation

- **Status:** DECIDED
- **Date:** 2026-12-20
- **Owner:** Project owner / port maintainers

## Context

Existing users have a JSON settings file with hundreds of settings, nested slash-path names,
account credentials, a versioned migration path and automatic numbered backups. New Rust code
must coexist with settings written by the C++ application during the migration.

## Decision

1. Keep the existing `Settings/settings.json` location and nested JSON representation.
2. Preserve every unknown key/value during load, update and save. Use an extensible JSON tree as
   the persistence source of truth, with typed accessors layered over it.
3. Preserve the existing setting paths, JSON types, defaults and enum encodings.
4. Implement explicit, ordered, idempotent migrations keyed by `misc.settingsVersion`.
5. Keep nine numbered backups using `<filename>.bkp-<n>` and provide a recovery flow; never
   overwrite a corrupt primary file without preserving it.
6. Keep `window-layout.json` separate and require a root object with a `windows` array.
7. Treat DGG `loginKey` and other account secrets as sensitive: redact them from all logs and
   diagnostic output.

## Options considered

- **Closed typed struct + rewrite:** rejected because unknown/newer settings would be dropped.
- **Import once into a new schema:** rejected during the compatibility period because it would
  break round-tripping between C++ and Rust builds.
- **Extensible JSON tree + typed views:** selected because it retains forward compatibility
  while allowing typed application APIs.

## Consequences

- Settings persistence and typed settings access must be separate layers.
- The 26 C++ settings snapshots become mandatory conformance fixtures for WP-108/WP-308.
- The settings layer must test migration idempotence, backup restore and unknown-key round trips.
- This ADR does not decide secure OS credential storage; that remains ADR-008.
- The concrete settings-path and migration requirements are in `SETTINGS_COMPATIBILITY.md`.
