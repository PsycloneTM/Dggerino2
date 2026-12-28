// SPDX-License-Identifier: MIT
//! Twitch channel, accounts, badges, emotes, users, colours, channel-point rewards, built-in commands, live notifications.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-403, WP-404, WP-409, WP-411.
//!
//! [`server`] connects to Twitch, holds the open channels ([`channel`]) and loads what belongs to
//! them. [`handler`] reads the lines of a channel, and [`message_builder`] makes messages of them.
//! The application gives images, settings and the user's own data through [`host`].

pub mod accounts;
pub mod badges;
pub mod blocks;
pub mod channel;
pub mod channel_messages;
pub mod cheermotes;
pub mod emotes;
pub mod eventsub_messages;
pub mod handler;
pub mod history;
pub mod host;
pub mod ignores;
pub mod images;
pub mod message_builder;
pub mod names;
pub mod pubsub;
pub mod replies;
pub mod rewards;
pub mod server;
pub mod system_messages;
pub mod user_color;
pub mod user_notice;
pub mod users;
