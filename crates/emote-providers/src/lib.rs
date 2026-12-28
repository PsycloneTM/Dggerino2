// SPDX-License-Identifier: MIT
//! Emotes, badges and paints from BetterTTV, FrankerFaceZ and 7TV, for all chat platforms.
//!
//! [`EmoteProviders`] loads them and keeps what is the same everywhere. Channels keep their own
//! emotes, and change them with what [`ProviderEvent`]s tell.
//!
//! Also here: [`links`] tells what is behind a link, [`pronouns`] and [`ivr`] tell about users.

pub mod badges;
pub mod bttv;
mod bttv_events;
mod cache;
mod chatterino;
pub mod ffz;
pub mod images;
pub mod ivr;
pub mod links;
pub mod pronouns;
mod providers;
pub mod seventv;

pub use providers::{
    ChannelSubscriptions, EmoteProviders, FfzChannel, ProviderEvent, ProviderSettings,
    ProviderUrls, SeventvChannel,
};
