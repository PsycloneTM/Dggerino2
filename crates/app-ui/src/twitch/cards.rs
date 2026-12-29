// SPDX-License-Identifier: MIT
//! Asks Twitch and others about the user of a user card. Ports the requests of
//! `UserInfoPopup::updateUserData` and `loadSevenTVAvatar`. Owner: WP-410.

use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

use emote_providers::ivr;
use emote_providers::seventv::Platform;
use twitch_helix::{ChannelFollowers, User};

use super::{Chat, ServerChannel, Twitch, TwitchUpdate};

/// What a card asks for.
pub(crate) struct CardRequest {
    /// Comes back with every answer, as the card may show someone else by then.
    pub(crate) card: u64,
    /// A name, or `id:` and an ID.
    pub(crate) user: String,
    /// The channel that the card is about, unless it is one like `/whispers`.
    pub(crate) channel: Option<Arc<ServerChannel>>,
    pub(crate) pronouns: bool,
    pub(crate) seventv: bool,
}

/// Something that a card learned.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum CardFact {
    /// `None` if there is no such user.
    User(Option<Box<User>>),
    Followers(i64),
    /// How many watch, if the user is live.
    Live(Option<i64>),
    Subscription(String),
    /// Since when the user follows the channel, as Twitch writes it.
    Following(String),
    /// Empty if the user set none.
    Pronouns(String),
    /// The user's ID at 7TV and the address of their picture there.
    Seventv {
        id: String,
        avatar: String,
    },
    /// Blocking or unblocking the user ended.
    BlockChanged,
}

impl Twitch {
    /// Asks for everything about a card's user. Nothing happens before [`Self::connect`].
    pub(crate) fn ask_for_card(&self, request: CardRequest) {
        let Some(runtime) = self
            .runtime
            .as_ref()
            .filter(|_| self.connected.load(Relaxed))
        else {
            return;
        };
        let (server, pronouns) = (self.server.clone(), self.pronouns.clone());
        let updates = self.updates.clone();
        let card = request.card;
        let tell = move |fact| {
            // The window is gone only while shutting down.
            let _ = updates.send(TwitchUpdate::Card(card, fact));
        };
        runtime.spawn(async move {
            let helix = server.helix();
            let user = match request.user.strip_prefix("id:") {
                Some(id) => helix.get_user_by_id(id).await,
                None => helix.get_user_by_name(&request.user).await,
            };
            let user = match user {
                Ok(user) => user,
                Err(error) => {
                    tracing::debug!(target: "twitch", "can't fetch a user: {error}");
                    return tell(CardFact::User(None));
                }
            };
            tell(CardFact::User(Some(Box::new(user.clone()))));
            let followers = async {
                match helix.get_channel_followers(&user.id, "").await {
                    Ok(ChannelFollowers { total, .. }) => tell(CardFact::Followers(total)),
                    Err(error) => {
                        tracing::warn!(target: "twitch", "can't count followers: {error}");
                    }
                }
            };
            let stream = async {
                match helix.get_stream_by_id(&user.id).await {
                    Ok(stream) => {
                        tell(CardFact::Live(stream.map(|stream| stream.viewer_count)));
                    }
                    Err(error) => {
                        tracing::warn!(target: "twitch", "can't fetch a user's stream: {error}");
                    }
                }
            };
            let in_channel = async {
                let Some(channel) = &request.channel else {
                    return;
                };
                let (network, api) = (server.network(), ivr::API_URL);
                let subage = ivr::subage(network, api, &user.login, channel.name()).await;
                if let Some(subage) = subage {
                    tell(CardFact::Subscription(subage.line()));
                }
            };
            let following = async {
                // only moderators may know
                let channel = request.channel.as_ref();
                let Some(channel) = channel.filter(|channel| channel.channel().has_mod_rights())
                else {
                    return;
                };
                let room = channel.room_id();
                match helix.get_channel_followers(&room, &user.id).await {
                    Ok(ChannelFollowers {
                        follower: Some(follower),
                        ..
                    }) => tell(CardFact::Following(follower.followed_at)),
                    Ok(_) => {}
                    Err(error) => {
                        tracing::warn!(target: "twitch", "can't fetch a follow: {error}");
                    }
                }
            };
            let own_pronouns = async {
                if !request.pronouns {
                    return;
                }
                let mut found = pronouns.of_user(&user.login).await;
                if found.is_none() {
                    // the choices may be missing still
                    pronouns.load().await;
                    found = pronouns.of_user(&user.login).await;
                }
                tell(CardFact::Pronouns(found.unwrap_or_default()));
            };
            let seventv = async {
                if !request.seventv {
                    return;
                }
                let providers = server.providers();
                let found = providers.seventv_avatar(Platform::Twitch, &user.id).await;
                if let Some((id, avatar)) = found {
                    tell(CardFact::Seventv { id, avatar });
                }
            };
            tokio::join!(
                followers,
                stream,
                in_channel,
                following,
                own_pronouns,
                seventv
            );
        });
    }

    /// Asks 7TV for the picture of the Kick user with this ID, for card number `card`.
    pub(crate) fn ask_for_kick_picture(&self, card: u64, user_id: u64) {
        let Some(runtime) = self
            .runtime
            .as_ref()
            .filter(|_| self.connected.load(Relaxed))
        else {
            return;
        };
        let (updates, server) = (self.updates.clone(), self.server.clone());
        runtime.spawn(async move {
            let providers = server.providers();
            let id = user_id.to_string();
            if let Some((id, avatar)) = providers.seventv_avatar(Platform::Kick, &id).await {
                let fact = CardFact::Seventv { id, avatar };
                // Fails only if the window is gone.
                let _ = updates.send(TwitchUpdate::Card(card, fact));
            }
        });
    }

    /// Blocks the user of a card, or unblocks them. `said_in` is told how that went.
    pub(crate) fn set_blocked(&self, card: u64, said_in: &Chat, user: &User, block: bool) {
        let updates = self.updates.clone();
        let place = said_in.place();
        self.server
            .set_blocked(&place, &user.id, &user.login, block, move || {
                let _ = updates.send(TwitchUpdate::Card(card, CardFact::BlockChanged));
            });
    }
}
