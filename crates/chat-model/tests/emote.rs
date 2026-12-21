// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/Emote` has no C++ tests (only `EmoteMap` and the cache helpers carry logic).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use chat_model::emote::{
    Emote, EmoteIdCache, EmoteMap, EmotePtr, cached_or_make_emote, cached_or_make_emote_by_id,
};

type E = Emote<u32>;

fn emote(name: &str, id: &str, images: u32) -> E {
    let mut e = Emote::new(name, images);
    e.id = id.into();
    e
}

fn map(emotes: Vec<E>) -> EmoteMap<u32> {
    EmoteMap(
        emotes
            .into_iter()
            .map(|e| (e.name.clone(), Arc::new(e)))
            .collect::<HashMap<_, _>>(),
    )
}

#[test]
fn new_leaves_everything_but_name_and_images_empty() {
    let e: E = Emote::new("Kappa", 7);
    assert_eq!(e.name.as_str(), "Kappa");
    assert_eq!(e.images, 7);
    assert!(e.tooltip.as_str().is_empty());
    assert!(e.home_page.as_str().is_empty());
    assert!(!e.zero_width);
    assert!(e.id.as_str().is_empty());
    assert!(e.author.as_str().is_empty());
    assert!(e.base_name.is_none());
    assert!(e.tags.is_empty());
}

#[test]
fn copy_string_is_the_name() {
    assert_eq!(emote("PogChamp", "1", 0).copy_string(), "PogChamp");
}

#[test]
fn equality_compares_home_page_name_tooltip_and_images_only() {
    let a = emote("A", "id-1", 1);
    let mut b = emote("A", "id-2", 1);
    b.zero_width = true;
    b.author = "someone".into();
    b.base_name = Some("Base".into());
    b.tags.push("tag".into());
    assert_eq!(
        a, b,
        "id, author, zero_width, base_name and tags are ignored"
    );

    let mut c = a.clone();
    c.home_page = "https://example.com".into();
    assert_ne!(a, c);
    let mut d = a.clone();
    d.tooltip = "tip".into();
    assert_ne!(a, d);
    assert_ne!(a, emote("A", "id-1", 2));
    assert_ne!(a, emote("B", "id-1", 1));
}

#[test]
fn find_emote_uses_a_matching_hint() {
    let m = map(vec![emote("A", "1", 0), emote("B", "2", 0)]);
    let (name, found) = m.find_emote("B", "2").unwrap();
    assert_eq!(name.as_str(), "B");
    assert_eq!(found.id.as_str(), "2");
}

#[test]
fn find_emote_scans_when_the_hint_is_wrong_missing_or_empty() {
    let m = map(vec![emote("A", "1", 0), emote("B", "2", 0)]);
    // the hint names an emote with another id
    assert_eq!(m.find_emote("A", "2").unwrap().0.as_str(), "B");
    // the hint names no emote
    assert_eq!(m.find_emote("Nope", "1").unwrap().0.as_str(), "A");
    // no hint
    assert_eq!(m.find_emote("", "2").unwrap().0.as_str(), "B");
}

#[test]
fn find_emote_returns_none_for_an_unknown_id() {
    let m = map(vec![emote("A", "1", 0)]);
    assert!(m.find_emote("A", "9").is_none());
    assert!(m.find_emote("", "9").is_none());
    assert!(EmoteMap::<u32>::default().find_emote("A", "1").is_none());
}

#[test]
fn cached_or_make_emote_reuses_an_equal_emote_of_the_same_name() {
    let existing: EmotePtr<u32> = Arc::new(emote("A", "1", 1));
    let cache = EmoteMap(HashMap::from([("A".into(), Arc::clone(&existing))]));
    let reused = cached_or_make_emote(emote("A", "other-id", 1), &cache);
    assert!(Arc::ptr_eq(&reused, &existing));
}

#[test]
fn cached_or_make_emote_makes_a_new_one_when_different_or_uncached() {
    let existing: EmotePtr<u32> = Arc::new(emote("A", "1", 1));
    let cache = EmoteMap(HashMap::from([("A".into(), Arc::clone(&existing))]));

    let changed = cached_or_make_emote(emote("A", "1", 2), &cache);
    assert!(!Arc::ptr_eq(&changed, &existing));
    assert_eq!(changed.images, 2);

    let other = cached_or_make_emote(emote("B", "2", 1), &cache);
    assert_eq!(other.name.as_str(), "B");
}

#[test]
fn cached_by_id_reuses_a_live_equal_emote() {
    let cache: EmoteIdCache<u32> = Mutex::new(HashMap::new());
    let id = "1".into();
    let first = cached_or_make_emote_by_id(emote("A", "1", 1), &cache, &id);
    let second = cached_or_make_emote_by_id(emote("A", "1", 1), &cache, &id);
    assert!(Arc::ptr_eq(&first, &second));
}

#[test]
fn cached_by_id_replaces_a_different_emote() {
    let cache: EmoteIdCache<u32> = Mutex::new(HashMap::new());
    let id = "1".into();
    let first = cached_or_make_emote_by_id(emote("A", "1", 1), &cache, &id);
    let second = cached_or_make_emote_by_id(emote("A", "1", 2), &cache, &id);
    assert!(!Arc::ptr_eq(&first, &second));
    // the cache now holds the new one
    let third = cached_or_make_emote_by_id(emote("A", "1", 2), &cache, &id);
    assert!(Arc::ptr_eq(&second, &third));
}

#[test]
fn cached_by_id_holds_emotes_weakly() {
    let cache: EmoteIdCache<u32> = Mutex::new(HashMap::new());
    let id = "1".into();
    let first = cached_or_make_emote_by_id(emote("A", "1", 1), &cache, &id);
    let weak = Arc::downgrade(&first);
    drop(first);
    assert!(
        weak.upgrade().is_none(),
        "the cache must not keep emotes alive"
    );
    let again = cached_or_make_emote_by_id(emote("A", "1", 1), &cache, &id);
    assert_eq!(again.images, 1);
}
