// SPDX-License-Identifier: MIT
//! What 7TV reports. Ported from `src/providers/seventv/eventapi/`.

use std::time::Duration;

use chat_net::Subscription;
use serde_json::{Value, json};

use super::{COMMERCIAL_SET, PERSONAL_SET, Platform, SeventvUser};
use crate::images::{int, list, text};

/// An emote was added to a set.
#[derive(Debug, Clone, PartialEq)]
pub struct EmoteAdded {
    /// The ID of the emote set.
    pub set_id: String,
    /// Who did it. May be empty.
    pub actor: String,
    /// The entry of the emote set.
    pub emote: Value,
}

/// An emote of a set has another name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmoteRenamed {
    /// The ID of the emote set.
    pub set_id: String,
    /// Who did it. May be empty.
    pub actor: String,
    /// The emote's ID.
    pub emote_id: String,
    /// Its name before.
    pub old_name: String,
    /// Its name now.
    pub name: String,
}

/// An emote was removed from a set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmoteRemoved {
    /// The ID of the emote set.
    pub set_id: String,
    /// Who did it. May be empty.
    pub actor: String,
    /// The emote's ID.
    pub emote_id: String,
    /// The emote's name.
    pub name: String,
}

/// A user has another emote set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmoteSetChanged {
    /// The user's ID at 7TV.
    pub user_id: String,
    /// Who did it. May be empty.
    pub actor: String,
    /// The emote set before.
    pub old_set_id: String,
    /// The emote set now.
    pub set_id: String,
    /// Which of the user's connected accounts this is for.
    pub connection_index: usize,
}

/// Something that users can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CosmeticKind {
    Badge,
    Paint,
    EmoteSet,
}

impl CosmeticKind {
    fn parse(kind: &Value) -> Option<Self> {
        match text(kind) {
            "BADGE" => Some(Self::Badge),
            "PAINT" => Some(Self::Paint),
            "EMOTE_SET" => Some(Self::EmoteSet),
            _ => None,
        }
    }
}

/// A message of the server.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ServerMessage {
    /// The server sends something at least this often.
    Hello(Duration),
    /// The client should connect again.
    Reconnect,
    /// The changes of the emote set with this ID, in the order that they are applied.
    EmoteSet(String, Vec<EmoteChange>),
    UserUpdated(Vec<EmoteSetChanged>),
    /// A personal emote set exists.
    PersonalSetCreated(String),
    CosmeticCreated(CosmeticKind, Value),
    /// Users got or lost the badge, paint or emote set with this ID.
    Entitlement {
        is_new: bool,
        kind: CosmeticKind,
        id: String,
        users: Vec<SeventvUser>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum EmoteChange {
    Added(EmoteAdded),
    Renamed(EmoteRenamed),
    Removed(EmoteRemoved),
}

impl ServerMessage {
    /// Reads a message. None for those of no interest.
    pub(crate) fn parse(message: &[u8]) -> Option<Self> {
        let message: Value = serde_json::from_slice(message).ok()?;
        let data = &message["d"];
        match message["op"].as_i64()? {
            0 => parse_dispatch(data),
            1 => {
                let interval = data["heartbeat_interval"].as_u64()?;
                Some(Self::Hello(Duration::from_millis(interval)))
            }
            4 => Some(Self::Reconnect),
            _ => None,
        }
    }
}

fn parse_dispatch(dispatch: &Value) -> Option<ServerMessage> {
    let body = &dispatch["body"];
    let object = &body["object"];
    match text(&dispatch["type"]) {
        "emote_set.update" => Some(parse_set_update(body)),
        "emote_set.create" => {
            let id = text(&object["id"]);
            let is_personal = int(&object["flags"]) & (PERSONAL_SET | COMMERCIAL_SET) != 0;
            (is_personal && !id.is_empty())
                .then(|| ServerMessage::PersonalSetCreated(id.to_owned()))
        }
        "user.update" => Some(ServerMessage::UserUpdated(parse_user_update(body))),
        "cosmetic.create" => {
            let data = &object["data"];
            let kind = CosmeticKind::parse(&object["kind"])?;
            Some(ServerMessage::CosmeticCreated(kind, data.clone()))
        }
        "entitlement.create" => parse_entitlement(object, true),
        "entitlement.delete" => parse_entitlement(object, false),
        _ => None,
    }
}

fn parse_set_update(body: &Value) -> ServerMessage {
    let set_id = text(&body["id"]).to_owned();
    let actor = text(&body["actor"]["display_name"]).to_owned();
    let entries = |key: &str| {
        let entries = list(&body[key]).iter();
        entries.filter(|entry| entry["key"] == "emotes")
    };
    let owned = |value: &Value| Some(text(value).to_owned()).filter(|text| !text.is_empty());

    let added = entries("pushed").filter_map(|entry| {
        let emote = &entry["value"];
        let has = |value: &Value, keys: [&str; 3]| keys.iter().all(|key| value.get(key).is_some());
        let is_valid =
            has(emote, ["id", "name", "data"]) && has(&emote["data"], ["name", "host", "owner"]);
        is_valid.then(|| {
            EmoteChange::Added(EmoteAdded {
                set_id: set_id.clone(),
                actor: actor.clone(),
                emote: emote.clone(),
            })
        })
    });
    let renamed = entries("updated").filter_map(|entry| {
        let change = EmoteRenamed {
            set_id: set_id.clone(),
            actor: actor.clone(),
            emote_id: owned(&entry["value"]["id"])?,
            old_name: owned(&entry["old_value"]["name"])?,
            name: owned(&entry["value"]["name"])?,
        };
        (change.old_name != change.name).then_some(EmoteChange::Renamed(change))
    });
    let removed = entries("pulled").filter_map(|entry| {
        Some(EmoteChange::Removed(EmoteRemoved {
            set_id: set_id.clone(),
            actor: actor.clone(),
            emote_id: owned(&entry["old_value"]["id"])?,
            name: owned(&entry["old_value"]["name"])?,
        }))
    });
    let changes = added.chain(renamed).chain(removed);
    let changes = if set_id.is_empty() {
        Vec::new()
    } else {
        changes.collect()
    };
    ServerMessage::EmoteSet(set_id, changes)
}

fn parse_user_update(body: &Value) -> Vec<EmoteSetChanged> {
    let mut changes = Vec::new();
    for updated in list(&body["updated"]) {
        if updated["key"] != "connections" {
            continue;
        }
        let index = updated["index"].as_u64().unwrap_or_default();
        for value in list(&updated["value"]) {
            let change = EmoteSetChanged {
                user_id: text(&body["id"]).to_owned(),
                actor: text(&body["actor"]["display_name"]).to_owned(),
                old_set_id: text(&value["old_value"]["id"]).to_owned(),
                set_id: text(&value["value"]["id"]).to_owned(),
                connection_index: usize::try_from(index).unwrap_or_default(),
            };
            let is_complete = [&change.user_id, &change.old_set_id, &change.set_id]
                .iter()
                .all(|id| !id.is_empty());
            if value["key"] == "emote_set" && is_complete {
                changes.push(change);
            }
        }
    }
    changes
}

fn parse_entitlement(object: &Value, is_new: bool) -> Option<ServerMessage> {
    let users = list(&object["user"]["connections"]).iter();
    let users = users.filter_map(|connection| {
        let id = text(&connection["id"]);
        let name = text(&connection["username"]);
        match text(&connection["platform"]) {
            "TWITCH" => Some(SeventvUser::Twitch {
                id: id.to_owned(),
                name: name.to_owned(),
            }),
            "KICK" => Some(SeventvUser::Kick {
                id: id.parse().unwrap_or_default(),
                name: name.to_lowercase(),
            }),
            _ => None,
        }
    });
    let users: Vec<_> = users.collect();
    let id = text(&object["ref_id"]);
    (!users.is_empty() && !id.is_empty()).then_some(ServerMessage::Entitlement {
        is_new,
        kind: CosmeticKind::parse(&object["kind"])?,
        id: id.to_owned(),
        users,
    })
}

/// Something that 7TV can report.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum SeventvTopic {
    /// The changes of the emote set with this ID.
    EmoteSet(String),
    /// The changes of the user with this ID.
    User(String),
    /// Events of a kind for the users in a channel.
    Channel(&'static str, Platform, String),
}

impl SeventvTopic {
    /// The cosmetics and emote sets of the users in a channel.
    pub(crate) fn of_channel(platform: Platform, id: &str) -> Vec<Self> {
        [
            "cosmetic.create",
            "entitlement.create",
            "entitlement.delete",
            "emote_set.*",
        ]
        .map(|kind| Self::Channel(kind, platform, id.to_owned()))
        .into()
    }

    fn encode(&self, op: i64) -> Vec<u8> {
        let (kind, condition) = match self {
            Self::EmoteSet(id) => ("emote_set.update", json!({"object_id": id})),
            Self::User(id) => ("user.update", json!({"object_id": id})),
            Self::Channel(kind, platform, id) => (
                *kind,
                json!({"ctx": "channel", "platform": platform.as_str(), "id": id}),
            ),
        };
        let message = json!({"op": op, "d": {"type": kind, "condition": condition}});
        message.to_string().into_bytes()
    }
}

impl Subscription for SeventvTopic {
    fn encode_subscribe(&self) -> Vec<u8> {
        self.encode(35)
    }

    fn encode_unsubscribe(&self) -> Vec<u8> {
        self.encode(36)
    }
}
