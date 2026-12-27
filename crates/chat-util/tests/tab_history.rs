// SPDX-License-Identifier: MIT
//! Focused regression coverage for the tab back/forward history (WP-301).

use chat_util::tab_history::{MAX_TAB_HISTORY_SIZE, TabHistory};

#[test]
fn a_new_history_has_no_navigation_targets() {
    let history = TabHistory::<&str>::new();
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_back(), None);
    assert_eq!(history.peek_forward(), None);
    assert!(history.back_stack_most_recent_first().is_empty());
}

#[test]
fn first_navigation_records_the_destination() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
    assert_eq!(history.peek_back(), None);
}

#[test]
fn the_source_is_recorded_when_history_was_empty() {
    let mut history = TabHistory::new();
    history.record_navigation(Some("a"), Some("b"));
    assert_eq!(history.go_back(), Some("a"));
    assert_eq!(history.go_forward(), Some("b"));
}

#[test]
fn later_sources_do_not_replace_the_current_history_entry() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("not-a"), Some("b"));
    assert_eq!(history.peek_back(), Some("a"));
}

#[test]
fn back_and_forward_visit_the_neighbouring_entries() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("a"), Some("b"));
    history.record_navigation(Some("b"), Some("c"));
    assert_eq!(history.go_back(), Some("b"));
    assert_eq!(history.go_back(), Some("a"));
    assert_eq!(history.go_forward(), Some("b"));
    assert_eq!(history.go_forward(), Some("c"));
    assert_eq!(history.go_forward(), None);
}

#[test]
fn recording_after_going_back_discards_the_forward_branch() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("a"), Some("b"));
    history.record_navigation(Some("b"), Some("c"));
    assert_eq!(history.go_back(), Some("b"));
    history.record_navigation(Some("b"), Some("d"));
    assert_eq!(history.peek_forward(), None);
    assert_eq!(history.go_back(), Some("b"));
}

#[test]
fn a_missing_destination_is_a_no_op() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("a"), Some("b"));
    assert_eq!(history.go_back(), Some("a"));
    history.record_navigation(Some("a"), None);
    assert_eq!(history.peek_forward(), Some("b"));
}

#[test]
fn peeking_does_not_move_the_current_entry() {
    let mut history = TabHistory::new();
    history.record_navigation(None, Some("a"));
    history.record_navigation(Some("a"), Some("b"));
    history.record_navigation(Some("b"), Some("c"));
    assert_eq!(history.peek_back(), Some("b"));
    assert_eq!(history.peek_back(), Some("b"));
    assert_eq!(history.peek_forward(), None);
    assert_eq!(history.go_back(), Some("b"));
    assert_eq!(history.peek_forward(), Some("c"));
}

#[test]
fn the_back_stack_is_most_recent_first() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c", "d"] {
        history.record_navigation(None, Some(page));
    }
    assert_eq!(history.back_stack_most_recent_first(), vec!["c", "b", "a"]);
}

#[test]
fn removing_a_page_before_current_keeps_the_current_page() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c"] {
        history.record_navigation(None, Some(page));
    }
    history.remove_page(&"b");
    assert_eq!(history.go_back(), Some("a"));
    assert_eq!(history.go_forward(), Some("c"));
}

#[test]
fn removing_the_current_last_page_selects_the_new_last_page() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c"] {
        history.record_navigation(None, Some(page));
    }
    history.remove_page(&"c");
    assert_eq!(history.go_back(), Some("a"));
    assert_eq!(history.go_forward(), Some("b"));
}

#[test]
fn removing_the_current_middle_page_selects_its_previous_page() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c"] {
        history.record_navigation(None, Some(page));
    }
    assert_eq!(history.go_back(), Some("b"));
    history.remove_page(&"b");
    assert_eq!(history.peek_back(), None);
    assert_eq!(history.go_forward(), Some("c"));
}

#[test]
fn removing_a_page_removes_all_of_its_occurrences() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "a", "b"] {
        history.record_navigation(None, Some(page));
    }
    history.remove_page(&"a");
    assert_eq!(history.back_stack_most_recent_first(), vec!["b"]);
    assert_eq!(history.go_back(), Some("b"));
}

#[test]
fn discarding_the_back_top_keeps_the_current_page() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c"] {
        history.record_navigation(None, Some(page));
    }
    history.discard_back_top();
    assert_eq!(history.back_stack_most_recent_first(), vec!["a"]);
    assert_eq!(history.go_back(), Some("a"));
}

#[test]
fn discarding_the_forward_top_removes_only_the_next_page() {
    let mut history = TabHistory::new();
    for page in ["a", "b", "c", "d"] {
        history.record_navigation(None, Some(page));
    }
    assert_eq!(history.go_back(), Some("c"));
    assert_eq!(history.go_back(), Some("b"));
    history.discard_forward_top();
    assert_eq!(history.go_forward(), Some("d"));
    assert_eq!(history.go_forward(), None);
}

#[test]
fn history_is_capped_at_the_configured_maximum() {
    let mut history = TabHistory::new();
    for page in 0..(MAX_TAB_HISTORY_SIZE + 10) {
        history.record_navigation(None, Some(page));
    }
    assert_eq!(
        history.back_stack_most_recent_first().len(),
        MAX_TAB_HISTORY_SIZE - 1
    );
    assert_eq!(history.go_back(), Some(MAX_TAB_HISTORY_SIZE + 8));
}

#[test]
fn discarding_entries_at_either_end_is_safe() {
    let mut history = TabHistory::<&str>::new();
    history.discard_back_top();
    history.discard_forward_top();
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());

    history.record_navigation(None, Some("a"));
    history.discard_back_top();
    history.discard_forward_top();
    assert!(!history.can_go_back());
    assert!(!history.can_go_forward());
}
