// SPDX-License-Identifier: MIT
//! Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-501.
//!
//! The chat socket's frames are in [`socket`], the channel lookup in [`api`], the lines in
//! [`builder`] and [`events`], predictions in [`prediction`] and the connection that reads chat in
//! [`client`]. [`account`] signs in and sends, [`moderation`] has the moderators' commands, and
//! [`worker`] runs both. [`send_limit`] says how fast messages may be sent, and [`user`] is what a
//! user card shows.

pub mod account;
pub mod api;
pub mod builder;
pub mod client;
pub mod events;
pub mod moderation;
pub mod prediction;
pub mod send_limit;
pub mod socket;
mod time;
pub mod user;
pub mod worker;
