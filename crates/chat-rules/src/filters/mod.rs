// SPDX-License-Identifier: MIT
//! The filter expression language, such as `message.content contains "cake" && !flags.whisper`.
//!
//! Ported from `src/controllers/filters/`. A filter is parsed and type-checked once, then run
//! against a [`Subject`], which is what it may ask about a message.

mod eval;
mod parse;
mod record;

use std::collections::HashMap;

use chat_model::{
    color::Rgba,
    flags::MessageFlags,
    message::{Message, TwitchBadge},
};

pub use eval::Value;
pub use record::{FilterRecord, FilterSet, SavedFilter};

/// The type of a filter or of a part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    /// Text.
    String,
    /// A whole number.
    Int,
    /// Yes or no.
    Bool,
    /// A colour.
    Color,
    /// A pattern, `r"..."` or `ri"..."`.
    RegularExpression,
    /// A list of mixed types.
    List,
    /// A list of text only.
    StringList,
    /// `{r"...", 1}`: a pattern and the group to capture.
    MatchingSpecifier,
}

impl Type {
    fn is_list(self) -> bool {
        matches!(
            self,
            Self::List | Self::StringList | Self::MatchingSpecifier
        )
    }
}

/// What filters can ask about a message and its channel.
#[derive(Debug, Clone, Copy, Default)]
pub struct Subject<'a> {
    /// The sender's Twitch badges.
    pub twitch_badges: &'a [TwitchBadge],
    /// Extra data per Twitch badge, such as months subscribed.
    pub twitch_badge_infos: Option<&'a HashMap<String, String>>,
    /// Badges from other providers.
    pub external_badges: &'a [String],
    /// The colour of the sender's name.
    pub color: Option<Rgba>,
    /// The sender's display name.
    pub display_name: &'a str,
    /// The sender's id on the platform.
    pub user_id: &'a str,
    /// The channel the message is in.
    pub channel_name: &'a str,
    /// Bits cheered.
    pub bits: u32,
    /// The message's flags.
    pub flags: MessageFlags,
    /// What was said.
    pub text: &'a str,
    /// The channel point reward's id, title and cost.
    pub reward: Option<(&'a str, &'a str, i32)>,
    /// The channel is live. Only Twitch channels report it.
    pub channel_live: bool,
    /// The channel is the Twitch `/watching` one.
    pub channel_watching: bool,
}

impl<'a> Subject<'a> {
    /// The parts of `message`. `channel_live` and `channel_watching` are left false.
    #[must_use]
    pub fn of<Img, Set>(message: &'a Message<Img, Set>) -> Self {
        Self {
            twitch_badges: &message.twitch_badges,
            twitch_badge_infos: Some(&message.twitch_badge_infos),
            external_badges: &message.external_badges,
            color: message.username_color,
            display_name: &message.display_name,
            user_id: &message.user_id,
            channel_name: &message.channel_name,
            bits: message.bits,
            flags: message.flags.get(),
            text: &message.message_text,
            reward: message
                .reward
                .as_ref()
                .map(|reward| (reward.id.as_str(), reward.title.as_str(), reward.cost)),
            channel_live: false,
            channel_watching: false,
        }
    }
}

/// What a filter can ask about, with what the settings call it (`VALID_IDENTIFIERS_MAP`).
pub const VARIABLES: [(&str, &str); 36] = [
    ("author.badges", "author badges"),
    ("author.color", "author color"),
    ("author.external_badges", "author external badges"),
    ("author.name", "author name"),
    ("author.no_color", "author has no color?"),
    ("author.sub_length", "author sub length"),
    ("author.subbed", "author subscribed?"),
    ("author.user_id", "author user id"),
    ("bits.amount", "bits cheered"),
    ("channel.live", "channel live?"),
    ("channel.name", "channel name"),
    ("channel.watching", "/watching channel?"),
    ("flags.action", "action/me message?"),
    ("flags.announcement", "announcement message?"),
    ("flags.automod", "automod message?"),
    ("flags.cheer_message", "cheer message?"),
    ("flags.elevated_message", "deprecated"),
    ("flags.first_message", "first message?"),
    ("flags.highlighted", "highlighted?"),
    ("flags.hype_chat", "deprecated"),
    ("flags.monitored", "monitored message?"),
    ("flags.points_redeemed", "redeemed points?"),
    ("flags.reply", "reply message?"),
    ("flags.restricted", "restricted message?"),
    ("flags.reward_message", "channel point reward message?"),
    ("flags.shared", "shared message?"),
    ("flags.similar", "unique chat (r9k) filtered message?"),
    ("flags.sub_message", "sub/resub message?"),
    ("flags.system_message", "system message?"),
    ("flags.watch_streak", "watch streak message?"),
    ("flags.whisper", "whisper message?"),
    ("message.content", "message text"),
    ("message.length", "message length"),
    ("reward.cost", "point reward cost"),
    ("reward.id", "point reward id"),
    ("reward.title", "point reward title"),
];

/// A parsed and type-checked filter.
#[derive(Debug, Clone)]
pub struct Filter {
    expression: parse::Expr,
    return_type: Type,
}

impl Filter {
    /// Parses `text`.
    ///
    /// # Errors
    /// What is wrong with it, in the words of the C++.
    pub fn parse(text: &str) -> Result<Self, String> {
        let expression = parse::parse(text)?;
        let return_type = expression.synthesize_type().map_err(|ill| {
            format!(
                "{}\n\nProblem occurred here:\n{}",
                ill.message,
                ill.expr.filter_string()
            )
        })?;
        Ok(Self {
            expression,
            return_type,
        })
    }

    /// What it evaluates to.
    #[must_use]
    pub fn return_type(&self) -> Type {
        self.return_type
    }

    /// Runs it.
    #[must_use]
    pub fn execute<'s>(&'s self, subject: &Subject<'_>) -> Value<'s> {
        self.expression.execute(subject)
    }

    /// It with every bracket written out (`filterString`).
    #[must_use]
    pub fn text(&self) -> String {
        self.expression.filter_string()
    }

    /// Whether the result counts as true (`QVariant::toBool`).
    #[must_use]
    pub fn matches(&self, subject: &Subject<'_>) -> bool {
        self.execute(subject).to_bool().unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_variable_parses() {
        for (name, _) in VARIABLES {
            assert!(Filter::parse(name).is_ok(), "{name}");
        }
    }
}
