// SPDX-License-Identifier: MIT
//! Typed Twitch Helix REST client with error mapping.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-402.
mod api;
mod client;
mod error;
mod json;
mod types;

pub use api::{AnnouncementColor, SendMessage};
pub use client::Helix;
pub use error::{ErrorKind, HelixError};
pub use json::FromJson;
pub use types::*;
