// SPDX-License-Identifier: MIT
//! The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503.

mod appearance;
mod attention;
mod autostart;
pub mod channel_view;
mod clipboard;
mod crash;
mod crash_dialog;
mod emotes;
pub mod fonts;
mod icons;
mod image_cache;
pub mod images;
mod input;
mod links;
mod live;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
mod minidump;
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
#[path = "no_minidump.rs"]
mod minidump;
mod more_settings;
mod online;
mod overlay_text;
mod owned;
mod painted_name;
mod poll_banner;
mod rainbow;
mod restore;
mod saved;
pub mod scrollbar;
pub mod theme;
mod tooltip;
mod topmost;
mod twitch;
mod updates;

pub use appearance::Saved;
pub use crash::install as install_crash_handler;
pub use live::run_chat;
pub use minidump::{crash_monitor_armed, run_crash_monitor};
pub use platform::console::attach_to_parent as attach_to_parent_console;
pub use platform::console::open as open_console;
pub use restore::{Recovery, Start};
