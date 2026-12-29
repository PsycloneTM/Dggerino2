// SPDX-License-Identifier: MIT
//! What the site knows of a user, for their card (`UserInfoPopup::updateKickUserData`). It needs
//! no login.

use chat_net::NetworkClient;
use serde_json::Value;

use crate::api::clean_slug;
use crate::time::parse_iso8601_ms;

/// The picture of those who have none.
const DEFAULT_PICTURE: &str = "https://kick.com/img/default-profile-pictures/default-avatar-2.webp";

/// A user, who always has a channel too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct User {
    /// The account's number.
    pub user_id: u64,
    /// The name as they write it.
    pub username: String,
    /// The name in the address of their channel.
    pub slug: String,
    /// The address of their picture.
    pub picture: String,
    /// When their chat was made, as Unix time in milliseconds.
    pub created_at_ms: Option<i64>,
    /// How many follow them.
    pub followers: i64,
}

/// Something that was learned of a user. One the site did not tell never comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    /// Who it is; `None` if there is no such user.
    User(Option<Box<User>>),
    /// The address of the default picture that the site gave them.
    Picture(String),
    /// Since when they follow the channel, as Unix time in milliseconds.
    Following(i64),
    /// For how many months they have been subscribed to the channel.
    Subscribed(u64),
}

/// Reads the description of a user's channel, and whether it has their own picture.
fn parse_user(data: &Value) -> Option<(User, bool)> {
    let user = &data["user"];
    let picture = user["profile_pic"].as_str();
    let followers = &data["followers_count"];
    // written as a number or as a text
    let followers = followers
        .as_i64()
        .or_else(|| followers.as_str()?.parse().ok());
    let described = User {
        user_id: user["id"].as_u64()?,
        username: user["username"].as_str()?.to_owned(),
        slug: data["slug"].as_str()?.to_owned(),
        picture: picture.unwrap_or(DEFAULT_PICTURE).to_owned(),
        created_at_ms: data["chatroom"]["created_at"]
            .as_str()
            .and_then(parse_iso8601_ms),
        followers: followers.unwrap_or_default(),
    };
    Some((described, picture.is_some()))
}

/// Asks for `base` followed by `segments`. A name with `_` may be known with `-` only
/// (`autoSlugify`): the last one is tried first, then the ones before it.
async fn fetch(network: &NetworkClient, base: &str, segments: &[&str]) -> Option<Value> {
    let mut tries = vec![segments.iter().map(|&s| s.to_owned()).collect::<Vec<_>>()];
    for index in (0..segments.len()).rev() {
        if segments[index].contains('_') {
            let more: Vec<_> = tries
                .iter()
                .map(|segments| {
                    let mut other = segments.clone();
                    other[index] = other[index].replace('_', "-");
                    other
                })
                .collect();
            tries.extend(more);
        }
    }
    for segments in tries {
        let url = format!("{base}/{}", segments.join("/"));
        let result = network.get(&url).await.ok()?;
        if result.is_success() {
            return result.parse_json();
        }
        if result.status() != Some(404) {
            return None;
        }
    }
    None
}

/// Finds out about the user called `name` and what they are in the channel `slug`. `channels` is
/// as in [`crate::client::Config`].
pub(crate) async fn describe(
    network: &NetworkClient,
    channels: &str,
    name: &str,
    slug: &str,
    tell: impl Fn(Fact),
) {
    let (name, slug) = (clean_slug(name), clean_slug(slug));
    if name.is_empty() {
        return tell(Fact::User(None));
    }
    let own = async {
        let answer = fetch(network, channels, &[&name]).await;
        let Some((user, has_picture)) = answer.as_ref().and_then(parse_user) else {
            return tell(Fact::User(None));
        };
        tell(Fact::User(Some(Box::new(user))));
        if !has_picture
            // only this shorter description says which default picture they have
            && let Some(answer) = fetch(network, channels, &[&name, "info"]).await
            && let Some(picture) = answer["user"]["profile_pic"].as_str()
        {
            tell(Fact::Picture(picture.to_owned()));
        }
    };
    let in_channel = async {
        if slug.is_empty() {
            return;
        }
        let Some(answer) = fetch(network, channels, &[&slug, "users", &name]).await else {
            return;
        };
        let since = answer["following_since"].as_str();
        if let Some(since) = since.and_then(parse_iso8601_ms) {
            tell(Fact::Following(since));
        }
        if let Some(months) = answer["subscribed_for"]
            .as_u64()
            .filter(|&months| months > 0)
        {
            tell(Fact::Subscribed(months));
        }
    };
    tokio::join!(own, in_channel);
}
