// SPDX-License-Identifier: MIT
//! The user fields of every chat event. Port of `DggUser` (`DggMessage.hpp`).

use serde_json::Value;

use crate::json::{I64_LIMIT, bool_of, clamped_i64, i32_of, str_of, string_list};
use crate::time::parse_iso_seconds;

/// The user fields that come with every `MSG`, `JOIN`, `QUIT`, `MUTE`, ... event (`id`, `nick`,
/// `roles`, `features`, `subscription`).
///
/// Note that `id` is the *user's* id (it sits next to `createdDate`), not an id of the message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggUser {
    /// The user's id.
    pub id: i64,
    /// The nick as the site spells it.
    pub nick: String,
    /// `MODERATOR`, `PROTECTED`, `ADMIN`, ...
    pub roles: Vec<String>,
    /// Flair names (`flair17`, `admin`, `subscriber`, ...).
    pub features: Vec<String>,
    /// 0 if the user isn't subscribed.
    pub sub_tier: i32,
    /// Patreon members can use the Patreon-only emotes.
    pub patreon_member: bool,
    /// The profile picture: `buddy` for a stock one, empty if the event doesn't say (`JOIN`,
    /// `NAMES`).
    pub photo: String,
    /// When the account was made (`createdDate`), as Unix seconds; `None` if not sent.
    pub created: Option<i64>,
    /// What the user is watching: `kick`, `drt0`, ... Empty if not sent.
    pub watching_platform: String,
    /// The id that goes with [`Self::watching_platform`].
    pub watching_id: String,
}

impl DggUser {
    /// Reads the user fields of an event object. Never fails: a wrong type is a default.
    #[must_use]
    pub fn from_json(obj: &Value) -> Self {
        // `subscription` is null for users without one, which reads as tier 0.
        let sub_tier = obj.get("subscription").map_or(0, |s| i32_of(s, "tier"));
        let watching = obj.get("watching").cloned().unwrap_or(Value::Null);
        Self {
            id: clamped_i64(
                obj.get("id").and_then(Value::as_f64).unwrap_or(0.0),
                I64_LIMIT,
            ),
            nick: str_of(obj, "nick"),
            roles: string_list(obj.get("roles")),
            features: string_list(obj.get("features")),
            sub_tier,
            patreon_member: bool_of(obj, "patreonMember"),
            photo: str_of(obj, "photo"),
            created: obj
                .get("createdDate")
                .and_then(Value::as_str)
                .and_then(parse_iso_seconds),
            watching_platform: str_of(&watching, "platform"),
            watching_id: str_of(&watching, "id"),
        }
    }

    /// Whether the user has the role (case-sensitive, like the server sends them).
    #[must_use]
    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|r| r == role)
    }

    /// Moderators, protected users and admins. Privileges come only from roles, never from flairs.
    #[must_use]
    pub fn is_privileged(&self) -> bool {
        self.has_role("MODERATOR") || self.has_role("PROTECTED") || self.has_role("ADMIN")
    }

    /// Whether the user is subscribed.
    #[must_use]
    pub fn is_subscriber(&self) -> bool {
        self.sub_tier > 0
    }

    /// The server sends events that aren't caused by a person (e.g. the website lifting a mute)
    /// as user -1.
    #[must_use]
    pub fn is_system(&self) -> bool {
        self.id == -1
    }
}

/// What the site's user info says of a user: chat's fields plus the profile's own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggProfile {
    /// The fields chat also has.
    pub user: DggUser,
    /// The profile text.
    pub bio: String,
    /// As the site sends it.
    pub gender: String,
    /// As the site sends it.
    pub age: String,
}

/// Reads the answer of the site's user info: `{success, data: {...}}`. `None` if it says no or
/// has no data.
#[must_use]
pub fn parse_user_info(root: &Value) -> Option<DggProfile> {
    if !bool_of(root, "success") {
        return None;
    }
    let data = root
        .get("data")
        .filter(|d| d.as_object().is_some_and(|o| !o.is_empty()))?;
    Some(DggProfile {
        user: DggUser::from_json(data),
        bio: str_of(data, "bio").trim().to_owned(),
        gender: str_of(data, "gender"),
        age: str_of(data, "age"),
    })
}
