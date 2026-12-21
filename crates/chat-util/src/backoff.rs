// SPDX-License-Identifier: MIT
//! Exponential backoff (base 2). Ported from `src/util/ExponentialBackoff.hpp`.

use std::time::Duration;

/// Exponentially (base 2) growing delays, capped after `MAX_STEPS` steps.
///
/// `ExponentialBackoff::<3>::new(10ms)` yields 10ms, 20ms, 40ms, 40ms, ...
#[derive(Debug, Clone)]
pub struct ExponentialBackoff<const MAX_STEPS: u32> {
    start: Duration,
    step: u32,
}

impl<const MAX_STEPS: u32> ExponentialBackoff<MAX_STEPS> {
    /// C++ `static_assert(maxSteps > 1)`.
    const STEPS_OK: () = assert!(MAX_STEPS > 1, "MAX_STEPS must be higher than 1");

    /// Creates a backoff starting at `start`.
    pub fn new(start: Duration) -> Self {
        let () = Self::STEPS_OK;
        Self { start, step: 1 }
    }

    /// Returns the current delay and advances (until the cap is reached).
    #[must_use]
    pub fn next_delay(&mut self) -> Duration {
        let factor = 1u32.checked_shl(self.step - 1).unwrap_or(u32::MAX);
        let next = self.start.saturating_mul(factor);
        self.step += 1;
        if self.step >= MAX_STEPS {
            self.step = MAX_STEPS;
        }
        next
    }

    /// Resets the progression to its initial state.
    pub fn reset(&mut self) {
        self.step = 1;
    }
}
