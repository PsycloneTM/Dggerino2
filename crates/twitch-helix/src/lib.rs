// SPDX-License-Identifier: MIT
//! Typed Twitch Helix REST client (about 78 methods), rate limiting, error mapping.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-402.
//!
//! `chat-net` is a dependency (WP-102 done); `NetworkClient` will be used for
//! the ~78 Helix API methods once WP-402 is implemented.
#[allow(unused_imports)]
use chat_net::NetworkClient as _;
