// SPDX-License-Identifier: MIT
//! from tests/src/SignalVector.cpp
//!
//! The C++ reads `vector.raw()` inside the handler; here the handler reads the published snapshot
//! and `get`, which is what `raw()` backs.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chat_model::signal_vector::{SignalVector, SignalVectorEvent};

fn contents(vector: &SignalVector<i32>) -> Vec<i32> {
    let mut out = Vec::new();
    vector.for_each(|item| out.push(*item));
    out
}

// TEST(SignalVector, InsertPublishesSnapshotBeforeNotification)
#[test]
fn signal_vector_insert_publishes_snapshot_before_notification() {
    let vector = Arc::new(SignalVector::<i32>::new());
    vector.append(1, None);
    vector.append(3, None);
    let previous = vector.read_only();
    let expected = vec![1, 2, 3];

    let notified = Arc::new(AtomicBool::new(false));
    let (v, flag, exp) = (Arc::clone(&vector), Arc::clone(&notified), expected.clone());
    vector.subscribe(move |event| {
        flag.store(true, Ordering::SeqCst);
        let SignalVectorEvent::Inserted { index, .. } = event else {
            panic!("expected an insert, got {event:?}");
        };
        assert_eq!(*index, 1);
        assert_eq!(contents(&v), exp);
        assert_eq!(*v.read_only(), exp);
    });

    vector.insert(2, Some(1), None);

    assert!(notified.load(Ordering::SeqCst));
    assert_eq!(*previous, vec![1, 3]);
}

// TEST(SignalVector, RemoveAtPublishesSnapshotBeforeNotification)
#[test]
fn signal_vector_remove_at_publishes_snapshot_before_notification() {
    let vector = Arc::new(SignalVector::<i32>::new());
    vector.append(1, None);
    vector.append(2, None);
    let previous = vector.read_only();
    let expected = vec![1];

    let notified = Arc::new(AtomicBool::new(false));
    let (v, flag, exp) = (Arc::clone(&vector), Arc::clone(&notified), expected.clone());
    vector.subscribe(move |event| {
        flag.store(true, Ordering::SeqCst);
        let SignalVectorEvent::Removed { index, .. } = event else {
            panic!("expected a removal, got {event:?}");
        };
        assert_eq!(*index, 1);
        assert_eq!(contents(&v), exp);
        assert_eq!(*v.read_only(), exp);
    });

    vector.remove_at(1, None);

    assert!(notified.load(Ordering::SeqCst));
    assert_eq!(*previous, vec![1, 2]);
}

// TEST(SignalVector, RemoveFirstMatchingPublishesSnapshotBeforeNotification)
#[test]
fn signal_vector_remove_first_matching_publishes_snapshot_before_notification() {
    let vector = Arc::new(SignalVector::<i32>::new());
    vector.append(1, None);
    vector.append(2, None);
    vector.append(3, None);
    let previous = vector.read_only();
    let expected = vec![1, 3];

    let notified = Arc::new(AtomicBool::new(false));
    let (v, flag, exp) = (Arc::clone(&vector), Arc::clone(&notified), expected.clone());
    vector.subscribe(move |event| {
        flag.store(true, Ordering::SeqCst);
        let SignalVectorEvent::Removed { index, .. } = event else {
            panic!("expected a removal, got {event:?}");
        };
        assert_eq!(*index, 1);
        assert_eq!(contents(&v), exp);
        assert_eq!(*v.read_only(), exp);
    });

    assert!(vector.remove_first_matching(|item| *item == 2, None));

    assert!(notified.load(Ordering::SeqCst));
    assert_eq!(*previous, vec![1, 2, 3]);
}
