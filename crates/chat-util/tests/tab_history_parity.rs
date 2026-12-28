// SPDX-License-Identifier: MIT
//! The 15 cases of `tests/src/TabHistory.cpp`, under their C++ names.

use chat_util::tab_history::TabHistory;

/// A history that visited `pages` in order.
fn visited<P: Copy + PartialEq>(pages: &[P]) -> TabHistory<P> {
    let mut history = TabHistory::new();
    let mut from = None;
    for &page in pages {
        history.record_navigation(from, Some(page));
        from = Some(page);
    }
    history
}

#[test]
fn record_navigation_builds_back_stack() {
    let mut history = TabHistory::new();
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_forward(), None);

    history.record_navigation(None, Some('a'));
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_forward(), None);

    history.record_navigation(Some('a'), Some('b'));
    assert!(history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_back(), Some('a'));
    assert_eq!(history.peek_forward(), None);
    assert_eq!(history.back_stack_most_recent_first(), ['a']);
}

#[test]
fn record_navigation_ignores_null_destination() {
    let mut history = TabHistory::new();
    history.record_navigation(Some('a'), None);
    assert!(!history.can_go_back());
}

#[test]
fn go_back_and_forward() {
    let mut history = visited(&['a', 'b', 'c']);
    assert_eq!(history.go_back(), Some('b'));
    assert!(history.can_go_forward());
    assert_eq!(history.peek_forward(), Some('c'));
    assert_eq!(history.go_forward(), Some('c'));
    assert!(!history.can_go_forward());
}

#[test]
fn record_navigation_clears_forward_stack() {
    let mut history = visited(&['a', 'b', 'c']);
    history.go_back();
    assert!(history.can_go_forward());
    history.record_navigation(Some('b'), Some('b'));
    assert!(!history.can_go_forward());
}

#[test]
fn remove_page() {
    let mut history = visited(&['a', 'b', 'c']);
    history.remove_page(&'a');
    assert_eq!(history.back_stack_most_recent_first(), ['b']);
    assert_eq!(history.peek_back(), Some('b'));
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_forward(), None);
}

#[test]
fn remove_page_updates_peek_entries() {
    let mut history = visited(&['a', 'b', 'c']);
    history.go_back();
    assert_eq!(history.peek_back(), Some('a'));
    assert_eq!(history.peek_forward(), Some('c'));
    history.remove_page(&'b');
    assert!(!history.can_go_back());
    assert_eq!(history.peek_forward(), Some('c'));
}

#[test]
fn discard_top_entries() {
    let mut history = visited(&['a', 'b', 'c']);
    history.go_back();
    history.discard_back_top();
    assert!(!history.can_go_back());
    assert_eq!(history.peek_forward(), Some('c'));
    history.discard_forward_top();
    assert!(!history.can_go_forward());
}

#[test]
fn trims_oldest_entries_at_capacity() {
    let pages: Vec<usize> = (0..52).collect();
    let stack = visited(&pages).back_stack_most_recent_first();
    assert_eq!(stack.len(), 49);
    assert_eq!(stack.first(), Some(&50));
    assert_eq!(stack.last(), Some(&2));
}

#[test]
fn record_navigation_seeds_from_on_empty_history() {
    let mut history = TabHistory::new();
    history.record_navigation(Some('a'), Some('b'));
    assert!(history.can_go_back());
    assert_eq!(history.peek_back(), Some('a'));
}

#[test]
fn go_back_and_forward_at_boundaries() {
    let mut history = visited(&['a']);
    assert_eq!(history.go_back(), None);
    assert_eq!(history.go_forward(), None);
    assert_eq!(history.peek_back(), None);
}

#[test]
fn discard_top_entries_at_boundaries() {
    let mut history = visited(&['a']);
    history.discard_back_top();
    history.discard_forward_top();
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
}

#[test]
fn remove_current_page_when_last_entry() {
    let mut history = visited(&['a']);
    history.remove_page(&'a');
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert!(history.back_stack_most_recent_first().is_empty());
}

#[test]
fn remove_current_page_when_not_last_entry() {
    let mut history = visited(&['a', 'b']);
    history.remove_page(&'b');
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_back(), None);
}

#[test]
fn remove_forward_page_does_not_move_current_index() {
    let mut history = visited(&['a', 'b', 'c']);
    history.go_back();
    history.remove_page(&'c');
    assert!(history.can_go_back());
    assert_eq!(history.peek_back(), Some('a'));
    assert!(!history.can_go_forward());
}

#[test]
fn remove_duplicate_pages() {
    let mut history = visited(&['a', 'b', 'a']);
    history.remove_page(&'a');
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
}
