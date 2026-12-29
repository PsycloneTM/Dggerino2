// SPDX-License-Identifier: MIT
//! Highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, commands framework, completion, notification logic.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-304, WP-305, WP-306.
//!
//! Ignored phrases, nicknames, highlights, the filter language and user data (WP-304), the
//! user's own commands, built-in commands, completion, hotkeys, moderation actions, search predicates and channel action parsing
//! (WP-305), live notifications, built-in sounds and muted channels
//! (WP-306). The application uses the
//! nicknames, highlights (and so the filter language), the user's and built-in commands, completion (through `app-core`)
//! and the hotkeys.

pub mod builtins;
pub mod channel_action;
pub mod commands;
pub mod completion;
pub mod filters;
pub mod highlights;
pub mod hotkeys;
pub mod ignores;
pub mod keymap;
pub mod moderation;
pub mod muted;
pub mod nicknames;
pub mod notifications;
mod pattern;
pub mod predicates;
pub mod sounds;
/// Spell-checking ranges in chat drafts.
pub mod spelling;
pub mod userdata;
