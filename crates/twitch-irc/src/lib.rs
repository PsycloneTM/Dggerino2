// SPDX-License-Identifier: MIT
//! Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-401.
//!
//! Ported so far: the IRC line parser, the Twitch tag parsers, the connection and
//! the read-connection pool. The message handler is still to come.

pub mod badge;
pub mod connection;
pub mod message;
pub mod pool;
pub mod tags;

pub use badge::twitch_badge;
pub use connection::{ConnectionEvent, IrcConnection};
pub use message::{IrcMessage, ParseError, Prefix, Tags};
pub use pool::{PoolEvent, ReadConnectionPool};
pub use tags::{
    TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag, parse_badge_tag,
    parse_twitch_occurrences,
};
