// SPDX-License-Identifier: MIT
//! What happens when the program crashes (`singletons/CrashHandler.cpp`): a report is written
//! to `Crashes`, and the program starts again if "Restart on crash" is ticked. This catches
//! Rust panics; [`crate::minidump`] catches memory faults. Nothing is uploaded.

use std::backtrace::Backtrace;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use app_core::version;

/// The C++ app's file, so that both follow the same choice.
const RECOVERY_FILE: &str = "chatterino-recovery.json";
/// How long the program must have run to be started again, so that one that crashes at once
/// isn't started over and over (the C++ limit).
const SETTLED: Duration = Duration::from_secs(30);
/// How many reports are kept (`clearCrashes`).
const KEPT: usize = 5;
const PREFIX: &str = "panic-";

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();
static RESTARTS: AtomicBool = AtomicBool::new(false);
static RECOVERED: AtomicBool = AtomicBool::new(false);

/// Starts watching. `directory` is `Crashes`, and `recovered` whether a crash started this run.
pub fn install(directory: PathBuf, recovered: bool) {
    RESTARTS.store(saved_choice(&directory), Ordering::Relaxed);
    RECOVERED.store(recovered, Ordering::Relaxed);
    if DIRECTORY.set(directory).is_err() {
        return;
    }
    if let Some(directory) = DIRECTORY.get() {
        crate::minidump::watch(directory);
    }
    let started = Instant::now();
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        before(panic);
        let Some(directory) = DIRECTORY.get() else {
            return;
        };
        let report = format!(
            "{}\n{panic}\n\n{}",
            version::full_version(),
            Backtrace::force_capture()
        );
        if let Err(error) = write_report(directory, &report) {
            tracing::warn!(%error, "could not write the crash report");
        }
        // Elsewhere than on the main thread the program carries on.
        let main = std::thread::current().name() == Some("main");
        let restarts = RESTARTS.load(Ordering::Relaxed);
        if !cfg!(debug_assertions) && should_restart(main, restarts, started.elapsed()) {
            restart();
        }
    }));
}

pub(crate) fn should_restart(main_thread: bool, chosen: bool, ran_for: Duration) -> bool {
    main_thread && chosen && ran_for > SETTLED
}

/// Starts the program again and ends this run.
fn restart() {
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut arguments: Vec<_> = std::env::args_os().skip(1).collect();
    if !arguments.iter().any(|each| each == "--crash-recovery") {
        arguments.push("--crash-recovery".into());
    }
    match std::process::Command::new(program).args(arguments).spawn() {
        Ok(_) => std::process::exit(101),
        Err(error) => tracing::warn!(%error, "could not restart after the crash"),
    }
}

/// Whether "Restart on crash" is ticked.
pub(crate) fn restarts() -> bool {
    RESTARTS.load(Ordering::Relaxed)
}

/// Ticks or unticks "Restart on crash". It is kept outside the settings, as in the C++.
pub(crate) fn set_restarts(on: bool) {
    RESTARTS.store(on, Ordering::Relaxed);
    let Some(directory) = DIRECTORY.get() else {
        return;
    };
    if let Err(error) = save_choice(directory, on) {
        tracing::warn!(%error, "could not save whether to restart after a crash");
    }
}

/// Whether this run was started by a crash; true only the first time asked.
pub(crate) fn take_recovered() -> bool {
    RECOVERED.swap(false, Ordering::Relaxed)
}

pub(crate) fn saved_choice(directory: &Path) -> bool {
    std::fs::read(directory.join(RECOVERY_FILE))
        .ok()
        .and_then(|text| serde_json::from_slice::<serde_json::Value>(&text).ok())
        .and_then(|value| value.get("shouldRecover")?.as_bool())
        .unwrap_or(false)
}

fn save_choice(directory: &Path, on: bool) -> std::io::Result<()> {
    let text = serde_json::json!({ "shouldRecover": on }).to_string();
    std::fs::write(directory.join(RECOVERY_FILE), text)
}

/// Where the reports are, once watching.
pub(crate) fn directory() -> Option<&'static Path> {
    DIRECTORY.get().map(PathBuf::as_path)
}

/// Writes `report`, and removes all but the newest reports.
fn write_report(directory: &Path, report: &str) -> std::io::Result<()> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    // the width keeps the names in the order of their times
    let name = format!("{PREFIX}{:020}.txt", now.as_millis());
    std::fs::write(directory.join(name), report)?;
    let mut reports: Vec<PathBuf> = std::fs::read_dir(directory)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(PREFIX))
        })
        .collect();
    reports.sort();
    let old = reports.len().saturating_sub(KEPT);
    for path in &reports[..old] {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("dgg-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary directory");
        path
    }

    #[test]
    fn restarts_only_a_settled_program_that_was_asked_to() {
        let long = SETTLED + Duration::from_secs(1);
        assert!(should_restart(true, true, long));
        assert!(!should_restart(false, true, long));
        assert!(!should_restart(true, false, long));
        assert!(!should_restart(true, true, Duration::from_secs(5)));
    }

    #[test]
    fn keeps_the_choice_as_the_cpp_writes_it() {
        let path = directory("choice");
        assert!(!saved_choice(&path));
        save_choice(&path, true).expect("saved");
        let text = std::fs::read_to_string(path.join(RECOVERY_FILE)).expect("written");
        assert_eq!(text, r#"{"shouldRecover":true}"#);
        assert!(saved_choice(&path));
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn keeps_the_newest_reports_and_other_files() {
        let path = directory("reports");
        save_choice(&path, true).expect("saved");
        for number in 0..7 {
            let name = format!("{PREFIX}{number:020}.txt");
            std::fs::write(path.join(name), "old").expect("written");
        }
        write_report(&path, "new").expect("written");
        let reports = std::fs::read_dir(&path).expect("listed").count();
        assert_eq!(reports, KEPT + 1);
        assert!(path.join(RECOVERY_FILE).exists());
        assert!(!path.join(format!("{PREFIX}{:020}.txt", 2)).exists());
        assert!(path.join(format!("{PREFIX}{:020}.txt", 3)).exists());
        let _ = std::fs::remove_dir_all(path);
    }
}
