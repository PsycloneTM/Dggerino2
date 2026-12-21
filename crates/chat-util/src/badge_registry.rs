// SPDX-License-Identifier: MIT
//! User → badge assignment registry. Ported from `src/util/BadgeRegistry.*`.
//!
//! The C++ class is abstract over `QJsonObject`/`EmotePtr`; here both are type parameters of a
//! [`BadgeFactory`], which keeps `chat-util` free of `chat-model` types.

use std::collections::HashMap;
use std::sync::{PoisonError, RwLock};

/// A badge that knows its id (C++ `emote->id.string`).
pub trait HasBadgeId {
    /// The badge's id.
    fn badge_id(&self) -> &str;
}

/// Creates badges from provider JSON (C++ pure virtuals `idForBadge` / `createBadge`).
pub trait BadgeFactory {
    /// The badge type; cheap to clone (e.g. `Arc<Emote>`).
    type Badge: Clone + HasBadgeId;
    /// The badge description (C++ `QJsonObject`).
    type Json;
    /// Computes the badge's id.
    fn id_for_badge(&self, json: &Self::Json) -> String;
    /// Builds the badge; `None` if it can't be created.
    fn create_badge(&self, id: &str, json: &Self::Json) -> Option<Self::Badge>;
}

/// A user a badge can be assigned to (C++ `seventv::eventapi::User`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadgeUser {
    /// A Twitch user id.
    Twitch(String),
    /// A Kick user id.
    Kick(u64),
}

struct State<B> {
    twitch: HashMap<String, B>,
    kick: HashMap<u64, B>,
    known: HashMap<String, B>,
}

/// Thread-safe badge registry.
pub struct BadgeRegistry<F: BadgeFactory> {
    factory: F,
    state: RwLock<State<F::Badge>>,
}

impl<F: BadgeFactory> BadgeRegistry<F> {
    /// Creates an empty registry.
    pub fn new(factory: F) -> Self {
        Self {
            factory,
            state: RwLock::new(State {
                twitch: HashMap::new(),
                kick: HashMap::new(),
                known: HashMap::new(),
            }),
        }
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, State<F::Badge>> {
        self.state.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> std::sync::RwLockWriteGuard<'_, State<F::Badge>> {
        self.state.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The badge assigned to a Twitch user, if any.
    pub fn badge(&self, user_id: &str) -> Option<F::Badge> {
        self.read().twitch.get(user_id).cloned()
    }

    /// The badge assigned to a Kick user, if any.
    pub fn kick_badge(&self, id: u64) -> Option<F::Badge> {
        self.read().kick.get(&id).cloned()
    }

    /// Assigns a known badge to a Twitch user (no-op if the badge is unknown).
    pub fn assign_badge_to_user(&self, badge_id: &str, user_id: &str) {
        let mut st = self.write();
        if let Some(badge) = st.known.get(badge_id).cloned() {
            st.twitch.insert(user_id.to_owned(), badge);
        }
    }

    /// Assigns a known badge to many users (no-op if the badge is unknown).
    pub fn assign_badge_to_users(&self, badge_id: &str, users: &[BadgeUser]) {
        let mut st = self.write();
        let Some(badge) = st.known.get(badge_id).cloned() else {
            return;
        };
        for user in users {
            match user {
                BadgeUser::Twitch(id) => {
                    st.twitch.insert(id.clone(), badge.clone());
                }
                BadgeUser::Kick(id) => {
                    st.kick.insert(*id, badge.clone());
                }
            }
        }
    }

    /// Removes `badge_id` from a Twitch user, only if that badge is the one assigned.
    pub fn clear_badge_from_user(&self, badge_id: &str, user_id: &str) {
        clear_if_equals(&mut self.write().twitch, user_id, badge_id);
    }

    /// Removes `badge_id` from many users, only where that badge is the one assigned.
    pub fn clear_badge_from_users(&self, badge_id: &str, users: &[BadgeUser]) {
        let mut st = self.write();
        for user in users {
            match user {
                BadgeUser::Twitch(id) => clear_if_equals(&mut st.twitch, id.as_str(), badge_id),
                BadgeUser::Kick(id) => clear_if_equals(&mut st.kick, id, badge_id),
            }
        }
    }

    /// Registers a new known badge and returns its id (the existing one if already known).
    pub fn register_badge(&self, json: &F::Json) -> String {
        let id = self.factory.id_for_badge(json);
        let mut st = self.write();
        if st.known.contains_key(&id) {
            return id;
        }
        if let Some(badge) = self.factory.create_badge(&id, json) {
            st.known.insert(id.clone(), badge);
        }
        id
    }
}

fn clear_if_equals<K, Q, B>(map: &mut HashMap<K, B>, key: &Q, expected_id: &str)
where
    K: std::borrow::Borrow<Q> + Eq + std::hash::Hash,
    Q: Eq + std::hash::Hash + ?Sized,
    B: HasBadgeId,
{
    if map.get(key).is_some_and(|b| b.badge_id() == expected_id) {
        map.remove(key);
    }
}
