// SPDX-License-Identifier: MIT
//! Pronouns that Twitch users set at pronouns.alejo.io. Ported from
//! `src/providers/pronouns/Pronouns.cpp`, `UserPronouns.cpp` and `alejo/PronounsAlejoApi.cpp`.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use serde_json::Value;

use crate::images::text;

/// Where the pronouns come from.
pub const API_URL: &str = "https://api.pronouns.alejo.io/v1";

/// One of the choices that users have.
#[derive(Debug, Clone)]
struct Pronoun {
    subject: String,
    object: String,
    singular: bool,
}

/// Fetches pronouns, each user's once.
#[derive(Debug)]
pub struct Pronouns {
    network: NetworkClient,
    url: String,
    choices: Mutex<HashMap<String, Pronoun>>,
    /// By login name. An empty text is for users who set none.
    known: Mutex<HashMap<String, String>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn parse_choices(answer: &Value) -> HashMap<String, Pronoun> {
    let choices = answer.as_object().into_iter().flatten();
    let choices = choices.filter_map(|(id, choice)| {
        let (subject, object) = (text(&choice["subject"]), text(&choice["object"]));
        if subject.is_empty() || object.is_empty() {
            tracing::warn!(target: "pronouns", "pronoun {id} was malformed: {choice}");
            return None;
        }
        let pronoun = Pronoun {
            subject: subject.to_owned(),
            object: object.to_owned(),
            singular: choice["singular"].as_bool().unwrap_or_default(),
        };
        Some((id.clone(), pronoun))
    });
    choices.collect()
}

/// The text for a user's answer, or an empty one.
fn parse_user(answer: &Value, choices: &HashMap<String, Pronoun>) -> String {
    let find = |id: &Value| choices.get(id.as_str()?);
    let Some(main) = find(&answer["pronoun_id"]) else {
        return String::new();
    };
    let other = &answer["alt_pronoun_id"];
    if other.is_string() {
        return find(other).map_or_else(String::new, |other| {
            format!("{}/{}", main.subject, other.subject)
        });
    }
    if main.singular {
        return main.subject.clone();
    }
    format!("{}/{}", main.subject, main.object)
}

impl Pronouns {
    /// `url` is usually [`API_URL`]. Nothing is known until [`Self::load`].
    pub fn new(network: NetworkClient, url: &str) -> Self {
        Self {
            network,
            url: url.to_owned(),
            choices: Mutex::default(),
            known: Mutex::default(),
        }
    }

    async fn get(&self, path: &str) -> NetworkResult {
        let url = format!("{}/{path}", self.url);
        let request = self.network.request(NetworkRequestType::Get, &url);
        match request.send().await {
            Ok(result) => result,
            Err(error) => NetworkResult::err(error, None),
        }
    }

    /// Loads which pronouns there are.
    pub async fn load(&self) {
        let result = self.get("pronouns").await;
        if !result.is_success() {
            let error = result.format_error();
            tracing::warn!(target: "pronouns", "can't load pronouns: {error}");
            return;
        }
        let answer = result.parse_json().unwrap_or_default();
        if answer.as_object().is_some_and(|answer| !answer.is_empty()) {
            *lock(&self.choices) = parse_choices(&answer);
        }
    }

    /// The pronouns of the user with this login name, such as `they/them`, or an empty text if
    /// they set none. None if they can't be fetched now.
    pub async fn of_user(&self, login: &str) -> Option<String> {
        if let Some(known) = lock(&self.known).get(login) {
            return Some(known.clone());
        }
        if lock(&self.choices).is_empty() {
            return None;
        }
        let result = self.get(&format!("users/{login}")).await;
        let pronouns = if result.is_success() {
            let answer = result.parse_json().unwrap_or_default();
            parse_user(&answer, &lock(&self.choices))
        } else if result.status() == Some(404) {
            String::new()
        } else {
            let error = result.format_error();
            tracing::warn!(target: "pronouns", "can't fetch the pronouns of {login}: {error}");
            return None;
        };
        lock(&self.known).insert(login.to_owned(), pronouns.clone());
        Some(pronouns)
    }
}
