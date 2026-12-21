// SPDX-License-Identifier: MIT
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! `messages/Link` has no C++ tests.

use chat_model::link::{Link, LinkType};

const ALL: [LinkType; 15] = [
    LinkType::None,
    LinkType::Url,
    LinkType::UserInfo,
    LinkType::UserWhisper,
    LinkType::InsertText,
    LinkType::UserAction,
    LinkType::AutoModAllow,
    LinkType::AutoModDeny,
    LinkType::OpenAccountsPage,
    LinkType::JumpToChannel,
    LinkType::Reconnect,
    LinkType::CopyToClipboard,
    LinkType::ReplyToMessage,
    LinkType::ViewThread,
    LinkType::JumpToMessage,
];

#[test]
fn default_link_is_invalid_and_empty() {
    let link = Link::default();
    assert_eq!(link.kind, LinkType::None);
    assert!(link.value.is_empty());
    assert!(!link.is_valid());
    assert!(!link.is_url());
}

#[test]
fn only_none_is_invalid() {
    for kind in ALL {
        assert_eq!(
            Link::new(kind, "x").is_valid(),
            kind != LinkType::None,
            "{kind:?}"
        );
    }
}

#[test]
fn only_url_is_url() {
    for kind in ALL {
        assert_eq!(
            Link::new(kind, "x").is_url(),
            kind == LinkType::Url,
            "{kind:?}"
        );
    }
}

#[test]
fn new_keeps_kind_and_value_and_compares_by_both() {
    let link = Link::new(LinkType::Url, String::from("https://example.com"));
    assert_eq!(link.kind, LinkType::Url);
    assert_eq!(link.value, "https://example.com");
    assert_eq!(link, Link::new(LinkType::Url, "https://example.com"));
    assert_ne!(link, Link::new(LinkType::Url, "https://example.org"));
    assert_ne!(link, Link::new(LinkType::UserInfo, "https://example.com"));
}
