// SPDX-License-Identifier: MIT
//! Parsers for the chat events, and the system-line texts. Port of the event half of
//! `DggMessage.cpp` (the URL helpers are in [`crate::site`]).
//!
//! Times are Unix milliseconds. Where an event has no `timestamp`, the caller's `now_ms` is used.

use chat_util::format_time::format_time_secs;
use serde_json::Value;

use crate::json::{I64_LIMIT, bool_of, clamped_i64, i32_of, str_of, string_list};
use crate::md5;
use crate::site::site_url;
use crate::time::parse_iso_seconds;
use crate::user::DggUser;

/// The most rows of a Vestaboard kept (twice the real board).
pub const VESTABOARD_MAX_ROWS: usize = 12;
/// The most columns of a Vestaboard row kept (twice the real board).
pub const VESTABOARD_MAX_COLUMNS: usize = 44;

const MAX_POLL_OPTIONS: usize = 256;
/// In UTF-16 units, like `QString::truncate`.
const MAX_POLL_TEXT: usize = 512;

static NULL: Value = Value::Null;

fn field<'a>(obj: &'a Value, key: &str) -> &'a Value {
    obj.get(key).unwrap_or(&NULL)
}

fn int_of(obj: &Value, key: &str) -> i64 {
    clamped_i64(field(obj, key).as_f64().unwrap_or(0.0), I64_LIMIT)
}

fn to_i32(value: i64) -> i32 {
    i32::try_from(value.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0)
}

/// A number that the server may have sent as a string.
fn loose_i64(value: &Value, fallback: i64) -> i64 {
    match value {
        Value::Number(n) => clamped_i64(n.as_f64().unwrap_or(0.0), I64_LIMIT),
        Value::String(s) => s.trim().parse().unwrap_or(fallback),
        _ => fallback,
    }
}

/// An ISO date (JavaScript's `toISOString()`) or Unix milliseconds.
fn date_ms(value: &Value, fallback: i64) -> i64 {
    match value {
        Value::Number(n) => clamped_i64(n.as_f64().unwrap_or(0.0), I64_LIMIT),
        Value::String(s) => parse_iso_seconds(s).map_or(fallback, |seconds| {
            // `parse_iso_seconds` drops the fraction: add its first three digits back.
            let millis =
                s.get(19..)
                    .and_then(|rest| rest.strip_prefix('.'))
                    .map_or(0, |fraction| {
                        fraction
                            .bytes()
                            .take_while(u8::is_ascii_digit)
                            .chain(std::iter::repeat(b'0'))
                            .take(3)
                            .fold(0, |acc, digit| acc * 10 + i64::from(digit - b'0'))
                    });
            seconds.saturating_mul(1000).saturating_add(millis)
        }),
        _ => fallback,
    }
}

/// The event's `timestamp` (Unix ms), or `now_ms` if it has none.
#[must_use]
pub fn timestamp_ms(obj: &Value, now_ms: i64) -> i64 {
    obj.get("timestamp")
        .and_then(Value::as_f64)
        .map_or(now_ms, |value| clamped_i64(value, I64_LIMIT))
}

/// `md5(timestampMs + userId + text)` as lowercase hex, chat-gui's recipe to identify a message.
/// A user id of 0 (unknown) counts as empty.
#[must_use]
pub fn message_hash(timestamp_ms: i64, user_id: i64, text: &str) -> String {
    let mut input = timestamp_ms.to_string();
    if user_id != 0 {
        input.push_str(&user_id.to_string());
    }
    input.push_str(text);
    md5::hex_digest(input.as_bytes())
}

/// A `MSG` or `PRIVMSG` event with the derived values the message builder needs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggChatMessage {
    /// The author (for a whisper the user sent: the user themself).
    pub user: DggUser,
    /// The text exactly as sent, including a leading `/me `.
    pub raw_text: String,
    /// The text to show: `raw_text` without the `/me ` prefix.
    pub text: String,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
    /// Recognises a message that arrives twice.
    pub hash: String,
    /// The message started with `/me `.
    pub is_action: bool,
    /// Starts with `>` and the author may use greentext.
    pub greentext: bool,
    /// A private message, not a line of public chat.
    pub is_whisper: bool,
    /// Who a sent whisper went to.
    pub whisper_target: String,
}

/// Fills in `is_action`, `text` and `greentext` from `raw_text` and `user`.
pub fn apply_chat_text(msg: &mut DggChatMessage) {
    msg.is_action = msg
        .raw_text
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("/me "));
    let skip = if msg.is_action { 4 } else { 0 };
    msg.text = msg.raw_text[skip..].to_owned();
    msg.greentext =
        msg.text.starts_with('>') && (msg.user.is_subscriber() || msg.user.is_privileged());
}

fn message_base(obj: &Value, now_ms: i64) -> Option<DggChatMessage> {
    let user = DggUser::from_json(obj);
    let raw_text = str_of(obj, "data");
    if user.nick.is_empty() || raw_text.is_empty() {
        return None;
    }
    Some(DggChatMessage {
        user,
        raw_text,
        timestamp_ms: timestamp_ms(obj, now_ms),
        ..DggChatMessage::default()
    })
}

/// Parses a `MSG` payload. `None` if it has no nick or no text.
#[must_use]
pub fn parse_chat_message(obj: &Value, now_ms: i64) -> Option<DggChatMessage> {
    let mut msg = message_base(obj, now_ms)?;
    msg.hash = message_hash(msg.timestamp_ms, msg.user.id, &msg.raw_text);
    apply_chat_text(&mut msg);
    Some(msg)
}

/// Parses a `PRIVMSG` payload. `None` if it has no nick or no text.
#[must_use]
pub fn parse_whisper(obj: &Value, now_ms: i64) -> Option<DggChatMessage> {
    let mut msg = message_base(obj, now_ms)?;
    // `messageid` is a number or a string depending on the server
    let key = match field(obj, "messageid") {
        Value::Number(_) => int_of(obj, "messageid").to_string(),
        other => other.as_str().unwrap_or_default().to_owned(),
    };
    msg.hash = if key.is_empty() {
        let text = format!("pm|{}", msg.raw_text);
        message_hash(msg.timestamp_ms, msg.user.id, &text)
    } else {
        format!("pm|{key}")
    };
    // chat-gui shows a whisper as plain text: no /me, no greentext
    msg.text = msg.raw_text.clone();
    msg.is_whisper = true;
    Some(msg)
}

/// A `DEATH` event. The user is the one who died.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggDeath {
    /// Who died.
    pub user: DggUser,
    /// What the site shows after the nick.
    pub cause: String,
    /// How long the user is silenced for; 0 if not sent.
    pub duration_seconds: i64,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
}

/// Parses a `DEATH` payload. `None` if it has no nick.
#[must_use]
pub fn parse_death(obj: &Value, now_ms: i64) -> Option<DggDeath> {
    let user = DggUser::from_json(obj);
    if user.nick.is_empty() {
        return None;
    }
    Some(DggDeath {
        user,
        cause: str_of(obj, "data").trim().to_owned(),
        duration_seconds: int_of(obj, "duration"),
        timestamp_ms: timestamp_ms(obj, now_ms),
    })
}

/// Which paid or highlight event a [`DggSiteEvent`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DggSiteEventKind {
    /// `SUBSCRIPTION`
    Subscription,
    /// `GIFTSUB`
    GiftSub,
    /// `MASSGIFT`
    MassGift,
    /// `DONATION`
    Donation,
    /// `SPOTLIGHT`
    Spotlight,
}

impl DggSiteEventKind {
    /// The kind for an event name, or `None` for any other event.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "SUBSCRIPTION" => Self::Subscription,
            "GIFTSUB" => Self::GiftSub,
            "MASSGIFT" => Self::MassGift,
            "DONATION" => Self::Donation,
            "SPOTLIGHT" => Self::Spotlight,
            _ => return None,
        })
    }
}

/// A paid or highlight event of the site (C++ `DggEvent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggSiteEvent {
    /// Which event.
    pub kind: DggSiteEventKind,
    /// Who subscribed, gifted or donated, or the spotlighted author.
    pub user: DggUser,
    /// The receiver of a `GIFTSUB`.
    pub recipient: DggUser,
    /// The message that came with it.
    pub text: String,
    /// Subscription tier.
    pub tier: i32,
    /// `tierLabel`, or `Tier N`.
    pub tier_label: String,
    /// `DONATION`: US cents.
    pub amount_cents: i64,
    /// `SUBSCRIPTION`: months in a row, 0 if not sent.
    pub streak: i32,
    /// `MASSGIFT`: how many subs.
    pub quantity: i32,
    /// `SPOTLIGHT`: the moderator.
    pub spotlighted_by: String,
    /// `SPOTLIGHT`: the hash of the spotlighted message.
    pub message_key: String,
    /// Identifies the event.
    pub uuid: String,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
}

/// Parses a site event. `None` for another name or a payload missing what the kind needs.
#[must_use]
pub fn parse_site_event(name: &str, obj: &Value, now_ms: i64) -> Option<DggSiteEvent> {
    let kind = DggSiteEventKind::from_name(name)?;
    let mut user = DggUser::from_json(field(obj, "user"));
    let recipient = if kind == DggSiteEventKind::GiftSub {
        DggUser::from_json(field(obj, "recipient"))
    } else {
        DggUser::default()
    };
    if kind == DggSiteEventKind::Spotlight && user.nick.is_empty() {
        // the payload also has the author's nick at the top
        user.nick = str_of(obj, "nick");
    }
    let tier = to_i32(int_of(obj, "tier"));
    let mut tier_label = str_of(obj, "tierLabel");
    if tier_label.is_empty() && tier > 0 {
        tier_label = format!("Tier {tier}");
    }
    let event = DggSiteEvent {
        kind,
        user,
        recipient,
        text: str_of(obj, "data").trim().to_owned(),
        tier,
        tier_label,
        amount_cents: int_of(obj, "amount"),
        streak: to_i32(int_of(obj, "streak")),
        quantity: to_i32(int_of(obj, "quantity")),
        spotlighted_by: str_of(obj, "spotlightedBy"),
        message_key: str_of(obj, "key"),
        uuid: str_of(obj, "uuid"),
        timestamp_ms: timestamp_ms(obj, now_ms),
    };
    let incomplete = match kind {
        DggSiteEventKind::GiftSub => event.recipient.nick.is_empty(),
        DggSiteEventKind::Spotlight => event.user.nick.is_empty() || event.text.is_empty(),
        _ => false,
    };
    (!incomplete).then_some(event)
}

/// An `XPOST` event: a post on X shared in chat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggXPost {
    /// The X handle, without the `@`.
    pub handle: String,
    /// The text of the post.
    pub text: String,
    /// The link to the post.
    pub url: String,
    /// Identifies the event.
    pub uuid: String,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
}

/// Parses an `XPOST` payload. `None` without a handle (as the C++ code does, a missing link is
/// accepted).
#[must_use]
pub fn parse_xpost(obj: &Value, now_ms: i64) -> Option<DggXPost> {
    let raw = str_of(obj, "handle");
    let raw = raw.trim();
    let handle = raw.strip_prefix('@').unwrap_or(raw).to_owned();
    if handle.is_empty() {
        return None;
    }
    Some(DggXPost {
        handle,
        text: str_of(obj, "text").trim().to_owned(),
        url: str_of(obj, "url").trim().to_owned(),
        uuid: str_of(obj, "uuid"),
        timestamp_ms: timestamp_ms(obj, now_ms),
    })
}

/// A `PIN` event. An empty `text` means the pin was removed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggPin {
    /// Who pinned it.
    pub user: DggUser,
    /// The pinned text.
    pub text: String,
    /// Identifies the pin.
    pub uuid: String,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
}

impl DggPin {
    /// Nothing is pinned anymore.
    #[must_use]
    pub fn is_removal(&self) -> bool {
        self.text.is_empty()
    }
}

/// Parses a `PIN` payload. Never fails: a payload without text is a removal.
#[must_use]
pub fn parse_pin(obj: &Value, now_ms: i64) -> DggPin {
    DggPin {
        user: DggUser::from_json(obj),
        text: str_of(obj, "data").trim().to_owned(),
        uuid: str_of(obj, "uuid"),
        timestamp_ms: timestamp_ms(obj, now_ms),
    }
}

/// A running poll (`POLLSTART`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggPoll {
    /// Who started it.
    pub nick: String,
    /// The question.
    pub question: String,
    /// The options.
    pub options: Vec<String>,
    /// The votes of each option, one entry for each of `options`.
    pub totals: Vec<i64>,
    /// The votes cast in all.
    pub votes_cast: i64,
    /// Votes count by subscription tier.
    pub weighted: bool,
    /// Results are only sent when the poll ends.
    pub hidden: bool,
    /// The user may still vote.
    pub can_vote: bool,
    /// The option (1-based) the user voted for, 0 if none.
    pub my_vote: i32,
    /// How long the poll runs.
    pub duration_ms: i64,
    /// Start, on the local clock.
    pub started_at_ms: i64,
    /// End, on the local clock.
    pub ends_at_ms: i64,
    /// `POLLSTOP` came, or the connection was lost.
    pub ended: bool,
    /// The same for the same poll sent again after a reconnect.
    pub id: String,
}

fn truncate_utf16(text: &mut String, max_units: usize) {
    let mut units = 0;
    let end = text.char_indices().find_map(|(index, c)| {
        units += c.len_utf16();
        (units > max_units).then_some(index)
    });
    if let Some(end) = end {
        text.truncate(end);
    }
}

fn vote_totals(values: &[Value]) -> Vec<i64> {
    values.iter().map(|v| loose_i64(v, 0).max(0)).collect()
}

fn sum_of(totals: &[i64]) -> i64 {
    totals.iter().fold(0, |sum, &t| sum.saturating_add(t))
}

/// Parses a `POLLSTART` payload. `None` without a question or options.
#[must_use]
pub fn parse_poll_start(obj: &Value, now_ms: i64) -> Option<DggPoll> {
    let nick = str_of(obj, "nick");
    let mut question = str_of(obj, "question").trim().to_owned();
    let mut options = string_list(obj.get("options"));
    if question.is_empty() || options.is_empty() {
        return None;
    }
    // Server data that ends up in text layouts: cut what no real poll has.
    options.truncate(MAX_POLL_OPTIONS);
    for option in &mut options {
        truncate_utf16(option, MAX_POLL_TEXT);
    }
    truncate_utf16(&mut question, MAX_POLL_TEXT);

    // One total for each option, whatever the server sent
    let mut totals = field(obj, "totals")
        .as_array()
        .map_or_else(Vec::new, |values| vote_totals(values));
    totals.resize(options.len(), 0);
    let votes_cast = loose_i64(field(obj, "totalvotes"), sum_of(&totals)).max(0);

    let mut duration_ms = loose_i64(field(obj, "time"), 0);
    if duration_ms <= 0 {
        duration_ms = 30_000; // chat-gui's default
    }
    // `start` and `now` are on the server's clock; move the start to ours.
    let start_ms = date_ms(field(obj, "start"), now_ms);
    let offset_ms = date_ms(field(obj, "now"), now_ms).saturating_sub(now_ms);
    let id = format!("{nick}|{start_ms}|{question}");
    let started_at_ms = start_ms.saturating_sub(offset_ms);

    Some(DggPoll {
        nick,
        question,
        options,
        totals,
        votes_cast,
        weighted: bool_of(obj, "weighted"),
        hidden: bool_of(obj, "hidden"),
        can_vote: bool_of(obj, "canvote"),
        my_vote: to_i32(loose_i64(field(obj, "myvote"), 0).max(0)),
        duration_ms,
        started_at_ms,
        ends_at_ms: started_at_ms.saturating_add(duration_ms),
        ended: false,
        id,
    })
}

/// The final numbers of a `POLLSTOP`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggPollEnd {
    /// Votes of each option.
    pub totals: Vec<i64>,
    /// The votes cast in all.
    pub votes_cast: i64,
}

/// Parses a `POLLSTOP` payload. `None` if it carries no totals.
#[must_use]
pub fn parse_poll_stop(obj: &Value) -> Option<DggPollEnd> {
    let totals = vote_totals(field(obj, "totals").as_array()?);
    let votes_cast = loose_i64(field(obj, "totalvotes"), sum_of(&totals)).max(0);
    Some(DggPollEnd { totals, votes_cast })
}

/// A `VOTECAST` or `VOTECOUNTED` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DggPollVote {
    /// 1-based, 0 if not sent.
    pub option: i32,
    /// The weight of the vote.
    pub quantity: i64,
}

/// Parses a vote payload.
#[must_use]
pub fn parse_poll_vote(obj: &Value) -> DggPollVote {
    DggPollVote {
        option: to_i32(loose_i64(field(obj, "vote"), 0).max(0)),
        quantity: loose_i64(field(obj, "quantity"), 1).max(0),
    }
}

/// Which Vestaboard announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DggVestaboardKind {
    /// A design took the lead.
    Lead,
    /// The hourly reminder of the leader.
    Hourly,
    /// The auction ended and a new one began.
    Reset,
}

impl DggVestaboardKind {
    /// The kind for an event name, or `None` for any other event.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "VESTABOARD_LEAD" => Self::Lead,
            "VESTABOARD_HOURLY" => Self::Hourly,
            "VESTABOARD_RESET" => Self::Reset,
            _ => return None,
        })
    }
}

/// Someone who paid towards a design.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggContributor {
    /// Their name.
    pub name: String,
    /// US cents.
    pub amount_cents: i64,
}

/// A Vestaboard auction announcement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggVestaboard {
    /// Which announcement.
    pub kind: DggVestaboardKind,
    /// Empty for an hourly reminder without a submission.
    pub submitter: String,
    /// Who made the design.
    pub artist: String,
    /// US cents.
    pub total_cents: i64,
    /// Not just a contribution to an existing design.
    pub is_new_design: bool,
    /// Rows of tile codes.
    pub characters: Vec<Vec<i32>>,
    /// Who paid.
    pub contributors: Vec<DggContributor>,
    /// Identifies the event.
    pub uuid: String,
    /// Unix time in milliseconds.
    pub timestamp_ms: i64,
}

fn tile_row(row: &Value) -> Vec<i32> {
    row.as_array().map_or_else(Vec::new, |codes| {
        codes
            .iter()
            .take(VESTABOARD_MAX_COLUMNS)
            .map(|code| {
                let code = clamped_i64(code.as_f64().unwrap_or(0.0), I64_LIMIT);
                to_i32(code.clamp(-1000, 1000))
            })
            .collect()
    })
}

/// Parses a Vestaboard event. `None` for another name, or a lead or reset without a submitter.
#[must_use]
pub fn parse_vestaboard(name: &str, obj: &Value, now_ms: i64) -> Option<DggVestaboard> {
    let kind = DggVestaboardKind::from_name(name)?;
    let submitter = str_of(obj, "submitter").trim().to_owned();
    if kind != DggVestaboardKind::Hourly && submitter.is_empty() {
        return None;
    }
    let characters = field(obj, "characters")
        .as_array()
        .map_or_else(Vec::new, |rows| {
            rows.iter()
                .take(VESTABOARD_MAX_ROWS)
                .map(tile_row)
                .collect()
        });
    let contributors = field(obj, "contributors")
        .as_array()
        .map_or_else(Vec::new, |list| {
            list.iter()
                .map(|c| DggContributor {
                    name: str_of(c, "name"),
                    amount_cents: int_of(c, "amountCents"),
                })
                .filter(|c| !c.name.is_empty())
                .collect()
        });
    Some(DggVestaboard {
        kind,
        submitter,
        artist: str_of(obj, "artist").trim().to_owned(),
        total_cents: int_of(obj, "total"),
        is_new_design: bool_of(obj, "isNewDesign"),
        characters,
        contributors,
        uuid: str_of(obj, "uuid"),
        timestamp_ms: timestamp_ms(obj, now_ms),
    })
}

/// The line for `MUTE`, `UNMUTE`, `BAN` and `UNBAN`, worded like chat-gui. `None` for any other
/// event or a payload without a target.
#[must_use]
pub fn moderation_text(event: &str, obj: &Value) -> Option<String> {
    let target = str_of(obj, "data");
    if target.is_empty() {
        return None;
    }
    let moderator = DggUser::from_json(obj);
    // Nothing for the system user or when the event doesn't name one.
    let by = if moderator.is_system() || moderator.nick.is_empty() {
        String::new()
    } else {
        format!(" by {}", moderator.nick)
    };
    let done = match event {
        "MUTE" => {
            let seconds = int_of(obj, "duration");
            let duration = if seconds > 0 {
                format!(" for {}", format_time_secs(seconds, 4))
            } else {
                String::new()
            };
            return Some(if by.is_empty() {
                format!("{target} has been muted{duration}.")
            } else {
                format!("{target} muted{by}{duration}.")
            });
        }
        "UNMUTE" => "unmuted",
        "BAN" => "banned",
        "UNBAN" => "unbanned",
        _ => return None,
    };
    Some(if by.is_empty() {
        format!("{target} has been {done}.")
    } else {
        format!("{target} {done}{by}.")
    })
}

fn tier_text(tier: i32) -> String {
    if tier > 1 {
        format!(" (Tier {tier}+)")
    } else {
        String::new()
    }
}

/// The line for `SUBONLY`.
#[must_use]
pub fn sub_only_text(obj: &Value) -> String {
    let on = str_of(obj, "data") == "on";
    let tier = if on {
        tier_text(i32_of(obj, "tier").max(1))
    } else {
        String::new()
    };
    let state = if on { "enabled" } else { "disabled" };
    let nick = str_of(obj, "nick");
    let by = if nick.is_empty() {
        String::new()
    } else {
        format!(" by {nick}")
    };
    format!("Subscriber only mode{tier} {state}{by}.")
}

/// The texts chat-gui has for error codes that have no special handling.
fn known_error(code: &str) -> Option<&'static str> {
    Some(match code {
        "unknown" => "Unknown error, this usually indicates an internal problem :(",
        "nopermission" => "You do not have the required permissions to use that",
        "protocolerror" => "Invalid or badly formatted",
        "needlogin" => "You have to be logged in to use that",
        "msgempty" => "Message cannot be empty",
        "msgtoolong" => "Message cannot be longer than 512 characters",
        "invalidmsg" => "The message was invalid",
        "throttled" => "Throttled! You were trying to send messages too fast",
        "duplicate" => "The message is identical to the last one you sent",
        "submode" => "The channel is currently in subscriber only mode",
        "needbanreason" => "Providing a reason for the ban is mandatory",
        "privmsgbanned" => "Cannot send private messages while banned",
        "requiresocket" => "This chat requires WebSockets",
        "toomanyconnections" => "Only 5 concurrent connections allowed",
        "socketerror" => "Error contacting server",
        "privmsgaccounttooyoung" => "Your account is too recent to send private messages",
        "notfound" => "The user was not found",
        "notconnected" => "You have to be connected to use that",
        "activepoll" => "Poll already started.",
        "noactivepoll" => "No poll started.",
        "alreadyvoted" => "You have already voted!",
        "nochatting" => {
            "You aren't allowed to chat. Either you haven't picked a username, or a mod disabled \
             your privileges."
        }
        "duplicatephrase" => "Banned phrase already exists.",
        "nophrase" => "Banned phrase doesn't exist.",
        "invalidphrase" => {
            "Invalid phrase provided. Either the phrase was empty, or its regex was invalid."
        }
        "cantbanprotected" => "Protected users can't die.",
        _ => return None,
    })
}

/// A readable message for an `ERR` payload (`{"description": "<code>"}`).
#[must_use]
pub fn error_text(obj: &Value) -> String {
    let code = str_of(obj, "description");
    match code.as_str() {
        "banned" => format!(
            "You have been banned! Check your profile ({}) for more information. Subscribing or \
             donating removes non-permanent bans.",
            site_url("/profile")
        ),
        "muted" => {
            let seconds = int_of(obj, "muteTimeLeft");
            if seconds > 0 {
                format!(
                    "You are temporarily muted! You can chat again in {}. Subscribe or donate to \
                     remove the mute immediately.",
                    format_time_secs(seconds, 4)
                )
            } else {
                "You are temporarily muted! Subscribe or donate to remove the mute immediately."
                    .to_owned()
            }
        }
        "submode" => format!(
            "The channel is currently in subscriber only mode{}",
            tier_text(i32_of(obj, "tier").max(1))
        ),
        "bannedphrase" => format!(
            "Your message was blocked because it contained this banned phrase: \"{}\".",
            str_of(obj, "filtered")
        ),
        "" => "Unknown error.".to_owned(),
        other => known_error(other).map_or_else(|| other.to_owned(), str::to_owned),
    }
}

#[cfg(test)]
mod tests {
    use super::message_hash;

    #[test]
    fn hash_matches_chat_gui_recipe() {
        assert_eq!(
            message_hash(1_794_165_468_400, 167_779, "OOOO"),
            "12b94495cda14e88bc2760a8caa82b45"
        );
        assert_eq!(
            message_hash(1_794_165_468_400, 0, "hello"),
            "8e390221629e2a9cec1f1c502244a3bd"
        );
    }
}
