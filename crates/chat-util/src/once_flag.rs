// SPDX-License-Identifier: MIT
//! A flag that can only be set once and wakes waiters. Ported from `src/util/OnceFlag.*`.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Set-once flag for synchronising threads. Waiting threads are suspended.
#[derive(Debug, Default)]
pub struct OnceFlag {
    flag: Mutex<bool>,
    condvar: Condvar,
}

impl OnceFlag {
    /// Creates an unset flag.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        self.flag.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sets the flag and notifies all waiters.
    pub fn set(&self) {
        *self.lock() = true;
        self.condvar.notify_all();
    }

    /// Waits at most `timeout`; returns `true` if the flag was set during the wait or before.
    pub fn wait_for(&self, timeout: Duration) -> bool {
        let guard = self.lock();
        if *guard {
            return true;
        }
        let (guard, _) = self
            .condvar
            .wait_timeout_while(guard, timeout, |set| !*set)
            .unwrap_or_else(PoisonError::into_inner);
        *guard
    }

    /// Waits until the flag is set.
    pub fn wait(&self) {
        let guard = self.lock();
        let _guard = self
            .condvar
            .wait_while(guard, |set| !*set)
            .unwrap_or_else(PoisonError::into_inner);
    }

    /// Is the flag currently set?
    pub fn is_set(&self) -> bool {
        *self.lock()
    }
}
