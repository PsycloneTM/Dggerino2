// SPDX-License-Identifier: MIT
//! A real memory fault leaves a minidump. It has its own `main`, as the monitor is a second
//! copy of this program and the fault ends the first.

#![allow(clippy::expect_used, clippy::print_stdout)]

use std::time::{Duration, Instant};

/// Set for the copy that is to crash, to the directory for its dump.
const CRASH: &str = "DGG_TEST_CRASH_DIRECTORY";

fn main() {
    if app_ui::run_crash_monitor() {
        return;
    }
    if let Some(directory) = std::env::var_os(CRASH) {
        crash(directory.into());
    }

    let directory = std::env::temp_dir().join(format!("dgg-minidump-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("a temporary directory");
    let status = std::process::Command::new(std::env::current_exe().expect("this program"))
        .env(CRASH, &directory)
        .status()
        .expect("the copy that crashes");
    assert!(!status.success(), "it was to crash");

    let waited = Instant::now();
    let dump = loop {
        let dump = std::fs::read_dir(&directory)
            .expect("listed")
            .filter_map(|entry| Some(entry.ok()?.path()))
            .find(|path| path.extension().is_some_and(|extension| extension == "dmp"))
            .and_then(|path| std::fs::read(path).ok());
        if let Some(dump) = dump.filter(|dump| !dump.is_empty()) {
            break dump;
        }
        assert!(waited.elapsed() < Duration::from_secs(20), "no minidump");
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(dump.starts_with(b"MDMP"), "not a minidump");
    let _ = std::fs::remove_dir_all(directory);
    println!("test a_memory_fault_leaves_a_minidump ... ok");
}

/// Watches as the application does, and then writes where nothing is.
#[allow(unsafe_code)]
fn crash(directory: std::path::PathBuf) -> ! {
    app_ui::install_crash_handler(directory, false);
    let waited = Instant::now();
    while !app_ui::crash_monitor_armed() {
        assert!(waited.elapsed() < Duration::from_secs(20), "no monitor");
        std::thread::sleep(Duration::from_millis(20));
    }
    // SAFETY: not safe at all, which is the point: this process is here to fault.
    unsafe { std::ptr::without_provenance_mut::<u8>(16).write_volatile(1) };
    unreachable!("the write faults");
}
