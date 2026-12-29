// SPDX-License-Identifier: MIT
//! Stands in for `minidump` where `crash-handler` can't watch for crashes, such as on FreeBSD.

use std::path::Path;

/// Whether a memory fault would now be written down.
#[doc(hidden)]
#[must_use]
pub fn crash_monitor_armed() -> bool {
    false
}

pub(crate) fn watch(_directory: &Path) {}

/// Nothing starts this process to be the monitor here.
#[must_use]
pub fn run_crash_monitor() -> bool {
    false
}
