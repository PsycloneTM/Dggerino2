// SPDX-License-Identifier: MIT
//! Highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, commands framework, completion, notification logic.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-304, WP-305, WP-306.
//!
//! Ignored phrases, nicknames and the username highlight (WP-304), live notifications, built-in
//! sounds and muted channels (WP-306). The application uses the nicknames and the highlight;
//! nothing calls the rest yet.

pub mod highlights;
pub mod ignores;
pub mod muted;
pub mod nicknames;
pub mod notifications;
mod pattern;
pub mod sounds;
