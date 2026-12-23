// SPDX-License-Identifier: MIT
//! Highlights, filters (+ filter expression language), ignores, nicknames, hotkeys, commands framework, completion, notification logic.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-304, WP-305, WP-306.
//!
//! So far only ignored phrases and nicknames are here (WP-304), and nothing calls them yet.

pub mod ignores;
pub mod nicknames;
mod pattern;
