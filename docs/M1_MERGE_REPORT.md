# M1 step archive merge report

This project is based on `dggerino-rust-merged-m1-step5.zip` with the incremental M1 step archives overlaid in order:

1. `m1-step-2b-ii.zip`
2. `m1-step-3.zip`
3. `m1-step-4.zip`
4. `m1-step-5.zip`
5. `m1-steps-6-7.zip` (last; takes precedence on overlapping paths)

Unique files were retained. Where files overlapped, the later step archive replaced the earlier version.

## Per-archive changes

### m1-step-2b-ii.zip

- Added files: 1
- Changed/replaced files: 3
- Added: `crates/dgg/tests/builder_words.rs`
- Replaced: `crates/dgg/src/builder/mod.rs`, `crates/dgg/src/builder/words.rs`, `docs/M1_PROGRESS.md`

### m1-step-3.zip

- Added files: 2
- Changed/replaced files: 4
- Added: `crates/dgg/src/builder/chat.rs`, `crates/dgg/tests/builder_chat.rs`
- Replaced: `crates/dgg/src/builder/mod.rs`, `crates/dgg/src/builder/words.rs`, `crates/dgg/tests/builder_words.rs`, `docs/M1_PROGRESS.md`

### m1-step-4.zip

- Added files: 2
- Changed/replaced files: 2
- Added: `crates/dgg/src/builder/combo.rs`, `crates/dgg/tests/builder_combo.rs`
- Replaced: `crates/dgg/src/builder/mod.rs`, `docs/M1_PROGRESS.md`

### m1-step-5.zip

- Added files: 2
- Changed/replaced files: 2
- Added: `crates/dgg/src/builder/system.rs`, `crates/dgg/tests/builder_system.rs`
- Replaced: `crates/dgg/src/builder/mod.rs`, `docs/M1_PROGRESS.md`

### m1-steps-6-7.zip

- Added files: 3
- Changed/replaced files: 5
- Added: `crates/dgg/src/builder/death.rs`, `crates/dgg/src/builder/event.rs`, `crates/dgg/tests/builder_event.rs`
- Replaced: `crates/dgg/src/builder/chat.rs`, `crates/dgg/src/builder/mod.rs`, `crates/dgg/src/builder/system.rs`, `crates/dgg/tests/builder_chat.rs`, `docs/M1_PROGRESS.md`
