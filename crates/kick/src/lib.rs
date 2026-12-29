// SPDX-License-Identifier: MIT
//! Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-501.
//!
//! Ported so far: the chat socket's frames ([`socket`]), the channel lookup ([`api`]) and the
//! chat and ban lines ([`builder`]). Nothing here opens a connection yet.

pub mod api;
pub mod builder;
pub mod socket;
mod time;
