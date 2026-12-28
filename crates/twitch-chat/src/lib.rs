// SPDX-License-Identifier: MIT
//! Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-403, WP-404, WP-409, WP-411.
//!
//! Ported so far: chat messages ([`message_builder`]) with highlights, ignores ([`ignores`]), replies
//! ([`replies`]), cheermotes ([`cheermotes`]), channel point rewards ([`rewards`]) and shared chat.
//!
//! `chat-net` is a dependency (WP-102 done); `NetworkClient` will be used once
//! WP-403/WP-404/WP-409/WP-411 are implemented.
#[allow(unused_imports)]
use chat_net::NetworkClient as _;

pub mod cheermotes;
pub mod ignores;
pub mod images;
pub mod message_builder;
pub mod replies;
pub mod rewards;
pub mod user_color;
