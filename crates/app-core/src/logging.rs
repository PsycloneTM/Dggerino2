// SPDX-License-Identifier: MIT
//! `tracing` setup. The filter and the log file can be changed while running
//! (`singletons/FileLogger.cpp`).

use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use tracing_subscriber::{EnvFilter, fmt};

type SetFilter = Box<dyn Fn(EnvFilter) -> Result<(), String> + Send + Sync>;

static SET_FILTER: OnceLock<SetFilter> = OnceLock::new();
static FILE: Mutex<Option<File>> = Mutex::new(None);

fn file() -> MutexGuard<'static, Option<File>> {
    FILE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Writes to stderr and to the log file, if there is one.
struct Writer;

impl Write for Writer {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if let Some(file) = &mut *file() {
            // there is nowhere to report it
            let _ = file.write_all(data);
        }
        // without a console this fails, which must not keep the rest from the file
        let _ = io::stderr().write_all(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Some(file) = &mut *file() {
            file.flush()?;
        }
        Ok(())
    }
}

/// Logs to stderr, and also to `file` if given. `RUST_LOG` overrides the level, which is
/// otherwise `info`, or `debug` when `verbose`.
///
/// # Errors
/// If the file can't be opened or logging was already set up.
pub fn init(verbose: bool, file: Option<&Path>) -> io::Result<()> {
    if let Some(path) = file {
        log_to(Some(path))?;
    }
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(if verbose { "debug" } else { "info" }));
    let builder = fmt()
        .with_env_filter(filter)
        .with_writer(|| Writer)
        .with_ansi(false)
        .with_filter_reloading();
    let handle = builder.reload_handle();
    builder.try_init().map_err(io::Error::other)?;
    let set = move |filter| handle.reload(filter).map_err(|error| error.to_string());
    // set only here, after `try_init` worked, which it does once
    let _ = SET_FILTER.set(Box::new(set));
    Ok(())
}

/// Changes what is logged, in the format of `RUST_LOG`.
///
/// # Errors
/// If `rules` can't be read, or logging isn't set up.
pub fn set_rules(rules: &str) -> Result<(), String> {
    let filter = EnvFilter::try_new(rules).map_err(|error| error.to_string())?;
    let set = SET_FILTER.get().ok_or("logging is not set up")?;
    set(filter)
}

/// Logs to this file too, which is emptied first, or to none.
///
/// # Errors
/// If the file can't be opened. Then the last one stays in use.
pub fn log_to(path: Option<&Path>) -> io::Result<()> {
    let new = path.map(File::create).transpose()?;
    *file() = new;
    Ok(())
}
