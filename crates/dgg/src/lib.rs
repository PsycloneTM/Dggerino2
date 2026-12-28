// SPDX-License-Identifier: MIT
//! Destiny.gg provider: websocket chat, frames, manifests, flairs, stream status, messages, chat server.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owners: WP-106 (protocol and
//! data), WP-107 (messages and chat server).

pub mod account;
pub mod assets;
pub mod builder;
pub mod channel;
pub mod chat_server;
pub mod combo;
pub mod flairs;
pub mod frame;
mod json;
pub mod links;
pub mod live;
pub mod login;
pub mod manifest;
mod md5;
pub mod mentions;
pub mod message;
pub mod site;
pub mod site_images;
pub mod socket;
pub mod stream;
pub mod time;
pub mod user;

pub use account::{AccountManager, AddResponse, DggAccount, DggAccountData};
pub use assets::{DggAssets, EmoteAccess, NickStyle};
pub use channel::{DggChannel, DggChannelBackend, DggChannelEvent};
pub use chat_server::{
    DggChatHost, DggChatServer, DggChatServerEvent, DggEndpoints, DggRenderFactory, OutgoingAction,
};
pub use frame::{DggFrame, expand_history, parse_frame};
pub use live::{DggLiveEmbed, DggLiveEvent, DggLiveSocket, parse_live_embeds};
pub use login::{VERIFY_TIMEOUT, verify_login_key};
pub use manifest::{DggEmoteDef, DggFlairDef, DggImageRef, can_use_emote, nick_color_flair};
pub use message::{
    DggChatMessage, DggDeath, DggPin, DggPoll, DggPollEnd, DggPollVote, DggSiteEvent,
    DggSiteEventKind, DggVestaboard, DggVestaboardKind, DggXPost,
};
pub use site_images::SiteImages;
pub use socket::{
    DggEvent, DggWebSocket, DggWebSocketControl, is_plausible_login_key, reconnect_delay,
};
pub use stream::{DggLiveStream, DggStreamInfo, parse_stream_info, parse_stream_info_frame};
pub use user::{DggProfile, DggUser};
