// SPDX-License-Identifier: MIT
//! The application binary: opens the destiny.gg chat.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-108.

// No console window beside the app in Windows release builds, as in the C++ application.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::io::Write as _;

use app_core::{Args, Env, Modes, Paths, SettingsStore, logging, paths};
use app_ui::{Recovery, Saved, Start};

/// What the window starts with: the settings and themes of this installation, or the question
/// whether to restore a backup of settings that can't be loaded. `None` if there is neither.
fn start(args: &Args) -> Option<Start> {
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
    app_ui::install_crash_handler(paths.crashes.clone(), args.crash_recovery);
    let file = paths.settings_file();
    let may_save = !args.dont_save_settings;
    let has_backups = !SettingsStore::backups(&file).is_empty();
    let error = match SettingsStore::load(&file) {
        // as in C++, a file that is gone while its backups are there counts as a failure
        Ok(_) if has_backups && !file.exists() => "the file is missing".to_owned(),
        Ok(settings) => {
            if let Some(login) = &args.initial_login {
                log_in_as(login, &settings, may_save);
            }
            let mut saved = Saved::new(settings, file, paths.themes, may_save);
            saved.channels.clone_from(&args.channels);
            saved.activate.clone_from(&args.activate);
            return Some(Start::Chat(Some(saved)));
        }
        Err(error) if has_backups => error.to_string(),
        Err(error) => {
            tracing::warn!(%error, "using the default settings");
            return None;
        }
    };
    tracing::warn!(%error, "the settings can't be loaded; asking about the backups");
    Some(Start::Recover(Recovery {
        file,
        themes: paths.themes,
        error,
        may_save,
    }))
}

/// Whether this copy is neither portable nor from a package manager.
fn is_installed(args: &Args) -> bool {
    let executable = std::env::current_exe().ok();
    let modes = executable.and_then(|file| Some(Modes::load(file.parent()?, args.portable)));
    modes.is_some_and(|modes| !modes.portable && !modes.externally_packaged)
}

/// Uses the Twitch account with this name, also from now on, as the C++ does
/// (`TwitchAccountManager::load`).
fn log_in_as(login: &str, settings: &SettingsStore, may_save: bool) {
    let chosen = settings.set_value("/accounts/current", login.into());
    let result = chosen.and_then(|()| if may_save { settings.save() } else { Ok(false) });
    if let Err(error) = result {
        tracing::warn!(%error, "could not choose the Twitch account");
    }
}

fn main() {
    // the second copy of the program that writes minidumps for the first
    if app_ui::run_crash_monitor() {
        return;
    }
    let args = Args::parse(
        std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned()),
    );
    // Ported from src/main.cpp: attach before version output or verbose logging.
    if args.print_version || args.verbose {
        let _ = app_ui::attach_to_parent_console();
    }
    // As in C++, printing the version does not open the application.
    if args.print_version {
        let version = app_core::version::full_version();
        let _ = writeln!(std::io::stdout(), "{version}");
        return;
    }
    // after `/debug-relaunch-with-console`; Qt names it so
    if std::env::var("QT_WIN_DEBUG_CONSOLE").is_ok_and(|kind| kind == "new") {
        let _ = app_ui::open_console();
    }
    let log_file = Env::from_process().log_to_file;
    if logging::init(args.verbose, log_file.as_deref()).is_err() {
        // The log file can't be opened: log without it. Fails only if logging is set up.
        let _ = logging::init(args.verbose, None);
    }
    let start = start(&args).unwrap_or(Start::Chat(None));
    app_ui::run_chat(start, args.safe_mode, is_installed(&args));
}
