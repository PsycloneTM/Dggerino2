// SPDX-License-Identifier: MIT
//! Twitch EventSub websocket: serde payload structs (27 types), session and subscription management.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-405.
//!
//! `chat-net` is a dependency (WP-102 done); `WebSocketPool` will be used once
//! WP-405 is implemented.
#[allow(unused_imports)]
use chat_net::WebSocketPool as _;
