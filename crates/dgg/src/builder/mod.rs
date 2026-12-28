// SPDX-License-Identifier: MIT
//! Builds the chat messages of the DGG room. Port of `DggMessageBuilder`
//! (`providers/dgg/DggMessageBuilder.{hpp,cpp}`), in steps:
//!
//! 1. [`text`]: the pure text helpers (nick words, chat-user spans, X handles, links, dollars).
//!
//! 2. [`words`]: the words of a message (emotes, emoji, names, links, text).
//!
//! 3. [`chat`]: chat lines, with badges and highlights.
//!
//! 4. [`combo`]: combo lines and their images.
//!
//! 5. [`system`]: system, reconnect and moderation lines.
//!
//! 6. [`death`]: death lines and the death icon.
//!
//! 7. [`event`]: site events and broadcasts.
//!
//! 8. [`xpost`], [`vestaboard`] (its picture is in [`board`]), [`pin`] and [`poll`].

pub mod board;
pub mod chat;
pub mod combo;
pub mod death;
pub mod event;
pub mod pin;
pub mod poll;
pub mod system;
pub mod text;
pub mod vestaboard;
pub mod words;
pub mod xpost;

pub use chat::make_chat_message;
pub use combo::make_combo_message;
pub use death::make_death_message;
pub use event::{make_broadcast_message, make_event_message};
pub use pin::{make_pin_banner_message, make_pin_message};
pub use poll::make_poll_message;
pub use system::{make_moderation_line, make_system_line};
pub use vestaboard::make_vestaboard_message;
pub use xpost::make_xpost_message;
