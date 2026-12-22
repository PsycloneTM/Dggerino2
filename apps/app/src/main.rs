// SPDX-License-Identifier: MIT
//! The application binary.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.
//!
//! For now it only opens the WP-004 UI validation spike.

fn main() {
    if std::env::args().any(|arg| arg == "--channel-view") {
        app_ui::run_channel_view();
    } else {
        app_ui::run_spike();
    }
}
