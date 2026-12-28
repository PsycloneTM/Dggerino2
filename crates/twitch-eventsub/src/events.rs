// SPDX-License-Identifier: MIT
//! What Twitch reports. Ported from the payloads in `lib/twitch-eventsub-ws`, without the
//! subscriptions that the application never makes.

use serde_json::Value;

/// Somebody in an event.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventUser {
    /// The login name.
    pub login: String,
    /// The name as the user writes it.
    pub name: String,
}

/// An event in a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The login name of the channel.
    pub channel: String,
    /// What happened.
    pub kind: EventKind,
}

/// What happened in a channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    /// `channel.moderate`
    Moderate {
        /// Who did it.
        moderator: EventUser,
        /// The channel it was done in, if that is another one in a shared chat.
        source: Option<EventUser>,
        /// What the moderator did.
        action: ModerateAction,
    },
    /// `automod.message.hold`
    AutomodHold(AutomodHold),
    /// `automod.message.update`: a moderator allowed or denied the message, or nobody did in time.
    AutomodUpdate {
        /// The held message.
        message_id: String,
    },
    /// `channel.suspicious_user.message`
    SuspiciousMessage(SuspiciousMessage),
    /// `channel.suspicious_user.update`
    SuspiciousUpdate {
        /// Who changed it.
        moderator: EventUser,
        /// The user it is about.
        user: EventUser,
        /// How the user is treated now.
        status: LowTrustStatus,
    },
    /// `channel.chat.user_message_hold`: AutoMod holds a message of this user.
    OwnMessageHeld {
        /// The held message.
        message_id: String,
    },
    /// `channel.chat.user_message_update`
    OwnMessageUpdated {
        /// The held message.
        message_id: String,
        /// What was decided.
        status: HeldMessageStatus,
    },
}

/// What a moderator did.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum ModerateAction {
    Ban {
        user: EventUser,
        reason: String,
    },
    Timeout {
        user: EventUser,
        reason: String,
        /// In milliseconds since the Unix epoch.
        expires_at_ms: i64,
    },
    Unban(EventUser),
    Untimeout(EventUser),
    Clear,
    /// A room mode was turned on or off.
    Mode {
        mode: RoomMode,
        on: bool,
    },
    Delete {
        user: EventUser,
        message_id: String,
        message: String,
    },
    Vip(EventUser),
    Unvip(EventUser),
    Mod(EventUser),
    Unmod(EventUser),
    Raid(EventUser),
    Unraid(EventUser),
    /// Terms were added to or removed from an AutoMod list.
    AutomodTerms {
        added: bool,
        /// `blocked` or `permitted`
        list: String,
        terms: Vec<String>,
    },
    UnbanRequest {
        approved: bool,
        user: EventUser,
        message: String,
    },
    Warn {
        user: EventUser,
        reason: String,
        rules: Vec<String>,
    },
}

/// A room mode with its duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomMode {
    /// Only followers may write, with how many minutes they have to follow.
    Followers(i64),
    /// Only emotes.
    EmoteOnly,
    /// Slow mode, with its seconds.
    Slow(i64),
    /// Only subscribers may write.
    Subscribers,
    /// No repeated messages.
    UniqueChat,
}

/// A message that AutoMod holds for the moderators.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomodHold {
    /// The message's ID.
    pub message_id: String,
    /// Who sent it.
    pub user: EventUser,
    /// Its text.
    pub text: String,
    /// Why it is held.
    pub reason: HoldReason,
}

/// Why AutoMod holds a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HoldReason {
    /// It belongs to a category that isn't allowed.
    Automod {
        /// Such as `swearing`.
        category: String,
        /// How bad it is, up to 4.
        level: i64,
    },
    /// It has blocked terms: the first and last character of each, in code points.
    BlockedTerms(Vec<(usize, usize)>),
    /// Something else, such as `blocked_link`.
    Other(String),
}

/// A message of a user that Twitch or a moderator finds suspicious.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuspiciousMessage {
    /// Who sent it.
    pub user: EventUser,
    /// Its text.
    pub text: String,
    /// How the user is treated.
    pub status: LowTrustStatus,
    /// Whether Twitch thinks that the user evades a ban, and if that is likely.
    pub ban_evasion: Option<bool>,
    /// In how many channels that share bans the user is banned, if that is a reason.
    pub shared_bans: Option<usize>,
}

/// How a suspicious user is treated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LowTrustStatus {
    /// Like everybody else.
    None,
    /// Messages are marked.
    Monitored,
    /// Only moderators see the messages.
    Restricted,
}

/// What became of a held message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldMessageStatus {
    /// It is in chat now.
    Approved,
    /// The moderators didn't allow it.
    Denied,
    /// It can't be sent any more.
    Invalid,
}

fn text(json: &Value, key: &str) -> String {
    json[key].as_str().unwrap_or_default().to_owned()
}

fn user(json: &Value, prefix: &str) -> EventUser {
    EventUser {
        login: text(json, &format!("{prefix}user_login")),
        name: text(json, &format!("{prefix}user_name")),
    }
}

fn texts(json: &Value) -> Vec<String> {
    let texts = json.as_array().into_iter().flatten();
    texts.filter_map(Value::as_str).map(str::to_owned).collect()
}

impl Event {
    /// Reads the event of a subscription such as `channel.moderate`. `None` if it isn't known or
    /// lacks something important.
    pub fn parse(subscription: &str, event: &Value) -> Option<Self> {
        let message_id = || text(event, "message_id");
        let kind = match subscription {
            "channel.moderate" => {
                let source = user(event, "source_broadcaster_");
                EventKind::Moderate {
                    moderator: user(event, "moderator_"),
                    source: (!source.login.is_empty()).then_some(source),
                    action: ModerateAction::parse(event)?,
                }
            }
            "automod.message.hold" => EventKind::AutomodHold(AutomodHold {
                message_id: message_id(),
                user: user(event, ""),
                text: text(&event["message"], "text"),
                reason: HoldReason::parse(event),
            }),
            "automod.message.update" => EventKind::AutomodUpdate {
                message_id: message_id(),
            },
            "channel.suspicious_user.message" => {
                let types = texts(&event["types"]);
                let has = |kind: &str| types.iter().any(|t| t == kind);
                let likely = event["ban_evasion_evaluation"] == "likely";
                let shared = event["shared_ban_channel_ids"].as_array();
                EventKind::SuspiciousMessage(SuspiciousMessage {
                    user: user(event, ""),
                    text: text(&event["message"], "text"),
                    status: LowTrustStatus::parse(event),
                    ban_evasion: has("ban_evader_detector").then_some(likely),
                    shared_bans: has("shared_channel_ban").then(|| shared.map_or(0, Vec::len)),
                })
            }
            "channel.suspicious_user.update" => EventKind::SuspiciousUpdate {
                moderator: user(event, "moderator_"),
                user: user(event, ""),
                status: LowTrustStatus::parse(event),
            },
            "channel.chat.user_message_hold" => EventKind::OwnMessageHeld {
                message_id: message_id(),
            },
            "channel.chat.user_message_update" => EventKind::OwnMessageUpdated {
                message_id: message_id(),
                status: match event["status"].as_str()? {
                    "approved" => HeldMessageStatus::Approved,
                    "denied" => HeldMessageStatus::Denied,
                    "invalid" => HeldMessageStatus::Invalid,
                    _ => return None,
                },
            },
            _ => return None,
        };
        Some(Self {
            channel: event["broadcaster_user_login"].as_str()?.to_owned(),
            kind,
        })
    }
}

impl ModerateAction {
    fn parse(event: &Value) -> Option<Self> {
        let action = event["action"].as_str()?;
        // Most actions have an object of the same name that says more.
        let details = &event[action];
        let user = || user(details, "");
        let mode = |mode, on| Self::Mode { mode, on };
        Some(match action {
            "ban" | "shared_chat_ban" => Self::Ban {
                user: user(),
                reason: text(details, "reason"),
            },
            "timeout" | "shared_chat_timeout" => Self::Timeout {
                user: user(),
                reason: text(details, "reason"),
                expires_at_ms: chat_util::helpers::unix_ms(details["expires_at"].as_str()?)?,
            },
            "unban" | "shared_chat_unban" => Self::Unban(user()),
            "untimeout" | "shared_chat_untimeout" => Self::Untimeout(user()),
            "clear" => Self::Clear,
            "emoteonly" => mode(RoomMode::EmoteOnly, true),
            "emoteonlyoff" => mode(RoomMode::EmoteOnly, false),
            "followers" => {
                let minutes = details["follow_duration_minutes"].as_i64();
                mode(RoomMode::Followers(minutes.unwrap_or(0)), true)
            }
            "followersoff" => mode(RoomMode::Followers(0), false),
            "uniquechat" => mode(RoomMode::UniqueChat, true),
            "uniquechatoff" => mode(RoomMode::UniqueChat, false),
            "slow" => {
                let seconds = details["wait_time_seconds"].as_i64();
                mode(RoomMode::Slow(seconds.unwrap_or(0)), true)
            }
            "slowoff" => mode(RoomMode::Slow(0), false),
            "subscribers" => mode(RoomMode::Subscribers, true),
            "subscribersoff" => mode(RoomMode::Subscribers, false),
            "delete" | "shared_chat_delete" => Self::Delete {
                user: user(),
                message_id: text(details, "message_id"),
                message: text(details, "message_body"),
            },
            "vip" => Self::Vip(user()),
            "unvip" => Self::Unvip(user()),
            "mod" => Self::Mod(user()),
            "unmod" => Self::Unmod(user()),
            "raid" => Self::Raid(user()),
            "unraid" => Self::Unraid(user()),
            "add_blocked_term"
            | "add_permitted_term"
            | "remove_blocked_term"
            | "remove_permitted_term" => {
                let terms = &event["automod_terms"];
                Self::AutomodTerms {
                    added: terms["action"] == "add",
                    list: text(terms, "list"),
                    terms: texts(&terms["terms"]),
                }
            }
            "approve_unban_request" | "deny_unban_request" => {
                let request = &event["unban_request"];
                Self::UnbanRequest {
                    approved: request["is_approved"] == true,
                    user: self::user(request, ""),
                    message: text(request, "moderator_message"),
                }
            }
            "warn" => Self::Warn {
                user: user(),
                reason: text(details, "reason"),
                rules: texts(&details["chat_rules_cited"]),
            },
            _ => return None,
        })
    }
}

impl HoldReason {
    fn parse(event: &Value) -> Self {
        match event["reason"].as_str().unwrap_or_default() {
            "automod" => Self::Automod {
                category: text(&event["automod"], "category"),
                level: event["automod"]["level"].as_i64().unwrap_or(0),
            },
            "blocked_term" => {
                let terms = event["blocked_term"]["terms_found"].as_array();
                let position = |term: &Value, key: &str| {
                    let position = term["boundary"][key].as_u64()?;
                    usize::try_from(position).ok()
                };
                let bounds =
                    |term| Some((position(term, "start_pos")?, position(term, "end_pos")?));
                Self::BlockedTerms(terms.into_iter().flatten().filter_map(bounds).collect())
            }
            other => Self::Other(other.to_owned()),
        }
    }
}

impl LowTrustStatus {
    fn parse(event: &Value) -> Self {
        match event["low_trust_status"].as_str() {
            Some("active_monitoring") => Self::Monitored,
            Some("restricted") => Self::Restricted,
            _ => Self::None,
        }
    }
}
