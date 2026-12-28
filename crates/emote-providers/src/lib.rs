// SPDX-License-Identifier: MIT
//! Emotes, badges and paints from BetterTTV, FrankerFaceZ and 7TV, for all chat platforms.
//!
//! [`EmoteProviders`] loads them and keeps what is the same everywhere. Channels keep their own
//! emotes, and change them with what [`ProviderEvent`]s tell.
//!
//! Pronouns, link info, Chatterino badges and colours will come here too (WP-408).

pub mod badges;
pub mod bttv;
mod bttv_events;
mod cache;
pub mod ffz;
pub mod images;
mod providers;
pub mod seventv;

pub use providers::{
    ChannelSubscriptions, EmoteProviders, FfzChannel, ProviderEvent, ProviderSettings,
    ProviderUrls, SeventvChannel,
};
