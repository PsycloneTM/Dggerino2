// SPDX-License-Identifier: MIT
//! Minidumps for the crashes no Rust code sees, such as a memory fault (what Crashpad does
//! for the C++). A crashed process can't be trusted to write its own, so the program starts a
//! second copy of itself that only waits for that: the monitor. Dumps stay in `Crashes`;
//! nothing is sent anywhere.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use minidumper::{Client, LoopAction, MinidumpBinary, Server, ServerHandler, SocketName};

/// The argument that makes the program the monitor: the socket, the `Crashes` directory and
/// the program's own arguments follow it.
const MONITOR: &str = "--crash-monitor";
/// How long the program has to reach its monitor, and the monitor waits to be reached.
const CONNECT: Duration = Duration::from_secs(10);
const KEPT: usize = 5;

static ARMED: AtomicBool = AtomicBool::new(false);

/// Whether a memory fault would now be written down.
#[doc(hidden)]
pub fn crash_monitor_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

/// Starts the monitor and watches for crashes, without holding up the program's start.
pub(crate) fn watch(directory: &Path) {
    let directory = directory.to_owned();
    let started = std::thread::Builder::new()
        .name("crash-monitor".to_owned())
        .spawn(move || {
            if let Err(error) = attach(&directory) {
                tracing::warn!(%error, "crashes will leave no minidump");
            }
        });
    if let Err(error) = started {
        tracing::warn!(%error, "crashes will leave no minidump");
    }
}

#[allow(unsafe_code)]
fn attach(directory: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let socket = socket_path();
    let monitor = std::process::Command::new(std::env::current_exe()?)
        .arg(MONITOR)
        .arg(&socket)
        .arg(directory)
        .args(std::env::args_os().skip(1))
        .spawn()?;
    let waited = Instant::now();
    let client = loop {
        match Client::with_name(SocketName::path(
            socket.to_str().ok_or("the socket's path is not text")?,
        )) {
            Ok(client) => break client,
            Err(error) if waited.elapsed() > CONNECT => return Err(error.into()),
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    // SAFETY: the closure runs while the process is crashing. It only asks the monitor over
    // the connection made above, which `minidumper` does without allocating.
    let event = unsafe {
        crash_handler::make_crash_event(move |context: &crash_handler::CrashContext| {
            crash_handler::CrashEventResult::Handled(client.request_dump(context).is_ok())
        })
    };
    let handler = crash_handler::CrashHandler::attach(event)?;
    // Yama lets only a named process look into this one.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    handler.set_ptracer(Some(monitor.id()));
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    drop(monitor);
    // dropping it would stop watching
    std::mem::forget(handler);
    ARMED.store(true, Ordering::Release);
    Ok(())
}

/// A socket of this run's own, in the user's private directory where there is one.
fn socket_path() -> PathBuf {
    let directory = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|path| cfg!(target_os = "linux") && !path.is_empty())
        .map_or_else(std::env::temp_dir, PathBuf::from);
    directory.join(format!("dgg-crash-{}.sock", std::process::id()))
}

/// If this process was started to be the monitor, waits for its program to crash or to end,
/// and returns true. Call it before anything else in `main`.
#[must_use]
pub fn run_crash_monitor() -> bool {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().is_none_or(|first| first != MONITOR) {
        return false;
    }
    let (Some(socket), Some(directory)) = (arguments.next(), arguments.next()) else {
        return true;
    };
    let monitor = Monitor {
        directory: directory.into(),
        arguments: arguments.collect(),
        started: Instant::now(),
    };
    if let Some(socket) = socket.to_str() {
        serve(socket, monitor);
        // the next run has a socket of another name
        let _ = std::fs::remove_file(socket);
    }
    true
}

fn serve(socket: &str, monitor: Monitor) {
    let Ok(mut server) = Server::with_name(SocketName::path(socket)) else {
        return;
    };
    static CONNECTED: AtomicBool = AtomicBool::new(false);
    static GIVE_UP: AtomicBool = AtomicBool::new(false);
    std::thread::spawn(|| {
        std::thread::sleep(CONNECT);
        if !CONNECTED.load(Ordering::Acquire) {
            GIVE_UP.store(true, Ordering::Release);
        }
    });
    struct Handler(Monitor, &'static AtomicBool);
    impl ServerHandler for Handler {
        fn create_minidump_file(&self) -> std::io::Result<(std::fs::File, PathBuf)> {
            create_dump(&self.0.directory)
        }

        fn on_minidump_created(
            &self,
            result: Result<MinidumpBinary, minidumper::Error>,
        ) -> LoopAction {
            if let Ok(dump) = result {
                let _ = dump.file.sync_all();
            }
            self.0.restart();
            LoopAction::Exit
        }

        fn on_message(&self, _kind: u32, _buffer: Vec<u8>) {}

        fn on_client_connected(&self, _clients: usize) -> LoopAction {
            self.1.store(true, Ordering::Release);
            LoopAction::Continue
        }

        // the program ended
        fn on_client_disconnected(&self, clients: usize) -> LoopAction {
            if clients == 0 {
                LoopAction::Exit
            } else {
                LoopAction::Continue
            }
        }
    }
    // Fails only if the socket does, and then there is no one to tell.
    let _ = server.run(Box::new(Handler(monitor, &CONNECTED)), &GIVE_UP, None);
}

struct Monitor {
    directory: PathBuf,
    /// The program's own arguments, for starting it again.
    arguments: Vec<OsString>,
    /// About when the program started.
    started: Instant,
}

impl Monitor {
    /// Starts the program again if "Restart on crash" is ticked, as after a panic.
    fn restart(&self) {
        let chosen = crate::crash::saved_choice(&self.directory);
        if cfg!(debug_assertions)
            || !crate::crash::should_restart(true, chosen, self.started.elapsed())
        {
            return;
        }
        let Ok(program) = std::env::current_exe() else {
            return;
        };
        let mut arguments = self.arguments.clone();
        if !arguments.iter().any(|each| each == "--crash-recovery") {
            arguments.push("--crash-recovery".into());
        }
        let _ = std::process::Command::new(program).args(arguments).spawn();
    }
}

/// A new dump file in `directory`, removing all but the newest older ones.
fn create_dump(directory: &Path) -> std::io::Result<(std::fs::File, PathBuf)> {
    let mut dumps: Vec<PathBuf> = std::fs::read_dir(directory)?
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "dmp"))
        .collect();
    dumps.sort();
    let old = dumps.len().saturating_sub(KEPT - 1);
    for path in &dumps[..old] {
        std::fs::remove_file(path)?;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    // the width keeps the names in the order of their times
    let path = directory.join(format!("crash-{:020}.dmp", now.as_millis()));
    Ok((std::fs::File::create(&path)?, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_newest_dumps_and_other_files() {
        let path = std::env::temp_dir().join(format!("dgg-dumps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a temporary directory");
        std::fs::write(path.join("panic-1.txt"), "kept").expect("written");
        for number in 0..7 {
            std::fs::write(path.join(format!("crash-{number:020}.dmp")), "old").expect("written");
        }
        let (_, new) = create_dump(&path).expect("created");
        assert_eq!(std::fs::read_dir(&path).expect("listed").count(), KEPT + 1);
        assert!(new.exists());
        assert!(!path.join(format!("crash-{:020}.dmp", 2)).exists());
        assert!(path.join(format!("crash-{:020}.dmp", 3)).exists());
        let _ = std::fs::remove_dir_all(path);
    }
}
