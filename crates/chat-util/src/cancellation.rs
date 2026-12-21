// SPDX-License-Identifier: MIT
//! Thread-safe cancellation. Ported from `src/util/CancellationToken.hpp`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Lets workers know whether the task they are doing should be cancelled. Clones share state.
///
/// A default-constructed token (no backing state) counts as cancelled, as in C++.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken {
    cancelled: Option<Arc<AtomicBool>>,
}

impl CancellationToken {
    /// Creates a token with backing state, initially `is_cancelled`.
    pub fn new(is_cancelled: bool) -> Self {
        Self {
            cancelled: Some(Arc::new(AtomicBool::new(is_cancelled))),
        }
    }

    /// Cancels this token and all its clones. Dropping a token does not cancel it.
    pub fn cancel(&self) {
        if let Some(flag) = &self.cancelled {
            flag.store(true, Ordering::Release);
        }
    }

    /// Whether the token is cancelled (always true without backing state).
    pub fn is_cancelled(&self) -> bool {
        match &self.cancelled {
            Some(flag) => flag.load(Ordering::Acquire),
            None => true,
        }
    }
}

/// Cancels its token when dropped or replaced.
#[derive(Debug, Default)]
pub struct ScopedCancellationToken {
    backing: CancellationToken,
}

impl ScopedCancellationToken {
    /// Wraps `token`.
    pub fn new(token: CancellationToken) -> Self {
        Self { backing: token }
    }

    /// Cancels the current token and takes `token` instead.
    pub fn set(&mut self, token: CancellationToken) {
        self.backing.cancel();
        self.backing = token;
    }
}

impl Drop for ScopedCancellationToken {
    fn drop(&mut self) {
        self.backing.cancel();
    }
}
