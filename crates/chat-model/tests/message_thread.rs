// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/MessageThread` has no C++ tests.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use chat_model::message::Message;
use chat_model::message_thread::MessageThread;

type Msg = Message<(), ()>;
type Thread = MessageThread<(), ()>;

fn message(id: &str) -> Arc<Msg> {
    let mut m = Msg::new();
    m.id = id.into();
    Arc::new(m)
}

fn thread() -> (Arc<Msg>, Thread) {
    let root = message("root");
    let thread = Thread::new(Arc::clone(&root));
    (root, thread)
}

#[test]
fn root_and_root_id() {
    let (root, thread) = thread();
    assert_eq!(thread.root_id(), "root");
    assert!(Arc::ptr_eq(thread.root().unwrap(), &root));
}

#[test]
fn starts_without_replies_or_subscription() {
    let (_root, thread) = thread();
    assert_eq!(thread.live_count(), 0);
    assert!(thread.replies().is_empty());
    assert!(!thread.subscribed());
    assert!(!thread.unsubscribed());
}

#[test]
fn replies_are_counted_while_alive() {
    let (_root, thread) = thread();
    let a = message("a");
    let b = message("b");
    thread.add_to_thread(&a);
    thread.add_to_thread(&b);
    assert_eq!(thread.live_count(), 2);

    drop(a);
    assert_eq!(thread.live_count(), 1);
    // dead replies stay in the list
    assert_eq!(thread.replies().len(), 2);
}

#[test]
fn replies_do_not_keep_messages_alive() {
    let (_root, thread) = thread();
    let a = message("a");
    thread.add_to_thread(&a);
    let weak = Arc::downgrade(&a);
    drop(a);
    assert!(weak.upgrade().is_none());
}

#[test]
fn weak_replies_can_be_added() {
    let (_root, thread) = thread();
    let a = message("a");
    thread.add_weak_to_thread(Arc::downgrade(&a));
    assert_eq!(thread.live_count(), 1);
}

#[test]
fn live_count_excluding_skips_the_given_message_only() {
    let (_root, thread) = thread();
    let a = message("a");
    let b = message("b");
    thread.add_to_thread(&a);
    thread.add_to_thread(&b);
    assert_eq!(thread.live_count_excluding(&a), 1);
    assert_eq!(thread.live_count_excluding(&message("unrelated")), 2);
    drop(b);
    assert_eq!(thread.live_count_excluding(&a), 0);
}

#[test]
fn mark_subscribed_and_unsubscribed_are_exclusive() {
    let (_root, thread) = thread();
    thread.mark_subscribed();
    assert!(thread.subscribed());
    assert!(!thread.unsubscribed());

    thread.mark_unsubscribed();
    assert!(!thread.subscribed());
    assert!(thread.unsubscribed());

    thread.mark_subscribed();
    assert!(thread.subscribed());
    assert!(!thread.unsubscribed());
}

#[test]
fn listeners_fire_on_change_only() {
    let (_root, thread) = thread();
    let fired = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&fired);
    thread.on_subscription_updated(move || {
        counter.fetch_add(1, Ordering::SeqCst);
    });

    thread.mark_subscribed();
    assert_eq!(fired.load(Ordering::SeqCst), 1);
    thread.mark_subscribed();
    assert_eq!(fired.load(Ordering::SeqCst), 1, "no change, no signal");
    thread.mark_unsubscribed();
    assert_eq!(fired.load(Ordering::SeqCst), 2);
    thread.mark_unsubscribed();
    assert_eq!(fired.load(Ordering::SeqCst), 2);
}

#[test]
fn every_listener_is_called() {
    let (_root, thread) = thread();
    let fired = Arc::new(AtomicUsize::new(0));
    for _ in 0..3 {
        let counter = Arc::clone(&fired);
        thread.on_subscription_updated(move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
    }
    thread.mark_subscribed();
    assert_eq!(fired.load(Ordering::SeqCst), 3);
}

#[test]
fn a_listener_may_query_the_thread() {
    // the state lock must not be held while listeners run
    let (_root, thread) = thread();
    let thread = Arc::new(thread);
    let seen = Arc::new(AtomicUsize::new(0));
    let (t, s) = (Arc::clone(&thread), Arc::clone(&seen));
    thread.on_subscription_updated(move || {
        if t.subscribed() {
            s.fetch_add(1, Ordering::SeqCst);
        }
    });
    thread.mark_subscribed();
    assert_eq!(seen.load(Ordering::SeqCst), 1);
}
