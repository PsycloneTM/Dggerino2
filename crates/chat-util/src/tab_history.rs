// SPDX-License-Identifier: MIT
//! Back/forward tab navigation history. Ported from `src/util/TabHistory.*`.
//!
//! Generic over the page handle (`QWidget *` in C++); any cheap `Clone + PartialEq` id works.

use std::collections::VecDeque;

/// Maximum number of pages stored (C++ `MAX_TAB_HISTORY_SIZE`).
pub const MAX_TAB_HISTORY_SIZE: usize = 50;

/// Linear history with a current index. Entries before it are the back stack, after it the
/// forward stack.
#[derive(Debug, Clone)]
pub struct TabHistory<P> {
    history: VecDeque<P>,
    current: usize,
}

impl<P> Default for TabHistory<P> {
    fn default() -> Self {
        Self {
            history: VecDeque::new(),
            current: 0,
        }
    }
}

impl<P: Clone + PartialEq> TabHistory<P> {
    /// Creates an empty history.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records navigation from `from` to `to`, clearing forward entries. `None` for `to` is a no-op.
    pub fn record_navigation(&mut self, from: Option<P>, to: Option<P>) {
        let Some(to) = to else { return };
        if !self.history.is_empty() {
            self.history.truncate(self.current + 1);
        }
        if self.history.is_empty()
            && let Some(from) = from
        {
            self.history.push_back(from);
        }
        self.history.push_back(to);
        self.current = self.history.len() - 1;
        while self.history.len() > MAX_TAB_HISTORY_SIZE {
            if self.current > 0 {
                self.history.pop_front();
                self.current -= 1;
            } else if self.current + 1 < self.history.len() {
                self.history.pop_back();
            } else {
                break;
            }
        }
    }

    /// Moves to the previous entry and returns it.
    pub fn go_back(&mut self) -> Option<P> {
        if self.current == 0 {
            return None;
        }
        self.current -= 1;
        self.history.get(self.current).cloned()
    }

    /// Moves to the next entry and returns it.
    pub fn go_forward(&mut self) -> Option<P> {
        if self.current + 1 >= self.history.len() {
            return None;
        }
        self.current += 1;
        self.history.get(self.current).cloned()
    }

    /// Removes all occurrences of `page`.
    pub fn remove_page(&mut self, page: &P) {
        let mut i = 0;
        while i < self.history.len() {
            if self.history.get(i) == Some(page) {
                self.history.remove(i);
                if i < self.current {
                    self.current -= 1;
                } else if i == self.current {
                    if self.current >= self.history.len() {
                        self.current = self.history.len().saturating_sub(1);
                    } else if self.current > 0 {
                        self.current -= 1;
                    }
                }
            } else {
                i += 1;
            }
        }
    }

    /// Can we go back?
    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }

    /// Can we go forward?
    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.history.len()
    }

    /// The entry [`go_back`](Self::go_back) would return.
    pub fn peek_back(&self) -> Option<P> {
        self.current
            .checked_sub(1)
            .and_then(|i| self.history.get(i))
            .cloned()
    }

    /// The entry [`go_forward`](Self::go_forward) would return.
    pub fn peek_forward(&self) -> Option<P> {
        self.history.get(self.current + 1).cloned()
    }

    /// Back-stack entries from most recently visited to oldest.
    pub fn back_stack_most_recent_first(&self) -> Vec<P> {
        self.history
            .iter()
            .take(self.current)
            .rev()
            .cloned()
            .collect()
    }

    /// Removes the most recent back entry.
    pub fn discard_back_top(&mut self) {
        if self.current == 0 {
            return;
        }
        self.history.remove(self.current - 1);
        self.current -= 1;
    }

    /// Removes the next forward entry.
    pub fn discard_forward_top(&mut self) {
        if self.current + 1 >= self.history.len() {
            return;
        }
        self.history.remove(self.current + 1);
    }
}
