// SPDX-License-Identifier: MIT
//! Small pure helpers (time formatting, backoff, link parser, flags).
//!
//! Replaces C++ paths: `src/util/*`, `src/common/{LinkParser,Aliases,FlagsEnum}`,
//! `src/messages/AsciiArt` (owner: WP-101). See README.md.
//!
//! Everything here is runtime-free and toolkit-free: no tokio, no UI types.

pub mod aliases;
pub mod ascii_art;
pub mod backoff;
pub mod badge_registry;
pub mod cancellation;
pub mod command_line;
pub mod debug_count;
pub mod format_time;
pub mod fuzzy;
pub mod geometry;
pub mod helpers;
pub mod irc_helpers;
pub mod link_parser;
pub mod once_flag;
pub mod paths;
pub mod ratelimit;
pub mod sample_data;
pub mod tab_history;
