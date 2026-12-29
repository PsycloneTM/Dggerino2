// SPDX-License-Identifier: MIT
//! Message, Channel, message elements, flags, colours, links, emotes (data only, no painting).
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-103.

pub mod channel;
pub mod channel_chatters;
pub mod channel_helpers;
pub mod chatter_set;
pub mod color;
pub mod common;
pub mod display_badge;
pub mod element;
pub mod element_flags;
pub mod emote;
pub mod enums;
pub mod flags;
pub mod font_style;
pub mod image_url;
pub mod indirect_channel;
pub mod limited_queue;
pub mod link;
mod lru;
pub mod message;
pub mod message_builder;
pub mod message_similarity;
pub mod message_sink;
pub mod message_thread;
pub mod provider_id;
pub mod selection;
pub mod signal_vector;
pub mod vector_message_sink;
