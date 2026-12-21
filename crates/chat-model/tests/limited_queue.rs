// SPDX-License-Identifier: MIT
//! from tests/src/LimitedQueue.cpp
//!
//! The C++ `replaceItem`/`find` take a needle value; the Rust ones take a predicate, so a needle
//! `n` is written `|x| *x == n`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_model::limited_queue::LimitedQueue;

fn filled(limit: usize, items: &[i32]) -> LimitedQueue<i32> {
    let queue = LimitedQueue::new(limit);
    for item in items {
        queue.push_back(*item);
    }
    queue
}

// TEST(LimitedQueue, PushBack)
#[test]
fn limited_queue_push_back() {
    let queue = LimitedQueue::new(5);
    assert!(queue.is_empty());

    // `pushBack` returns whether an item was evicted, and which
    assert_eq!(queue.push_back(1), None);
    assert_eq!(queue.push_back(2), None);
    assert!(!queue.is_empty());

    let snapshot1 = queue.snapshot();
    assert_eq!(snapshot1, [1, 2], "first snapshot");

    assert_eq!(queue.push_back(3), None);
    assert_eq!(queue.push_back(4), None);
    // snapshot should be the same
    assert_eq!(snapshot1, [1, 2], "first snapshot same 1");

    assert_eq!(queue.push_back(5), None);
    assert_eq!(queue.push_back(6), Some(1));
    assert_eq!(snapshot1, [1, 2], "first snapshot same 2");

    let snapshot2 = queue.snapshot();
    assert_eq!(snapshot2, [2, 3, 4, 5, 6], "second snapshot");
    assert_eq!(snapshot1, [1, 2], "first snapshot same 3");
}

// TEST(LimitedQueue, PushFront)
#[test]
fn limited_queue_push_front() {
    let queue = filled(5, &[1, 2, 3]);

    let pushed = queue.push_front(&[4, 5, 6, 7, 8]);
    assert_eq!(queue.snapshot(), [7, 8, 1, 2, 3], "first snapshot");
    assert_eq!(pushed, [7, 8]);

    let pushed2 = queue.push_front(&[9, 10, 11]);
    assert_eq!(pushed2.len(), 0);
}

// TEST(LimitedQueue, ReplaceItem)
#[test]
fn limited_queue_replace_item() {
    let queue = filled(10, &[1, 2, 3, 4, 5, 6]);

    // replaceItem(2, 10): replace the item equal to 2
    assert_eq!(queue.replace_where(|x| *x == 2, 10), Some(1));
    // replaceItem(7, 11): not found (-1)
    assert_eq!(queue.replace_where(|x| *x == 7, 11), None);

    // replaceItem(size_t(0), 9, &prev)
    assert_eq!(queue.replace_at(0, 9), Some(1));
    // replaceItem(size_t(6), 4): out of range
    assert_eq!(queue.replace_at(6, 4), None);

    // correct hint
    assert_eq!(queue.replace_with_hint(3, |x| *x == 4, 11), Some(3));
    // incorrect hints
    assert_eq!(queue.replace_with_hint(5, |x| *x == 11, 12), Some(3));
    assert_eq!(queue.replace_with_hint(0, |x| *x == 12, 13), Some(3));
    // oob hint
    assert_eq!(queue.replace_with_hint(42, |x| *x == 13, 14), Some(3));
    // bad needle
    assert_eq!(queue.replace_with_hint(0, |x| *x == 15, 16), None);

    assert_eq!(queue.snapshot(), [9, 10, 3, 14, 5, 6], "first snapshot");
}

// TEST(LimitedQueue, Find)
#[test]
fn limited_queue_find() {
    let queue = filled(10, &[1, 2, 3, 4, 5, 6]);

    // without hint
    assert_eq!(queue.find(|i| *i == 0), None);
    assert_eq!(queue.find(|i| *i == 1), Some(1));
    assert_eq!(queue.find(|i| *i == 2), Some(2));
    assert_eq!(queue.find(|i| *i == 6), Some(6));
    assert_eq!(queue.find(|i| *i == 7), None);
    assert_eq!(queue.find(|i| *i > 6), None);
    assert_eq!(queue.find(|i| *i <= 0), None);

    // with hint
    assert_eq!(queue.find_with_hint(0, |i| *i == 0), None);
    // correct hint
    assert_eq!(queue.find_with_hint(0, |i| *i == 1), Some((0, 1)));
    assert_eq!(queue.find_with_hint(1, |i| *i == 2), Some((1, 2)));
    // incorrect hint
    assert_eq!(queue.find_with_hint(1, |i| *i == 1), Some((0, 1)));
    assert_eq!(queue.find_with_hint(5, |i| *i == 6), Some((5, 6)));
    // oob hint
    assert_eq!(queue.find_with_hint(6, |i| *i == 3), Some((2, 3)));
    // non-existent items
    assert_eq!(queue.find_with_hint(42, |i| *i == 7), None);
    assert_eq!(queue.find_with_hint(0, |i| *i > 6), None);
    assert_eq!(queue.find_with_hint(0, |i| *i <= 0), None);
}

// TEST(LimitedQueue, LastN)
#[test]
fn limited_queue_last_n() {
    let queue = filled(10, &[1, 2, 3, 4, 5, 6]);

    assert_eq!(queue.last_n(0), Vec::<i32>::new(), "no item");
    assert_eq!(queue.last_n(1), [6], "one item");
    assert_eq!(queue.last_n(2), [5, 6], "two items");
    assert_eq!(queue.last_n(6), [1, 2, 3, 4, 5, 6], "all items");
    assert_eq!(queue.last_n(7), [1, 2, 3, 4, 5, 6], "all items");
    assert_eq!(queue.last_n(12), [1, 2, 3, 4, 5, 6], "all items");

    let empty: LimitedQueue<i32> = LimitedQueue::new(10);
    for n in [0, 1, 2, 6] {
        assert_eq!(empty.last_n(n), Vec::<i32>::new(), "empty");
    }
}

// TEST(LimitedQueue, FirstN)
#[test]
fn limited_queue_first_n() {
    let queue = filled(10, &[1, 2, 3, 4, 5, 6]);

    assert_eq!(queue.first_n(0), Vec::<i32>::new(), "no item");
    assert_eq!(queue.first_n(1), [1], "one item");
    assert_eq!(queue.first_n(2), [1, 2], "two items");
    assert_eq!(queue.first_n(6), [1, 2, 3, 4, 5, 6], "all items");
    assert_eq!(queue.first_n(7), [1, 2, 3, 4, 5, 6], "all items");
    assert_eq!(queue.first_n(12), [1, 2, 3, 4, 5, 6], "all items");

    let empty: LimitedQueue<i32> = LimitedQueue::new(10);
    for n in [0, 1, 2, 6] {
        assert_eq!(empty.first_n(n), Vec::<i32>::new(), "empty");
    }
}
