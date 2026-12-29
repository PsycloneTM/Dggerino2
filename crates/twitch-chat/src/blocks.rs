// SPDX-License-Identifier: MIT
//! The users that the user blocked on Twitch. Ported from `src/providers/twitch/TwitchAccount.cpp`.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chat_util::backoff::ExponentialBackoff;
use twitch_helix::{Helix, HelixError};

/// The first delay before trying again.
const RETRY_DELAY: Duration = Duration::from_secs(5);

/// Blocked users.
#[derive(Debug, Default)]
pub struct Blocks {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    ids: HashSet<String>,
    logins: HashSet<String>,
}

impl Blocks {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the user with this ID is blocked.
    pub fn has_id(&self, user_id: &str) -> bool {
        self.state().ids.contains(user_id)
    }

    /// Whether the user with this name in lower case is blocked.
    pub fn has_login(&self, login: &str) -> bool {
        self.state().logins.contains(login)
    }

    /// The names of all blocked users, sorted.
    pub fn logins(&self) -> Vec<String> {
        let mut logins: Vec<_> = self.state().logins.iter().cloned().collect();
        logins.sort_unstable();
        logins
    }

    /// Forgets all, as nobody is logged in any more.
    pub fn clear(&self) {
        *self.state() = State::default();
    }

    fn add(&self, user_id: String, login: String) {
        let mut state = self.state();
        state.ids.insert(user_id);
        state.logins.insert(login);
    }

    /// Loads the blocked users of the account with this ID. It tries again until that works.
    pub async fn load(&self, helix: &Helix, account_id: &str) {
        let mut backoff = ExponentialBackoff::<5>::new(RETRY_DELAY);
        loop {
            self.clear();
            let loaded = helix.load_blocks(account_id, |page| {
                for user in page {
                    self.add(user.user_id, user.user_login);
                }
            });
            let Err(error) = loaded.await else {
                return;
            };
            tracing::warn!(target: "twitch", "fetching blocks failed: {error} - retrying");
            tokio::time::sleep(backoff.next_delay()).await;
        }
    }

    /// Blocks a user on Twitch.
    pub async fn block(&self, helix: &Helix, user_id: &str, login: &str) -> Result<(), HelixError> {
        helix.block_user(user_id).await?;
        self.add(user_id.to_owned(), login.to_owned());
        Ok(())
    }

    /// Unblocks a user on Twitch.
    pub async fn unblock(
        &self,
        helix: &Helix,
        user_id: &str,
        login: &str,
    ) -> Result<(), HelixError> {
        helix.unblock_user(user_id).await?;
        let mut state = self.state();
        state.ids.remove(user_id);
        state.logins.remove(login);
        Ok(())
    }
}
