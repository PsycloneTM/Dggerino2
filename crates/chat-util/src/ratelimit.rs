// SPDX-License-Identifier: MIT
//! Token-bucket style rate limiter. Ported from `src/util/RatelimitBucket.*`.
//!
//! The C++ class owns a `QTimer`. Here the bucket is a runtime-free state machine: the caller
//! owns the timer and calls [`RatelimitBucket::cooldown_elapsed`] when a returned
//! [`Dispatch::cooldown`] has passed.

use std::collections::VecDeque;
use std::time::Duration;

/// An item that should be handled now; start a timer for `cooldown` afterwards.
#[derive(Debug, PartialEq, Eq)]
pub struct Dispatch<T> {
    /// The item to hand to the callback.
    pub item: T,
    /// After this long, call [`RatelimitBucket::cooldown_elapsed`].
    pub cooldown: Duration,
}

/// `budget` calls may run immediately; each used call is given back after `cooldown`.
#[derive(Debug)]
pub struct RatelimitBucket<T> {
    budget: i32,
    cooldown: Duration,
    queue: VecDeque<T>,
}

impl<T> RatelimitBucket<T> {
    /// Creates a bucket with the given budget and per-call cooldown.
    pub fn new(budget: i32, cooldown: Duration) -> Self {
        Self {
            budget,
            cooldown,
            queue: VecDeque::new(),
        }
    }

    /// Queues `item`; returns it for immediate dispatch if budget remains.
    #[must_use]
    pub fn send(&mut self, item: T) -> Option<Dispatch<T>> {
        self.queue.push_back(item);
        if self.budget > 0 {
            return self.handle_one();
        }
        None
    }

    /// Gives one token back and dispatches the next queued item, if any.
    #[must_use]
    pub fn cooldown_elapsed(&mut self) -> Option<Dispatch<T>> {
        self.budget += 1;
        self.handle_one()
    }

    fn handle_one(&mut self) -> Option<Dispatch<T>> {
        let item = self.queue.pop_front()?;
        self.budget -= 1;
        Some(Dispatch {
            item,
            cooldown: self.cooldown,
        })
    }
}
