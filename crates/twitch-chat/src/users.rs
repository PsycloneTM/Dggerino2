// SPDX-License-Identifier: MIT
//! Names and pictures of Twitch users by ID. Ported from `src/providers/twitch/TwitchUsers.cpp`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use twitch_helix::Helix;

use crate::message_builder::TwitchUser;

/// How long to wait for more IDs before asking.
const BATCH_DELAY: Duration = Duration::from_millis(250);
/// How many users Twitch tells about at once.
const BATCH_SIZE: usize = 100;

/// The users that were asked for.
#[derive(Debug, Default)]
pub struct TwitchUsers {
    state: Mutex<State>,
    wanted: Notify,
}

#[derive(Debug, Default)]
struct State {
    known: HashMap<String, TwitchUser>,
    unresolved: Vec<String>,
}

impl TwitchUsers {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What is known about a user. That is nothing at first, but it is loaded then (`resolveID`).
    pub fn get(&self, id: &str) -> TwitchUser {
        let mut state = self.state();
        if let Some(user) = state.known.get(id) {
            return user.clone();
        }
        state.known.insert(id.to_owned(), TwitchUser::default());
        if !id.is_empty() {
            state.unresolved.push(id.to_owned());
            self.wanted.notify_one();
        }
        TwitchUser::default()
    }

    /// Loads users as they are asked for, until it is dropped. A user who can't be loaded stays
    /// unknown.
    pub async fn run(&self, helix: &Helix) {
        loop {
            self.wanted.notified().await;
            tokio::time::sleep(BATCH_DELAY).await;
            loop {
                let ids: Vec<String> = {
                    let mut state = self.state();
                    let count = state.unresolved.len().min(BATCH_SIZE);
                    state.unresolved.drain(..count).collect()
                };
                if ids.is_empty() {
                    break;
                }
                let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
                let users = match helix.fetch_users(&ids, &[]).await {
                    Ok(users) => users,
                    Err(error) => {
                        tracing::warn!(target: "twitch", "failed to load users: {error}");
                        continue;
                    }
                };
                let mut state = self.state();
                for user in users {
                    let known = TwitchUser {
                        name: user.login,
                        display_name: user.display_name,
                        profile_picture_url: user.profile_image_url,
                    };
                    state.known.insert(user.id, known);
                }
            }
        }
    }
}
