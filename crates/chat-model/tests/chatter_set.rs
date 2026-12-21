// SPDX-License-Identifier: MIT
//! from tests/src/ChatterSet.cpp
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use chat_model::chatter_set::ChatterSet;

// TEST(ChatterSet, insert)
#[test]
fn chatter_set_insert() {
    let mut set = ChatterSet::new();
    assert!(!set.contains("pajlada"));
    assert!(!set.contains("Pajlada"));

    set.add_recent_chatter("pajlada");
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    set.add_recent_chatter("pajlada");
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    set.add_recent_chatter("PAJLADA");
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));
}

// TEST(ChatterSet, MaxSize)
#[test]
fn chatter_set_max_size() {
    let mut set = ChatterSet::new();
    assert!(!set.contains("pajlada"));
    assert!(!set.contains("Pajlada"));

    set.add_recent_chatter("pajlada");
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    // After adding CHATTER_LIMIT-1 additional chatters, pajlada should still be in the set
    for i in 0..ChatterSet::CHATTER_LIMIT - 1 {
        set.add_recent_chatter(&i.to_string());
    }
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    // But adding one more chatter should bump pajlada out of the set
    set.add_recent_chatter("notpajlada");
    assert!(!set.contains("pajlada"));
    assert!(!set.contains("Pajlada"));
}

// TEST(ChatterSet, MaxSizeLastUsed)
#[test]
fn chatter_set_max_size_last_used() {
    let mut set = ChatterSet::new();
    assert!(!set.contains("pajlada"));
    assert!(!set.contains("Pajlada"));

    set.add_recent_chatter("pajlada");
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    // After adding CHATTER_LIMIT-1 additional chatters, pajlada should still be in the set
    for i in 0..ChatterSet::CHATTER_LIMIT - 1 {
        set.add_recent_chatter(&i.to_string());
    }
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));

    // Bump pajlada as a recent chatter
    set.add_recent_chatter("pajlada");

    // After another CHATTER_LIMIT-1 additional chatters, pajlada should still be there
    for i in 0..ChatterSet::CHATTER_LIMIT - 1 {
        set.add_recent_chatter(&format!("new-{i}"));
    }
    assert!(set.contains("pajlada"));
    assert!(set.contains("Pajlada"));
}
