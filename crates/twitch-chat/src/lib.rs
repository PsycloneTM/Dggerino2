// SPDX-License-Identifier: MIT
//! Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-403, WP-404, WP-409, WP-411.
//!
//! Ported so far: plain chat messages ([`message_builder`]).
//!
//! `chat-net` is a dependency (WP-102 done); `NetworkClient` will be used once
//! WP-403/WP-404/WP-409/WP-411 are implemented.
#[allow(unused_imports)]
use chat_net::NetworkClient as _;

pub mod message_builder;
pub mod user_color;
