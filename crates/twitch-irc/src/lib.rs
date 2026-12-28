// SPDX-License-Identifier: MIT
//! Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-401.
//!
//! Ported so far: the IRC line parser and the Twitch tag parsers. The connection, the
//! read-connection pool and the message handler are still to come.
//!
//! `chat-net` is a dependency (WP-102 done); it will be used by the connection.
#[allow(unused_imports)]
use chat_net::WebSocketPool as _;

pub mod badge;
pub mod message;
pub mod tags;

pub use badge::TwitchBadge;
pub use message::{IrcMessage, ParseError, Prefix, Tags};
pub use tags::{
    TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag, parse_badge_tag,
    parse_twitch_occurrences,
};
