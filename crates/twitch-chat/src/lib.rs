// SPDX-License-Identifier: MIT
//! Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-403, WP-404, WP-409, WP-411.
//!
//! Ported so far: accounts ([`accounts`]) and their blocked users ([`blocks`]) and emotes
//! ([`emotes`]); badges ([`badges`]); chat messages ([`message_builder`]) with highlights, ignores
//! ([`ignores`]), replies ([`replies`]), cheermotes ([`cheermotes`]), channel point rewards
//! ([`rewards`]) and shared chat; events such as subscriptions ([`user_notice`]); timeouts, deleted
//! messages and notices ([`system_messages`]). [`handler`] reads the lines of a channel.

pub mod accounts;
pub mod badges;
pub mod blocks;
pub mod cheermotes;
pub mod emotes;
pub mod handler;
pub mod ignores;
pub mod images;
pub mod message_builder;
pub mod replies;
pub mod rewards;
pub mod system_messages;
pub mod user_color;
pub mod user_notice;
pub mod users;
