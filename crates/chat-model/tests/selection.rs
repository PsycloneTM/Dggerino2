// SPDX-License-Identifier: MIT
//! from tests/src/Selection.cpp
//!
//! `SelectionItem{a, b}` in the C++ is `{messageIndex, charIndex}`, as `SelectionItem::new` here.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_model::selection::{Selection, SelectionItem};

fn item(message_index: usize, char_index: usize) -> SelectionItem {
    SelectionItem::new(message_index, char_index)
}

fn sel(start: (usize, usize), end: (usize, usize)) -> Selection {
    Selection::new(item(start.0, start.1), item(end.0, end.1))
}

// TEST(Selection, SelectionItemEmpty)
#[test]
fn selection_selection_item_empty() {
    let a = SelectionItem::default();
    assert_eq!(a.char_index, 0);
    assert_eq!(a.message_index, 0);
}

// TEST(Selection, SelectionItemLt)
#[test]
fn selection_selection_item_lt() {
    let a = item(1, 5);
    assert!(a >= a);
    assert!(!(a < a));
    let b = item(1, 10);
    assert!(a < b);
    let c = item(20, 0);
    assert!(a < c);
}

// TEST(Selection, SelectionItemGt)
#[test]
fn selection_selection_item_gt() {
    let a = item(20, 0);
    assert!(!(a > a));
    let b = item(1, 5);
    assert!(a > b);
    let c = item(1, 10);
    assert!(a > c);
}

// TEST(Selection, SelectionItemEq)
#[test]
fn selection_selection_item_eq() {
    let a = item(1, 2);
    let b = item(1, 2);
    assert_eq!(a, b);
    assert!(!(a != b));

    let c = item(2, 1);
    let d = item(1, 0);
    assert_ne!(a, d);
    assert!(!(a == c));
}

// TEST(Selection, SelectionEmpty)
#[test]
fn selection_selection_empty() {
    assert!(Selection::default().is_empty());
}

// TEST(Selection, SelectionEq)
#[test]
fn selection_selection_eq() {
    let a = sel((5, 5), (10, 10));
    let b = sel((5, 5), (10, 10));
    assert_eq!(a, b);
    assert!(!(a != b));

    let c = sel((15, 15), (5, 5));
    let d = sel((10, 10), (5, 5));
    assert_ne!(a, d);
    assert!(!(a == c));
}

// TEST(Selection, SelectionMinMax)
#[test]
fn selection_selection_min_max() {
    let a = sel((1, 1), (1, 2));
    assert_eq!(a.selection_min, a.start);
    assert_eq!(a.selection_max, a.end);

    let b = sel((2, 0), (1, 10));
    assert_eq!(b.selection_min, b.end);
    assert_eq!(b.selection_max, b.start);
}

// TEST(Selection, SelectionUnion)
#[test]
fn selection_selection_union() {
    {
        let a = sel((1, 1), (1, 10));
        let b = sel((1, 20), (1, 30));
        let ab = a.union(&b);
        assert_eq!(ab.start, a.start);
        assert_eq!(ab.end, b.end);
    }
    {
        let a = sel((10, 0), (5, 50));
        let b = sel((20, 0), (25, 25));
        let ab = a.union(&b);
        assert_eq!(ab.start, a.end);
        assert_eq!(ab.end, b.end);
    }
    {
        let a = sel((3, 3), (2, 1));
        let b = sel((1, 0), (1, 10));
        let ab = a.union(&b);
        assert_eq!(ab.start, b.start);
        assert_eq!(ab.end, a.start);

        let ba = b.union(&a);
        assert_eq!(ab, ba);
    }
}

// TEST(Selection, SelectionSingleMessage)
#[test]
fn selection_selection_single_message() {
    assert!(sel((1, 1), (1, 2)).is_single_message());
    assert!(!sel((1, 1), (2, 2)).is_single_message());
}

// TEST(Selection, ShiftMessageIndex)
#[test]
fn selection_shift_message_index() {
    let mut a = sel((100, 1), (200, 2));

    a.shift_message_index(10);
    assert_eq!(a.selection_min, a.start);
    assert_eq!(a.selection_min.char_index, 1);
    assert_eq!(a.selection_min.message_index, 90);
    assert_eq!(a.selection_max, a.end);
    assert_eq!(a.selection_max.char_index, 2);
    assert_eq!(a.selection_max.message_index, 190);

    a.shift_message_index(20);
    assert_eq!(a.selection_min, a.start);
    assert_eq!(a.selection_min.message_index, 70);
    assert_eq!(a.selection_max, a.end);
    assert_eq!(a.selection_max.message_index, 170);

    a.shift_message_index(180);
    assert_eq!(a.selection_min.message_index, 0);
    assert_eq!(a.selection_max.message_index, 0);
    assert_eq!(a.start.message_index, 0);
    assert_eq!(a.end.message_index, 0);
    assert_eq!(a.start.char_index, 0);
    assert_eq!(a.end.char_index, 0);
}
