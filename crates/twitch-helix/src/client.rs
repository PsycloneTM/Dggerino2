// SPDX-License-Identifier: MIT
//! Sending requests to Twitch. Ported from `makeRequest` and `paginate` in
//! `src/providers/twitch/api/Helix.cpp`.
//!
//! The C++ takes callbacks. Here a dropped future cancels its request.

use std::fmt;
use std::sync::{PoisonError, RwLock};

use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use serde_json::Value;
use url::Url;

use crate::error::{ErrorKind, Errors, HelixError};
use crate::json::FromJson;

const BASE_URL: &str = "https://api.twitch.tv/helix/";
const VALIDATE_URL: &str = "https://id.twitch.tv/oauth2/validate";
const TIMEOUT_MS: u64 = 5 * 1000;
const VALIDATE_TIMEOUT_MS: u64 = 20 * 1000;

/// What a request asks for: names and values.
pub(crate) type Query<'a> = [(&'a str, &'a str)];

/// A client for Twitch's API.
pub struct Helix {
    network: NetworkClient,
    base_url: String,
    validate_url: String,
    login: RwLock<Login>,
}

#[derive(Default)]
struct Login {
    client_id: String,
    oauth_token: String,
}

impl fmt::Debug for Helix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Helix")
            .field("base_url", &self.base_url)
            .finish_non_exhaustive()
    }
}

impl Helix {
    /// A client without a login. Most methods need one, see [`Self::update`].
    pub fn new(network: NetworkClient) -> Self {
        Self {
            network,
            base_url: BASE_URL.to_owned(),
            validate_url: VALIDATE_URL.to_owned(),
            login: RwLock::default(),
        }
    }

    /// Sends requests to another server, for tests. `base_url` ends with a slash.
    #[must_use]
    pub fn with_base_url(mut self, base_url: &str) -> Self {
        base_url.clone_into(&mut self.base_url);
        self.validate_url = format!("{base_url}validate");
        self
    }

    /// Uses this login from now on.
    pub fn update(&self, client_id: &str, oauth_token: &str) {
        *self.login.write().unwrap_or_else(PoisonError::into_inner) = Login {
            client_id: client_id.to_owned(),
            oauth_token: oauth_token.to_owned(),
        };
    }

    /// Asks Twitch whether the login is still valid. Status 401 in the error means that it is not.
    pub async fn validate_token(&self) -> Result<Value, HelixError> {
        let authorization = {
            let login = self.login.read().unwrap_or_else(PoisonError::into_inner);
            format!("OAuth {}", login.oauth_token)
        };
        let request = self
            .network
            .request(NetworkRequestType::Get, &self.validate_url)
            .timeout(VALIDATE_TIMEOUT_MS)
            .header("Authorization", &authorization);
        read(request.send().await, &Errors::PLAIN)
    }

    /// Sends a request and reads the JSON of the answer, which is null if there is none.
    pub(crate) async fn send(
        &self,
        method: NetworkRequestType,
        path: &str,
        query: &Query<'_>,
        body: Option<Value>,
        errors: &Errors,
    ) -> Result<Value, HelixError> {
        let mut url = format!("{}{path}", self.base_url);
        if !query.is_empty()
            && let Ok(mut parsed) = Url::parse(&url)
        {
            parsed.query_pairs_mut().extend_pairs(query);
            url = parsed.into();
        }
        let request = {
            let login = self.login.read().unwrap_or_else(PoisonError::into_inner);
            self.network
                .request(method, &url)
                .timeout(TIMEOUT_MS)
                .header("Accept", "application/json")
                .header("Client-ID", &login.client_id)
                .header("Authorization", &format!("Bearer {}", login.oauth_token))
        };
        let request = match body {
            Some(body) => request.json(&body),
            None => request,
        };
        read(request.send().await, errors)
    }

    pub(crate) async fn get(
        &self,
        path: &str,
        query: &Query<'_>,
        errors: &Errors,
    ) -> Result<Value, HelixError> {
        let method = NetworkRequestType::Get;
        self.send(method, path, query, None, errors).await
    }

    /// Asks for one page after another. `on_page` gets the page and whether it is the last, and
    /// returns whether to go on.
    pub(crate) async fn paginate(
        &self,
        path: &str,
        query: &Query<'_>,
        errors: &Errors,
        mut on_page: impl FnMut(&Value, bool) -> bool,
    ) -> Result<(), HelixError> {
        let mut cursor = String::new();
        loop {
            let mut query = query.to_vec();
            if !cursor.is_empty() {
                query.push(("after", &cursor));
            }
            let page = self.get(path, &query, errors).await?;
            let next = String::from_json(&page["pagination"]["cursor"]);
            let done = next.is_empty();
            if !on_page(&page, done) || done {
                return Ok(());
            }
            cursor = next;
        }
    }
}

fn read(
    result: Result<NetworkResult, chat_net::types::NetworkError>,
    errors: &Errors,
) -> Result<Value, HelixError> {
    let result = result.unwrap_or_else(|error| NetworkResult::err(error, None));
    if result.is_success() {
        Ok(result.parse_json().unwrap_or_default())
    } else {
        Err(errors.read(&result))
    }
}

/// The error for an answer that makes no sense.
pub(crate) fn bad_answer(message: &str) -> HelixError {
    HelixError {
        kind: ErrorKind::Unknown,
        message: message.to_owned(),
        status: None,
    }
}

/// The list in an answer.
pub(crate) fn list<T: FromJson>(answer: &Value) -> Result<Vec<T>, HelixError> {
    let data = &answer["data"];
    if data.is_array() {
        Ok(Vec::from_json(data))
    } else {
        Err(bad_answer(""))
    }
}

/// The first of the list in an answer.
pub(crate) fn first<T: FromJson>(answer: &Value) -> Result<T, HelixError> {
    Option::from_json(&answer["data"][0]).ok_or_else(|| bad_answer(""))
}
