// SPDX-License-Identifier: MIT
//! A channel that can be swapped for another (port of `IndirectChannel` in `common/Channel`).
//!
//! Cloning shares the same underlying data, like copying the C++ `shared_ptr<Data>`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::channel::{Channel, ChannelType};

/// Identifies a listener, for [`IndirectChannel::unsubscribe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IndirectSubscription(u64);

type Listener = Arc<dyn Fn() + Send + Sync>;

struct Data<Img, Set> {
    channel: Mutex<Arc<Channel<Img, Set>>>,
    ty: ChannelType,
    changed: Mutex<Vec<(IndirectSubscription, Listener)>>,
    next_subscription: AtomicU64,
}

/// A handle to a channel that may be replaced (`channelChanged` tells listeners).
pub struct IndirectChannel<Img, Set> {
    data: Arc<Data<Img, Set>>,
}

impl<Img, Set> Clone for IndirectChannel<Img, Set> {
    fn clone(&self) -> Self {
        Self {
            data: Arc::clone(&self.data),
        }
    }
}

impl<Img, Set> std::fmt::Debug for IndirectChannel<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndirectChannel")
            .field("type", &self.data.ty)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> IndirectChannel<Img, Set> {
    /// Wraps `channel`. With [`ChannelType::Direct`] the channel can never be replaced and the
    /// type is the channel's own.
    pub fn new(channel: Arc<Channel<Img, Set>>, ty: ChannelType) -> Self {
        Self {
            data: Arc::new(Data {
                channel: Mutex::new(channel),
                ty,
                changed: Mutex::new(Vec::new()),
                next_subscription: AtomicU64::new(0),
            }),
        }
    }

    /// The current channel.
    pub fn get(&self) -> Arc<Channel<Img, Set>> {
        Arc::clone(
            &self
                .data
                .channel
                .lock()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// Replaces the channel and tells the listeners. Not allowed for [`ChannelType::Direct`]
    /// (the C++ asserts); in release builds it replaces anyway, like the C++.
    pub fn reset(&self, channel: Arc<Channel<Img, Set>>) {
        debug_assert!(self.data.ty != ChannelType::Direct);
        *self
            .data
            .channel
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = channel;

        // Copy the list so a listener may subscribe or unsubscribe, and no lock is held.
        let listeners: Vec<Listener> = self
            .data
            .changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(_, listener)| Arc::clone(listener))
            .collect();
        for listener in listeners {
            listener();
        }
    }

    /// Calls `listener` whenever [`Self::reset`] replaced the channel (`getChannelChanged`).
    pub fn subscribe(&self, listener: impl Fn() + Send + Sync + 'static) -> IndirectSubscription {
        let id = IndirectSubscription(self.data.next_subscription.fetch_add(1, Ordering::Relaxed));
        self.data
            .changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, Arc::new(listener)));
        id
    }

    /// Removes a listener. Returns whether it was registered.
    pub fn unsubscribe(&self, id: IndirectSubscription) -> bool {
        let mut listeners = self
            .data
            .changed
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = listeners.len();
        listeners.retain(|(other, _)| *other != id);
        listeners.len() != before
    }

    /// The type: the current channel's for [`ChannelType::Direct`], else the one given.
    pub fn channel_type(&self) -> ChannelType {
        if self.data.ty == ChannelType::Direct {
            self.get().channel_type()
        } else {
            self.data.ty
        }
    }
}
