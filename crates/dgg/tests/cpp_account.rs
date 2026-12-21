// SPDX-License-Identifier: MIT
//! Case-for-case port of `tests/src/DggAccount.cpp`.

// helpers outside #[test] functions are test code too
#![allow(clippy::unwrap_used, clippy::expect_used)]

use dgg::{DggAccount, DggAccountData};

#[test]
fn default_is_anonymous_guest() {
    let account = DggAccount::new(&DggAccountData::default());
    assert!(account.is_anonymous());
    assert!(account.login_key().is_empty());
}

#[test]
fn constructed_from_data() {
    let account = DggAccount::new(&DggAccountData {
        username: "Cyclone".into(),
        user_id: 42,
        login_key: "k".into(),
    });
    assert!(!account.is_anonymous());
    assert_eq!(account.username(), "cyclone");
    assert_eq!(account.user_id(), 42);
    assert_eq!(account.to_string(), "cyclone");
    assert_eq!(account.login_key(), "k");
}
