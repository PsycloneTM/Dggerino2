// SPDX-License-Identifier: MIT
//! Emotes that users have in all channels. Ported from
//! `src/providers/seventv/SeventvPersonalEmotes.cpp`.

use std::collections::HashMap;
use std::sync::Arc;

use chat_model::emote::{EmoteMap, EmotePtr};

use super::SeventvUser;

/// Personal emote sets, and who has them.
#[derive(Debug)]
pub(crate) struct PersonalEmotes<Set> {
    sets: HashMap<String, Arc<EmoteMap<Set>>>,
    twitch: HashMap<String, Vec<String>>,
    kick: HashMap<u64, Vec<String>>,
}

impl<Set> Default for PersonalEmotes<Set> {
    fn default() -> Self {
        Self {
            sets: HashMap::new(),
            twitch: HashMap::new(),
            kick: HashMap::new(),
        }
    }
}

impl<Set: Clone> PersonalEmotes<Set> {
    /// Adds an emote set that has no emotes yet.
    pub(crate) fn create(&mut self, set_id: &str) {
        self.sets.entry(set_id.to_owned()).or_default();
    }

    /// Adds an emote set with its emotes. Those that are known stay.
    pub(crate) fn add(&mut self, set_id: &str, emotes: EmoteMap<Set>) {
        let set = self.sets.entry(set_id.to_owned()).or_default();
        let set = &mut Arc::make_mut(set).0;
        for (name, emote) in emotes.0 {
            set.entry(name).or_insert(emote);
        }
    }

    pub(crate) fn set(&self, set_id: &str) -> Option<&Arc<EmoteMap<Set>>> {
        self.sets.get(set_id)
    }

    pub(crate) fn set_mut(&mut self, set_id: &str) -> Option<&mut Arc<EmoteMap<Set>>> {
        self.sets.get_mut(set_id)
    }

    /// Gives an emote set to users. Returns whether that is new.
    pub(crate) fn assign(&mut self, set_id: &str, users: &[SeventvUser]) -> bool {
        for user in users {
            let sets = match user {
                SeventvUser::Twitch { id, .. } => self.twitch.entry(id.clone()).or_default(),
                SeventvUser::Kick { id, .. } => self.kick.entry(*id).or_default(),
            };
            if sets.iter().any(|set| set == set_id) {
                // All accounts of a user get their sets together.
                return false;
            }
            sets.push(set_id.to_owned());
        }
        true
    }

    fn find(&self, sets: &[String], name: &str) -> Option<EmotePtr<Set>> {
        let mut sets = sets.iter().filter_map(|id| self.sets.get(id));
        sets.find_map(|set| set.0.get(name).cloned())
    }

    pub(crate) fn of_twitch_user(&self, user_id: &str, name: &str) -> Option<EmotePtr<Set>> {
        self.find(self.twitch.get(user_id)?, name)
    }

    pub(crate) fn of_kick_user(&self, user_id: u64, name: &str) -> Option<EmotePtr<Set>> {
        self.find(self.kick.get(&user_id)?, name)
    }

    fn sets(&self, ids: Option<&Vec<String>>) -> Vec<Arc<EmoteMap<Set>>> {
        let ids = ids.into_iter().flatten();
        ids.filter_map(|id| self.sets.get(id).cloned()).collect()
    }

    pub(crate) fn sets_of_twitch_user(&self, user_id: &str) -> Vec<Arc<EmoteMap<Set>>> {
        self.sets(self.twitch.get(user_id))
    }

    pub(crate) fn sets_of_kick_user(&self, user_id: u64) -> Vec<Arc<EmoteMap<Set>>> {
        self.sets(self.kick.get(&user_id))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use chat_model::emote::{Emote, EmoteMap};

    use super::PersonalEmotes;

    #[test]
    fn a_set_gets_the_emotes_it_lacks() {
        let emotes = |names: &[&str], id: &str| {
            let mut emotes = EmoteMap::default();
            for name in names {
                let mut emote = Emote::new(*name, ());
                emote.id = id.into();
                emotes.0.insert(emote.name.clone(), Arc::new(emote));
            }
            emotes
        };
        let mut personal = PersonalEmotes::default();
        personal.create("set");
        personal.add("set", emotes(&["first"], "old"));
        personal.add("set", emotes(&["first", "second"], "new"));
        let set = personal.set("set").unwrap();
        assert_eq!(set.0.get("first").unwrap().id.0, "old");
        assert_eq!(set.0.get("second").unwrap().id.0, "new");
    }
}
