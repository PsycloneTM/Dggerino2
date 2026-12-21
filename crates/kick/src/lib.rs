// SPDX-License-Identifier: MIT
//! Kick provider: API, websocket, accounts, channel, emotes, badges, predictions, moderation commands.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-501.
//!
//! `chat-net` is a dependency (WP-102 done); `NetworkClient` and `WebSocketPool`
//! will be used once WP-501 is implemented.
#[allow(unused_imports)]
use chat_net::{NetworkClient as _, WebSocketPool as _};
