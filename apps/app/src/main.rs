// SPDX-License-Identifier: MIT
//! The application binary.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.
//!
//! Opens the destiny.gg chat. `--channel-view` shows sample messages instead, and `--spike`
//! the WP-004 UI validation spike.

// No console window beside the app in Windows release builds, as in the C++ application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    if std::env::args().any(|arg| arg == "--spike") {
        app_ui::run_spike();
    } else if std::env::args().any(|arg| arg == "--channel-view") {
        app_ui::run_channel_view();
    } else {
        app_ui::run_chat();
    }
}
