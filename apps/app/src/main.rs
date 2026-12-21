// SPDX-License-Identifier: MIT
//! The application binary.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.
//!
//! For now it only opens the WP-004 UI validation spike.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app_ui::run_spike()?;
    Ok(())
}
