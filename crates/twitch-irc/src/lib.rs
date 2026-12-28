// SPDX-License-Identifier: MIT
//! Twitch IRC client (replaces libcommuni), tag parsing, read-connection pool, `IrcMessageHandler`.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-401.
//!
//! Ported so far: the IRC line parser, the Twitch tag parsers and the connection. The
//! read-connection pool and the message handler are still to come.

pub mod badge;
pub mod connection;
pub mod message;
pub mod tags;

pub use badge::TwitchBadge;
pub use connection::{ConnectionEvent, IrcConnection};
pub use message::{IrcMessage, ParseError, Prefix, Tags};
pub use tags::{
    TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag, parse_badge_tag,
    parse_twitch_occurrences,
};
