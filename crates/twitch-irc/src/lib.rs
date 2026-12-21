// SPDX-License-Identifier: MIT
//! Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-401.
//!
//! `chat-net` is a dependency (WP-102 done); `WebSocketPool` will be used once
//! WP-401 is implemented.
#[allow(unused_imports)]
use chat_net::WebSocketPool as _;
