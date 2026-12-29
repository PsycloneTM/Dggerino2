// SPDX-License-Identifier: MIT
//! What went wrong with a request. Ported from `src/providers/twitch/api/HelixEnums.hpp` and the
//! `onError` handlers in `Helix.cpp`.

use std::fmt;

use chat_net::NetworkResult;
use serde_json::Value;

/// The kind of an error. The C++ has an enum for each method with the kinds that it gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// Anything else.
    Unknown,
    /// Twitch's message can be shown as it is.
    Forwarded,
    /// The login lacks a permission, so the user has to log in again.
    UserMissingScope,
    /// The user may not do that in this channel.
    UserNotAuthorized,
    /// The login is not valid.
    UserNotAuthenticated,
    /// Only the streamer may do that.
    UserNotBroadcaster,
    /// Too many requests.
    Ratelimited,
    /// Someone else is changing the same thing.
    ConflictingOperation,
    /// A number is too small or too large.
    OutOfRange,
    /// Clips can't be made right now.
    ClipsUnavailable,
    /// The channel allows no clips.
    ClipsDisabled,
    /// The channel allows clips only from some users.
    ClipsRestricted,
    /// The category allows no clips.
    ClipsRestrictedCategory,
    /// Another moderator was faster.
    MessageAlreadyProcessed,
    /// There is no such held message.
    MessageNotFound,
    /// The message to delete is gone or can't be deleted.
    MessageUnavailable,
    /// Not a colour, or one that needs Turbo.
    InvalidColor,
    /// The user is a moderator already.
    TargetAlreadyModded,
    /// The user is a VIP and can't be a moderator.
    TargetIsVip,
    /// The user is no moderator.
    TargetNotModded,
    /// The user is not banned.
    TargetNotBanned,
    /// The user is banned already.
    TargetBanned,
    /// This user can't be banned.
    CannotBanUser,
    /// This user can't be warned.
    CannotWarnUser,
    /// A channel can't raid itself.
    CantRaidYourself,
    /// There is no raid to cancel.
    NoRaidPending,
    /// Whispers need a verified phone number.
    NoVerifiedPhone,
    /// The other user takes no whispers from this one.
    RecipientBlockedUser,
    /// A user can't whisper to themselves.
    WhisperSelf,
    /// A channel can't give itself a shoutout.
    UserIsBroadcaster,
    /// The channel is not live.
    BroadcasterNotStreaming,
    /// Only the streamer's own login may do that.
    TokenMustMatchBroadcaster,
    /// The commercial has no length.
    MissingLengthParameter,
    /// The user may not change shield mode.
    MissingPermission,
    /// Not allowed.
    Forbidden,
    /// The message is too long.
    MessageTooLarge,
    /// Twitch does not understand the request.
    BadRequest,
    /// The login is not valid for the subscription.
    Unauthorized,
    /// The subscription exists already.
    Conflict,
    /// The EventSub session is gone.
    NoSession,
    /// A value of the pin is wrong.
    InvalidParameter,
    /// There is no such message or pin.
    NotFound,
    /// The message is pinned already.
    AlreadyPinned,
    /// There is no such channel.
    InvalidBroadcasterId,
}

/// Why a request failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelixError {
    /// The kind.
    pub kind: ErrorKind,
    /// What Twitch or the network said. It can be empty.
    pub message: String,
    /// The HTTP status, if there was an answer. 401 for streams and channels means that the login
    /// expired.
    pub status: Option<u16>,
}

impl fmt::Display for HelixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for HelixError {}

/// What Twitch's message has to look like. All but [`Self::Has`] ignore case, as in C++.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Text {
    /// Anything.
    Any,
    /// Exactly this.
    Is(&'static str),
    /// Begins with this.
    Starts(&'static str),
    /// Contains this.
    Has(&'static str),
    /// Contains this in any case.
    HasNoCase(&'static str),
}

impl Text {
    fn matches(self, message: &str) -> bool {
        match self {
            Self::Any => true,
            Self::Is(text) => message.eq_ignore_ascii_case(text),
            Self::Starts(text) => message
                .get(..text.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(text)),
            Self::Has(text) => message.contains(text),
            Self::HasNoCase(text) => message
                .to_ascii_lowercase()
                .contains(&text.to_ascii_lowercase()),
        }
    }
}

/// What the message of an error is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wording {
    /// What Twitch said, even if that is nothing.
    Twitch,
    /// What Twitch said, or the network error.
    TwitchOrNetwork,
    /// The network error.
    Network,
    /// What Twitch said, or for status 500 that Twitch is broken.
    TwitchOrBroken500,
    /// What Twitch said, or that Twitch is broken.
    TwitchOrBroken,
    /// Like [`Self::TwitchOrBroken`], with the network error.
    TwitchOrBrokenWithReason,
}

/// How the errors of a method are told apart.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Errors {
    /// The first that fits gives the kind.
    pub rules: &'static [(u16, Text, ErrorKind)],
    /// The kind for other statuses.
    pub other: ErrorKind,
    /// The kind when there is no answer.
    pub no_answer: ErrorKind,
    /// The message.
    pub wording: Wording,
}

impl Errors {
    pub(crate) const fn new(rules: &'static [(u16, Text, ErrorKind)]) -> Self {
        Self {
            rules,
            other: ErrorKind::Unknown,
            no_answer: ErrorKind::Unknown,
            wording: Wording::Twitch,
        }
    }

    /// For methods whose errors have no kinds.
    pub(crate) const PLAIN: Self = Self::new(&[]).wording(Wording::TwitchOrNetwork);

    pub(crate) const fn other(mut self, other: ErrorKind) -> Self {
        self.other = other;
        self
    }

    pub(crate) const fn no_answer(mut self, no_answer: ErrorKind) -> Self {
        self.no_answer = no_answer;
        self
    }

    pub(crate) const fn wording(mut self, wording: Wording) -> Self {
        self.wording = wording;
        self
    }

    /// The error for a failed request.
    pub(crate) fn read(&self, result: &NetworkResult) -> HelixError {
        let Some(status) = result.status() else {
            return HelixError {
                kind: self.no_answer,
                message: result.format_error(),
                status: None,
            };
        };
        let json = result.parse_json().unwrap_or_default();
        let message = json.get("message").and_then(Value::as_str);
        let message = message.unwrap_or_default();
        let kind = self
            .rules
            .iter()
            .find(|(code, text, _)| *code == status && text.matches(message))
            .map_or(self.other, |(_, _, kind)| *kind);
        let broken = "Twitch internal server error";
        let message = match self.wording {
            Wording::Network => result.format_error(),
            _ if !message.is_empty() => message.to_owned(),
            Wording::TwitchOrNetwork => result.format_error(),
            Wording::TwitchOrBroken500 if status == 500 => broken.to_owned(),
            Wording::TwitchOrBroken => broken.to_owned(),
            Wording::TwitchOrBrokenWithReason => format!("{broken} ({})", result.format_error()),
            Wording::Twitch | Wording::TwitchOrBroken500 => String::new(),
        };
        HelixError {
            kind,
            message,
            status: Some(status),
        }
    }
}
