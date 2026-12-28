// SPDX-License-Identifier: MIT
//! Twitch EventSub: what moderators and AutoMod do in a channel. Ported from
//! `lib/twitch-eventsub-ws` and `src/providers/twitch/eventsub`, whose messages are built in
//! `twitch-chat`.

pub mod controller;
pub mod events;

pub use controller::{EventSub, Notification, SubscriptionApi, SubscriptionHandle};
pub use controller::{SubscribeError, SubscriptionRequest};
pub use events::{Event, EventKind};
