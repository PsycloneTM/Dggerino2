// SPDX-License-Identifier: MIT
//! A reply thread (port of `messages/MessageThread`).
//!
//! The thread owns its root message and weak references to the replies; every reply holds an
//! `Arc` to the thread, so the thread lives as long as any reply does. The state that the C++
//! mutates through a shared pointer sits behind a mutex.

use std::sync::{Arc, Mutex, PoisonError, Weak};

use chat_util::debug_count::{self, DebugObject};

use crate::message::Message;

/// Whether the user (un)subscribed to a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadSubscription {
    /// Neither.
    #[default]
    None,
    /// Subscribed.
    Subscribed,
    /// The user unsubscribed manually.
    Unsubscribed,
}

type Listener = Arc<dyn Fn() + Send + Sync>;

struct State<Img, Set> {
    replies: Vec<Weak<Message<Img, Set>>>,
    subscription: ThreadSubscription,
}

/// A reply thread.
pub struct MessageThread<Img, Set> {
    root_message_id: String,
    root_message: Arc<Message<Img, Set>>,
    state: Mutex<State<Img, Set>>,
    subscription_updated: Mutex<Vec<Listener>>,
}

impl<Img, Set> std::fmt::Debug for MessageThread<Img, Set> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageThread")
            .field("root_id", &self.root_message_id)
            .finish_non_exhaustive()
    }
}

impl<Img, Set> MessageThread<Img, Set> {
    /// Creates a thread for `root_message`.
    pub fn new(root_message: Arc<Message<Img, Set>>) -> Self {
        debug_count::increase(DebugObject::MessageThread);
        Self {
            root_message_id: root_message.id.clone(),
            root_message,
            state: Mutex::new(State {
                replies: Vec::new(),
                subscription: ThreadSubscription::None,
            }),
            subscription_updated: Mutex::new(Vec::new()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State<Img, Set>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds a reply.
    pub fn add_to_thread(&self, message: &Arc<Message<Img, Set>>) {
        self.state().replies.push(Arc::downgrade(message));
    }

    /// Adds a reply given as a weak reference.
    pub fn add_weak_to_thread(&self, message: Weak<Message<Img, Set>>) {
        self.state().replies.push(message);
    }

    /// The number of replies that are still alive.
    pub fn live_count(&self) -> usize {
        self.state()
            .replies
            .iter()
            .filter(|reply| reply.strong_count() > 0)
            .count()
    }

    /// Like [`Self::live_count`], not counting `exclude`.
    pub fn live_count_excluding(&self, exclude: &Arc<Message<Img, Set>>) -> usize {
        self.state()
            .replies
            .iter()
            .filter_map(Weak::upgrade)
            .filter(|reply| !Arc::ptr_eq(reply, exclude))
            .count()
    }

    /// Whether the user is subscribed.
    pub fn subscribed(&self) -> bool {
        self.state().subscription == ThreadSubscription::Subscribed
    }

    /// Whether the user manually unsubscribed.
    pub fn unsubscribed(&self) -> bool {
        self.state().subscription == ThreadSubscription::Unsubscribed
    }

    /// Subscribes, notifying listeners if that is a change.
    pub fn mark_subscribed(&self) {
        self.set_subscription(ThreadSubscription::Subscribed);
    }

    /// Unsubscribes, notifying listeners if that is a change.
    pub fn mark_unsubscribed(&self) {
        self.set_subscription(ThreadSubscription::Unsubscribed);
    }

    fn set_subscription(&self, new: ThreadSubscription) {
        {
            let mut state = self.state();
            if state.subscription == new {
                return;
            }
            state.subscription = new;
        }
        let listeners: Vec<Listener> = self
            .subscription_updated
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        for listener in listeners {
            listener();
        }
    }

    /// Registers a listener for subscription changes (`subscriptionUpdated`).
    pub fn on_subscription_updated(&self, listener: impl Fn() + Send + Sync + 'static) {
        self.subscription_updated
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(Arc::new(listener));
    }

    /// The id of the root message.
    pub fn root_id(&self) -> &str {
        &self.root_message_id
    }

    /// The root message. (`Option` for parity with the C++ null check; it is always `Some`.)
    pub fn root(&self) -> Option<&Arc<Message<Img, Set>>> {
        Some(&self.root_message)
    }

    /// The replies, alive or not.
    pub fn replies(&self) -> Vec<Weak<Message<Img, Set>>> {
        self.state().replies.clone()
    }
}

impl<Img, Set> Drop for MessageThread<Img, Set> {
    fn drop(&mut self) {
        debug_count::decrease(DebugObject::MessageThread);
    }
}
