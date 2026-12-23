// SPDX-License-Identifier: MIT
//! Settings, paths, accounts, command line, environment and logging (WP-108).
//!
//! Chat logs on disk are in [`chat_log`] (WP-306), upgrades of old settings in [`migrations`]
//! (WP-308).

pub mod accounts;
pub mod args;
pub mod chat_log;
pub mod closed_splits;
pub mod completion;
pub mod env;
pub mod input_history;
pub mod logging;
pub mod migrations;
pub mod modes;
pub mod notebook;
pub mod paths;
pub mod settings;
pub mod split_tree;
pub mod version;
pub mod window_layout;

pub use args::Args;
pub use env::Env;
pub use modes::Modes;
pub use paths::Paths;
pub use settings::{Setting, SettingsStore};
