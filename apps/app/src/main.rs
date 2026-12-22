// SPDX-License-Identifier: MIT
//! The application binary: opens the destiny.gg chat.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.

// No console window beside the app in Windows release builds, as in the C++ application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    app_ui::run_chat();
}
