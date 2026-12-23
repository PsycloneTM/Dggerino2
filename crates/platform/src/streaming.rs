// SPDX-License-Identifier: MIT
//! Whether broadcasting software is running, for streamer mode's automatic setting. Port of
//! `isBroadcasterSoftwareActive` in `singletons/StreamerMode.cpp`; Flatpak isn't handled.

use std::{
    process::{Command, Stdio},
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const CHECK_INTERVAL: Duration = Duration::from_secs(20);

static RUNNING: AtomicBool = AtomicBool::new(false);
static WATCH: Once = Once::new();

/// What the last check found. The first call starts checking in the background and returns
/// false.
#[must_use]
pub fn is_broadcasting() -> bool {
    WATCH.call_once(|| {
        let spawned = std::thread::Builder::new()
            .name("streaming-check".to_owned())
            .spawn(|| {
                loop {
                    RUNNING.store(check(), Ordering::Relaxed);
                    std::thread::sleep(CHECK_INTERVAL);
                }
            });
        // Without the thread, nothing is ever found.
        drop(spawned);
    });
    RUNNING.load(Ordering::Relaxed)
}

#[cfg(windows)]
fn check() -> bool {
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const PROGRAMS: [&str; 6] = [
        "obs.exe",
        "obs64.exe",
        "PRISMLiveStudio.exe",
        "XSplit.Core.exe",
        "TwitchStudio.exe",
        "vMix64.exe",
    ];

    let Ok(output) = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .output()
    else {
        return false;
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix('"')?.split('"').next())
        .any(|name| PROGRAMS.iter().any(|p| p.eq_ignore_ascii_case(name)))
}

#[cfg(not(windows))]
fn check() -> bool {
    Command::new("pgrep")
        .args(["-xi", "obs|Twitch Studio|Streamlabs Desktop"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}
