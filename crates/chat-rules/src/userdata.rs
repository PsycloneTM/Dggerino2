// SPDX-License-Identifier: MIT
//! The colour and notes the user gave other people, port of `controllers/userdata`. The C++
//! keeps them by user id under `/users` in `user-data.json`; reading and writing that file is
//! the application's.

use std::collections::BTreeMap;

use chat_model::color::Rgba;
use serde::{Deserialize, Serialize};

use crate::highlights::parse_color;

/// What is kept about one person.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct UserData {
    /// `#rrggbb`, replacing the colour of their name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    /// The user's notes about them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

impl UserData {
    /// Whether there is nothing to keep.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.color.is_none() && self.notes.is_empty()
    }

    /// The colour, if one is set and can be read.
    #[must_use]
    pub fn rgba(&self) -> Option<Rgba> {
        self.color.as_deref().and_then(parse_color)
    }
}

/// Everyone's, by user id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Users {
    /// What is kept, by user id.
    pub users: BTreeMap<String, UserData>,
}

impl Users {
    /// What is kept about `user_id`.
    #[must_use]
    pub fn get(&self, user_id: &str) -> Option<&UserData> {
        self.users.get(user_id)
    }

    /// An empty or unreadable `color` removes it.
    pub fn set_color(&mut self, user_id: &str, color: &str) {
        let color = parse_color(color).map(|_| color.to_owned());
        self.change(user_id, |user| user.color = color);
    }

    /// Empty `notes` remove them.
    pub fn set_notes(&mut self, user_id: &str, notes: &str) {
        self.change(user_id, |user| notes.clone_into(&mut user.notes));
    }

    fn change(&mut self, user_id: &str, change: impl FnOnce(&mut UserData)) {
        if user_id.is_empty() {
            return;
        }
        let user = self.users.entry(user_id.to_owned()).or_default();
        change(user);
        if user.is_empty() {
            self.users.remove(user_id);
        }
    }
}
