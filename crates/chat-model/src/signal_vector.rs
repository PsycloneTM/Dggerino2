// SPDX-License-Identifier: MIT
//! Change-notifying vector (port of `common/SignalVector.hpp`).
//!
//! Differences from the C++ (see DEVIATIONS.md):
//! - No GUI-thread assertions; the vector has its own locks and may be used from any thread.
//!   Listeners run on the calling thread, after the locks are released.
//! - The three pajlada signals become one listener type receiving a [`SignalVectorEvent`].
//! - The 100 ms debounced `delayedItemsChanged` needs a timer, which this runtime-free crate does
//!   not have. [`SignalVector::take_changed`] reports whether anything changed since the last call;
//!   the app layer polls or debounces it.

use std::cmp::Ordering;
use std::sync::atomic::Ordering as AtomicOrdering;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// Opaque id a caller can pass so its own listener can ignore events it caused.
pub type CallerId = usize;

/// What happened to the vector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalVectorEvent<T> {
    /// `item` was inserted at `index`.
    Inserted {
        /// The inserted item.
        item: T,
        /// Where it now is.
        index: usize,
        /// Who did it.
        caller: Option<CallerId>,
    },
    /// `item` was removed from `index`.
    Removed {
        /// The removed item.
        item: T,
        /// Where it was.
        index: usize,
        /// Who did it.
        caller: Option<CallerId>,
    },
    /// All items were removed.
    Cleared,
}

/// Identifies a registered listener, for [`SignalVector::unsubscribe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionId(u64);

type Listener<T> = Arc<dyn Fn(&SignalVectorEvent<T>) + Send + Sync>;
type Less<T> = Box<dyn Fn(&T, &T) -> bool + Send + Sync>;

/// A vector that tells listeners about changes and hands out cheap immutable snapshots.
pub struct SignalVector<T> {
    items: RwLock<Vec<T>>,
    read_only: RwLock<Arc<Vec<T>>>,
    less: Option<Less<T>>,
    listeners: Mutex<Vec<(SubscriptionId, Listener<T>)>>,
    next_id: AtomicU64,
    changed: AtomicBool,
}

impl<T> std::fmt::Debug for SignalVector<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignalVector")
            .field("sorted", &self.less.is_some())
            .finish_non_exhaustive()
    }
}

impl<T: Clone> Default for SignalVector<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Clone> SignalVector<T> {
    /// An unsorted vector.
    pub fn new() -> Self {
        Self {
            items: RwLock::new(Vec::new()),
            read_only: RwLock::new(Arc::new(Vec::new())),
            less: None,
            listeners: Mutex::new(Vec::new()),
            next_id: AtomicU64::new(0),
            changed: AtomicBool::new(false),
        }
    }

    /// A vector kept sorted by `less` ("a sorts before b"); insert indices are then ignored.
    pub fn sorted(less: impl Fn(&T, &T) -> bool + Send + Sync + 'static) -> Self {
        Self {
            less: Some(Box::new(less)),
            ..Self::new()
        }
    }

    /// Whether the vector keeps itself sorted.
    pub fn is_sorted(&self) -> bool {
        self.less.is_some()
    }

    /// An immutable snapshot that stays valid however the vector changes afterwards.
    pub fn read_only(&self) -> Arc<Vec<T>> {
        Arc::clone(
            &self
                .read_only
                .read()
                .unwrap_or_else(PoisonError::into_inner),
        )
    }

    /// Registers a listener and returns its id.
    pub fn subscribe(
        &self,
        listener: impl Fn(&SignalVectorEvent<T>) + Send + Sync + 'static,
    ) -> SubscriptionId {
        let id = SubscriptionId(self.next_id.fetch_add(1, AtomicOrdering::Relaxed));
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((id, Arc::new(listener)));
        id
    }

    /// Removes a listener. Returns whether it was registered.
    pub fn unsubscribe(&self, id: SubscriptionId) -> bool {
        let mut listeners = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let before = listeners.len();
        listeners.retain(|(other, _)| *other != id);
        listeners.len() != before
    }

    /// True once if anything changed since the last call (stand-in for `delayedItemsChanged`).
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, AtomicOrdering::AcqRel)
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.items
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// True if empty.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A copy of the item at `index`.
    pub fn get(&self, index: usize) -> Option<T> {
        self.items
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(index)
            .cloned()
    }

    /// Inserts `item` and returns its index. `index` of `None` (or past the end) appends; it is
    /// ignored for sorted vectors.
    pub fn insert(&self, item: T, index: Option<usize>, caller: Option<CallerId>) -> usize {
        let index = {
            let mut items = self.items.write().unwrap_or_else(PoisonError::into_inner);
            let index = match &self.less {
                Some(less) => items.partition_point(|existing| less(existing, &item)),
                None => index.map_or(items.len(), |i| i.min(items.len())),
            };
            items.insert(index, item.clone());
            self.publish(&items);
            index
        };
        self.notify(&SignalVectorEvent::Inserted {
            item,
            index,
            caller,
        });
        index
    }

    /// Appends `item`, returning its index (for sorted vectors, where it was placed).
    pub fn append(&self, item: T, caller: Option<CallerId>) -> usize {
        self.insert(item, None, caller)
    }

    /// Removes all items.
    pub fn clear(&self) {
        {
            let mut items = self.items.write().unwrap_or_else(PoisonError::into_inner);
            items.clear();
            self.publish(&items);
        }
        self.notify(&SignalVectorEvent::Cleared);
    }

    /// Removes and returns the item at `index`, if it exists.
    pub fn remove_at(&self, index: usize, caller: Option<CallerId>) -> Option<T> {
        let item = {
            let mut items = self.items.write().unwrap_or_else(PoisonError::into_inner);
            if index >= items.len() {
                return None;
            }
            let item = items.remove(index);
            self.publish(&items);
            item
        };
        self.notify(&SignalVectorEvent::Removed {
            item: item.clone(),
            index,
            caller,
        });
        Some(item)
    }

    /// Removes the first item for which `matcher` is true. Returns whether one was removed.
    pub fn remove_first_matching(
        &self,
        matcher: impl Fn(&T) -> bool,
        caller: Option<CallerId>,
    ) -> bool {
        let found = {
            let mut items = self.items.write().unwrap_or_else(PoisonError::into_inner);
            let Some(index) = items.iter().position(&matcher) else {
                return false;
            };
            let item = items.remove(index);
            self.publish(&items);
            (item, index)
        };
        self.notify(&SignalVectorEvent::Removed {
            item: found.0,
            index: found.1,
            caller,
        });
        true
    }

    /// Runs `f` on each item, in order, under a read lock (so `f` must not modify the vector).
    pub fn for_each(&self, mut f: impl FnMut(&T)) {
        self.items
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .for_each(&mut f);
    }

    /// Compares two items with the vector's ordering (`Equal` for an unsorted vector).
    pub fn compare(&self, a: &T, b: &T) -> Ordering {
        match &self.less {
            Some(less) if less(a, b) => Ordering::Less,
            Some(less) if less(b, a) => Ordering::Greater,
            _ => Ordering::Equal,
        }
    }

    fn publish(&self, items: &[T]) {
        *self
            .read_only
            .write()
            .unwrap_or_else(PoisonError::into_inner) = Arc::new(items.to_vec());
        self.changed.store(true, AtomicOrdering::Release);
    }

    fn notify(&self, event: &SignalVectorEvent<T>) {
        // Clone the list so listeners may (un)subscribe or touch the vector without deadlocking.
        let listeners: Vec<Listener<T>> = self
            .listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(_, listener)| Arc::clone(listener))
            .collect();
        for listener in listeners {
            listener(event);
        }
    }
}
