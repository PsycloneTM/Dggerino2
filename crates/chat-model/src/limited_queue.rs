// SPDX-License-Identifier: MIT
//! Bounded, thread-safe queue (port of `messages/LimitedQueue.hpp`).
//!
//! `boost::circular_buffer` is replaced by a `VecDeque` behind an `RwLock`. As in the C++, reads
//! return clones so no reference outlives the lock.

use std::collections::VecDeque;
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// A queue that drops its oldest item when a new one is pushed while full.
#[derive(Debug)]
pub struct LimitedQueue<T> {
    limit: usize,
    buffer: RwLock<VecDeque<T>>,
}

impl<T> Default for LimitedQueue<T> {
    fn default() -> Self {
        Self::new(1000)
    }
}

impl<T> LimitedQueue<T> {
    /// Creates a queue holding at most `limit` items.
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            buffer: RwLock::new(VecDeque::with_capacity(limit.min(4096))),
        }
    }
}

impl<T: Clone> LimitedQueue<T> {
    // A panic while holding the lock cannot leave the deque in a torn state, so poison is ignored.
    fn read(&self) -> RwLockReadGuard<'_, VecDeque<T>> {
        self.buffer.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, VecDeque<T>> {
        self.buffer.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The maximum number of items.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// True if there are no items.
    pub fn is_empty(&self) -> bool {
        self.read().is_empty()
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.read().len()
    }

    /// The item at `index`, if present.
    pub fn get(&self, index: usize) -> Option<T> {
        self.read().get(index).cloned()
    }

    /// The oldest item.
    pub fn first(&self) -> Option<T> {
        self.read().front().cloned()
    }

    /// The newest item.
    pub fn last(&self) -> Option<T> {
        self.read().back().cloned()
    }

    /// Removes all items.
    pub fn clear(&self) {
        self.write().clear();
    }

    /// Pushes to the back. Returns the evicted item if the queue was full
    /// (C++ `pushBack`, whose `bool` result is `is_some()`).
    ///
    /// With a limit of 0 nothing is stored and `item` is returned as evicted.
    pub fn push_back(&self, item: T) -> Option<T> {
        if self.limit == 0 {
            return Some(item);
        }
        let mut buf = self.write();
        let evicted = if buf.len() >= self.limit {
            buf.pop_front()
        } else {
            None
        };
        buf.push_back(item);
        evicted
    }

    /// Calls `next` and pushes each result to the front until it returns `None` or the queue is
    /// full. Nothing is ever evicted.
    pub fn push_front_while(&self, mut next: impl FnMut() -> Option<T>) {
        let mut buf = self.write();
        while buf.len() < self.limit {
            let Some(item) = next() else { break };
            buf.push_front(item);
        }
    }

    /// Pushes `items` to the front, keeping their order, but only as many as fit (the last ones
    /// win). Nothing is evicted. Returns the items that were pushed.
    pub fn push_front(&self, items: &[T]) -> Vec<T> {
        let mut buf = self.write();
        let space = self.limit.saturating_sub(buf.len());
        let n = items.len().min(space);
        let tail = &items[items.len() - n..];
        for item in tail.iter().rev() {
            buf.push_front(item.clone());
        }
        tail.to_vec()
    }

    /// Replaces the first item for which `eq(item)` holds. Returns its index.
    pub fn replace_where(&self, eq: impl Fn(&T) -> bool, replacement: T) -> Option<usize> {
        let mut buf = self.write();
        let index = buf.iter().position(eq)?;
        buf[index] = replacement;
        Some(index)
    }

    /// Replaces the item at `index`, returning the previous one.
    pub fn replace_at(&self, index: usize, replacement: T) -> Option<T> {
        let mut buf = self.write();
        let slot = buf.get_mut(index)?;
        Some(std::mem::replace(slot, replacement))
    }

    /// Replaces the first item matching `eq`, checking `hint` first. Returns the index.
    pub fn replace_with_hint(
        &self,
        hint: usize,
        eq: impl Fn(&T) -> bool,
        replacement: T,
    ) -> Option<usize> {
        let mut buf = self.write();
        let index = if buf.get(hint).is_some_and(&eq) {
            hint
        } else {
            buf.iter().position(eq)?
        };
        buf[index] = replacement;
        Some(index)
    }

    /// Inserts `item` before the first item matching `eq`. Returns whether it was inserted.
    ///
    /// Like the C++ (`boost::circular_buffer::insert` on a full buffer), when the queue is full the
    /// oldest item is dropped to make room.
    pub fn insert_before(&self, eq: impl Fn(&T) -> bool, item: T) -> bool {
        self.insert_at_match(eq, item, 0)
    }

    /// Inserts `item` after the first item matching `eq`. Returns whether it was inserted.
    pub fn insert_after(&self, eq: impl Fn(&T) -> bool, item: T) -> bool {
        self.insert_at_match(eq, item, 1)
    }

    fn insert_at_match(&self, eq: impl Fn(&T) -> bool, item: T, offset: usize) -> bool {
        let mut buf = self.write();
        let Some(pos) = buf.iter().position(eq) else {
            return false;
        };
        buf.insert(pos + offset, item);
        if buf.len() > self.limit {
            buf.pop_front();
        }
        true
    }

    /// A copy of all items, oldest first.
    pub fn snapshot(&self) -> Vec<T> {
        self.read().iter().cloned().collect()
    }

    /// The newest `n` items, oldest first.
    pub fn last_n(&self, n: usize) -> Vec<T> {
        let buf = self.read();
        buf.iter()
            .skip(buf.len().saturating_sub(n))
            .cloned()
            .collect()
    }

    /// Maps the newest `n` items, oldest first.
    pub fn last_n_by<U>(&self, n: usize, f: impl FnMut(&T) -> U) -> Vec<U> {
        let buf = self.read();
        buf.iter()
            .skip(buf.len().saturating_sub(n))
            .map(f)
            .collect()
    }

    /// The oldest `n` items.
    pub fn first_n(&self, n: usize) -> Vec<T> {
        self.read().iter().take(n).cloned().collect()
    }

    /// The first item (oldest first) matching `pred`.
    pub fn find(&self, pred: impl Fn(&T) -> bool) -> Option<T> {
        self.read().iter().find(|item| pred(item)).cloned()
    }

    /// The first item matching `pred`, checking `hint` first. Returns `(index, item)`.
    pub fn find_with_hint(&self, hint: usize, pred: impl Fn(&T) -> bool) -> Option<(usize, T)> {
        let buf = self.read();
        if let Some(item) = buf.get(hint).filter(|item| pred(item)) {
            return Some((hint, item.clone()));
        }
        buf.iter().position(pred).map(|i| (i, buf[i].clone()))
    }

    /// The first item matching `pred`, searching newest to oldest.
    pub fn rfind(&self, pred: impl Fn(&T) -> bool) -> Option<T> {
        self.read().iter().rev().find(|item| pred(item)).cloned()
    }
}
