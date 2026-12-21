// SPDX-License-Identifier: MIT
//! Per-channel chatter state (port of the data side of `common/ChannelChatters`).
//!
//! Not ported here, because they need `Channel`, the timer and the ignore rules:
//! - the 500 ms join/part message merging. [`JoinPartBatch`] holds its state; the caller checks
//!   the ignore rules, schedules the timer, builds the "Users joined:" message and adds it.
//! - `mentionFlag`, which needs `MessageElementFlag` (comes with `MessageElement`).

use std::collections::HashSet;
use std::sync::{Mutex, PoisonError, RwLock, RwLockReadGuard};

use crate::chatter_set::ChatterSet;
use crate::color::Rgba;
use crate::lru::Lru;

/// Collects joins (or parts) so many of them become one message.
#[derive(Debug, Default)]
pub struct JoinPartBatch {
    users: Vec<String>,
    merge_queued: bool,
}

impl JoinPartBatch {
    /// Adds a user. Returns true if the caller must now schedule the flush (about 500 ms later),
    /// i.e. this is the first user since the last flush.
    pub fn add(&mut self, user: &str) -> bool {
        self.users.push(user.to_owned());
        !std::mem::replace(&mut self.merge_queued, true)
    }

    /// Takes the collected users, sorted, and re-arms the batch.
    pub fn flush(&mut self) -> Vec<String> {
        self.merge_queued = false;
        let mut users = std::mem::take(&mut self.users);
        users.sort();
        users
    }
}

/// Recent chatters, their colours and the join/part batches of one channel.
#[derive(Debug)]
pub struct ChannelChatters {
    chatters: RwLock<ChatterSet>,
    chatter_colors: Mutex<Lru<(u8, u8, u8)>>,
    joined: Mutex<JoinPartBatch>,
    parted: Mutex<JoinPartBatch>,
}

impl Default for ChannelChatters {
    fn default() -> Self {
        Self::new()
    }
}

impl ChannelChatters {
    /// How many chatter colours are remembered.
    pub const MAX_CHATTER_COLOR_COUNT: usize = 5000;

    /// Creates empty state.
    pub fn new() -> Self {
        Self {
            chatters: RwLock::new(ChatterSet::new()),
            chatter_colors: Mutex::new(Lru::new(Self::MAX_CHATTER_COLOR_COUNT)),
            joined: Mutex::new(JoinPartBatch::default()),
            parted: Mutex::new(JoinPartBatch::default()),
        }
    }

    /// Read access to the chatter set.
    pub fn access_chatters(&self) -> RwLockReadGuard<'_, ChatterSet> {
        self.chatters.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records that `user` spoke.
    pub fn add_recent_chatter(&self, user: &str) {
        self.chatters
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .add_recent_chatter(user);
    }

    /// See [`ChatterSet::update_online_chatters`].
    pub fn update_online_chatters(&self, usernames: &HashSet<String>) {
        self.chatters
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .update_online_chatters(usernames);
    }

    /// The remembered colour of `user`, or `None` (the C++ returns an invalid `QColor`).
    pub fn user_color(&self, user: &str) -> Option<Rgba> {
        let mut colors = self
            .chatter_colors
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        colors
            .get(&user.to_lowercase())
            .map(|&(r, g, b)| Rgba::new(r, g, b, 255))
    }

    /// Remembers a colour for `user`. Alpha is dropped, like `QColor::rgb()`.
    pub fn set_user_color(&self, user: &str, color: Rgba) {
        self.chatter_colors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .put(user.to_lowercase(), (color.r, color.g, color.b));
    }

    /// Number of remembered colours (for tests and benchmarks, like the C++ `colorsSize`).
    pub fn colors_size(&self) -> usize {
        self.chatter_colors
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Records a join. Returns true if the caller must schedule [`Self::flush_joined`].
    pub fn add_joined_user(&self, user: &str) -> bool {
        self.joined
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .add(user)
    }

    /// Records a part. Returns true if the caller must schedule [`Self::flush_parted`].
    pub fn add_parted_user(&self, user: &str) -> bool {
        self.parted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .add(user)
    }

    /// Takes the sorted joined users.
    pub fn flush_joined(&self) -> Vec<String> {
        self.joined
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flush()
    }

    /// Takes the sorted parted users.
    pub fn flush_parted(&self) -> Vec<String> {
        self.parted
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .flush()
    }
}
