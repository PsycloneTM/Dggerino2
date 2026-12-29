// SPDX-License-Identifier: MIT
//! Asks Twitch for the channels that the user follows. Ports the requests of
//! `FollowedChannelsWindow.cpp`. Owner: WP-410.

use std::sync::atomic::Ordering::Relaxed;

use twitch_helix::{FollowedChannel, Stream};

use super::{Twitch, TwitchUpdate};

/// An answer for the followed channels window. The error is for the user.
#[derive(Debug)]
pub(crate) enum Followed {
    Channels(Result<Vec<FollowedChannel>, String>),
    /// Those that are live.
    Streams(Result<Vec<Stream>, String>),
}

impl Twitch {
    /// Asks for all channels that the user follows, or for those that are live. The answer comes
    /// as a [`TwitchUpdate::Followed`] with this number. Nothing happens before
    /// [`Self::connect`].
    pub(crate) fn ask_followed(&self, number: u64, live: bool) {
        let connected = self.connected.load(Relaxed);
        let Some(runtime) = self.runtime.as_ref().filter(|_| connected) else {
            return;
        };
        let (server, updates) = (self.server.clone(), self.updates.clone());
        runtime.spawn(async move {
            let (helix, user) = (server.helix(), server.user());
            let id = &user.user_id;
            let answer = if live {
                let mut all = Vec::new();
                let asked = helix.get_followed_streams(id, |page, _| all.extend(page));
                let asked = asked.await.map_err(|error| error.to_string());
                Followed::Streams(asked.map(|()| all))
            } else {
                let mut all = Vec::new();
                let asked = helix.get_followed_channels(id, |page, _| all.extend(page));
                let asked = asked.await.map_err(|error| error.to_string());
                Followed::Channels(asked.map(|()| all))
            };
            // The window is gone only while shutting down.
            let _ = updates.send(TwitchUpdate::Followed(number, answer));
        });
    }
}
