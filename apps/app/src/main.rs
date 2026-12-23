// SPDX-License-Identifier: MIT
//! The application binary: opens the destiny.gg chat.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.

// No console window beside the app in Windows release builds, as in the C++ application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use app_core::{Args, Env, Modes, Paths, SettingsStore, logging, paths};

/// The settings and themes of this installation, if they can be found and read.
fn saved(args: &Args) -> Option<app_ui::Saved> {
    let executable = std::env::current_exe().ok()?;
    let executable_dir = executable.parent()?;
    let modes = Modes::load(executable_dir, args.portable);
    let root = paths::root(
        modes.portable,
        args.portable_directory.as_deref(),
        executable_dir,
        |name| std::env::var_os(name),
    )?;
    let paths = Paths::create(&root)
        .map_err(|error| tracing::warn!(%error, "cannot create the data directories"))
        .ok()?;
    let file = paths.settings_file();
    let settings = SettingsStore::load(&file)
        .map_err(|error| tracing::warn!(%error, "using the default settings"))
        .ok()?;
    // saved at once, because later changes read the file again
    if settings.upgrade()
        && !args.dont_save_settings
        && let Err(error) = settings.save()
    {
        tracing::warn!(%error, "could not save the upgraded settings");
    }
    Some(app_ui::Saved {
        settings,
        file: (!args.dont_save_settings).then_some(file),
        themes: paths.themes,
    })
}

fn main() {
    let args = Args::parse(
        std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned()),
    );
    let log_file = Env::from_process().log_to_file;
    if logging::init(args.verbose, log_file.as_deref()).is_err() {
        // The log file can't be opened: log without it. Fails only if logging is set up.
        let _ = logging::init(args.verbose, None);
    }
    app_ui::run_chat(saved(&args));
}
