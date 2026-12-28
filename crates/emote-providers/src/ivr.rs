// SPDX-License-Identifier: MIT
//! Tells how long someone has been subscribed to a Twitch channel. Ported from
//! `src/providers/IvrApi.cpp`.

use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use serde_json::Value;

use crate::images::{int, text};

/// Where the answers come from.
pub const API_URL: &str = "https://api.ivr.fi/v2";

/// A user's subscription to a channel (`IvrSubage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subage {
    /// The user doesn't want others to know.
    pub is_hidden: bool,
    /// The user is subscribed now.
    pub is_subscribed: bool,
    /// The tier of the subscription, such as `1`.
    pub tier: String,
    /// All months that the user was subscribed.
    pub months: i64,
}

impl Subage {
    fn parse(answer: &Value) -> Self {
        Self {
            is_hidden: answer["statusHidden"].as_bool().unwrap_or_default(),
            // An answer without this counts as subscribed, as in C++.
            is_subscribed: answer.get("meta").is_none_or(|meta| !meta.is_null()),
            tier: text(&answer["meta"]["tier"]).to_owned(),
            months: int(&answer["cumulative"]["months"]),
        }
    }

    /// What the user card shows, or an empty text.
    pub fn line(&self) -> String {
        if self.is_hidden {
            "Subscription status hidden".to_owned()
        } else if self.is_subscribed {
            let Self { tier, months, .. } = self;
            format!("★ Tier {tier} - Subscribed for {months} months")
        } else if self.months != 0 {
            format!("★ Previously subscribed for {} months", self.months)
        } else {
            String::new()
        }
    }
}

/// Fetches the subscription of `user` to `channel`, both by login name. `api` is usually
/// [`API_URL`].
pub async fn subage(
    network: &NetworkClient,
    api: &str,
    user: &str,
    channel: &str,
) -> Option<Subage> {
    let url = format!("{api}/twitch/subage/{user}/{channel}");
    let request = network.request(NetworkRequestType::Get, &url);
    let request = request.timeout(5000).header("Accept", "application/json");
    let result = request.send().await;
    let result = result.unwrap_or_else(|error| NetworkResult::err(error, None));
    if result.is_success() {
        return Some(Subage::parse(&result.parse_json().unwrap_or_default()));
    }
    let error = result.format_error();
    tracing::warn!(target: "ivr", "can't fetch a subscription: {error}");
    None
}
