// SPDX-License-Identifier: MIT
//! Message search predicates. Ported from `src/messages/search/*`.

#![allow(missing_docs)]

use chat_model::message::Message;

use chat_util::link_parser::parse as parse_link;
use pcre2::bytes::{Regex, RegexBuilder};
use std::collections::HashSet;

/// Base trait for message predicates.
/// Ported from `MessagePredicate` in `MessagePredicate.hpp`.
pub trait MessagePredicate<Img = (), Set = ()>: Send + Sync {
    /// Checks whether this predicate applies to the passed message.
    fn applies_to(&self, message: &Message<Img, Set>) -> bool;

    /// Returns a description of this predicate for debugging/UI.
    fn description(&self) -> String;
}

/// A predicate that matches messages by author (login or display name).
/// Ported from `AuthorPredicate` in `AuthorPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct AuthorPredicate {
    authors: HashSet<String>,
    negate: bool,
}

impl AuthorPredicate {
    pub fn new(authors: &str, negate: bool) -> Self {
        // Chatterino skips only empty comma-separated entries; it does not
        // trim the values before matching.
        let authors = authors
            .split(',')
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase)
            .collect();
        Self { authors, negate }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for AuthorPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        let login_match = self.authors.contains(&message.login_name.to_lowercase());
        let display_match = self.authors.contains(&message.display_name.to_lowercase());
        let result = login_match || display_match;
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!(
            "Author: {} (negate: {})",
            self.authors.iter().cloned().collect::<Vec<_>>().join(", "),
            self.negate
        )
    }
}

/// A predicate that matches messages by Twitch badges.
/// Ported from `BadgePredicate` in `BadgePredicate.cpp`.
#[derive(Debug, Clone)]
pub struct BadgePredicate {
    badges: HashSet<String>,
    negate: bool,
}

impl BadgePredicate {
    pub fn new(badges: &str, negate: bool) -> Self {
        let mut badge_set = HashSet::new();
        for badge in badges.split(',').filter(|value| !value.is_empty()) {
            let badge = badge.to_lowercase();
            let normalized = match badge.as_str() {
                "mod" => "moderator",
                "sub" => "subscriber",
                "prime" => "premium",
                _ => &badge,
            };
            badge_set.insert(normalized.to_string());
        }
        Self {
            badges: badge_set,
            negate,
        }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for BadgePredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        let result = message
            .twitch_badges
            .iter()
            .any(|badge| self.badges.contains(&badge.key.to_lowercase()));
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!(
            "Badge: {} (negate: {})",
            self.badges.iter().cloned().collect::<Vec<_>>().join(", "),
            self.negate
        )
    }
}

/// A predicate that matches messages by channel name.
/// Ported from `ChannelPredicate` in `ChannelPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct ChannelPredicate {
    channels: HashSet<String>,
    negate: bool,
}

impl ChannelPredicate {
    pub fn new(channels: &str, negate: bool) -> Self {
        let channels = channels
            .split(',')
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase)
            .collect();
        Self { channels, negate }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for ChannelPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        let result = self.channels.contains(&message.channel_name.to_lowercase());
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!(
            "Channel: {} (negate: {})",
            self.channels.iter().cloned().collect::<Vec<_>>().join(", "),
            self.negate
        )
    }
}

/// A predicate that matches messages containing links.
/// Ported from `LinkPredicate` in `LinkPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct LinkPredicate {
    negate: bool,
}

impl LinkPredicate {
    pub fn new(negate: bool) -> Self {
        Self { negate }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for LinkPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        // The C++ implementation splits on literal spaces, not all Unicode
        // whitespace characters. Preserve that behaviour for tabs/newlines.
        let result = message
            .message_text
            .split(' ')
            .filter(|word| !word.is_empty())
            .any(|word| parse_link(word).is_some());
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!("Has link (negate: {})", self.negate)
    }
}

/// A predicate that matches messages by message flags.
/// Ported from `MessageFlagsPredicate` in `MessageFlagsPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct MessageFlagsPredicate {
    flags: chat_model::flags::MessageFlags,
    negate: bool,
}

impl MessageFlagsPredicate {
    pub fn new(flags: &str, negate: bool) -> Self {
        use chat_model::flags::MessageFlags;
        let mut flag_set = MessageFlags::empty();

        for flag in flags.split(',').filter(|value| !value.is_empty()) {
            // Chatterino's message flag names are case-sensitive and aren't
            // trimmed; accepting variants here would silently change rules.
            match flag {
                "deleted" | "disabled" => flag_set.insert(MessageFlags::DISABLED),
                "sub" | "subscription" => flag_set.insert(MessageFlags::SUBSCRIPTION),
                "timeout" | "ban" => flag_set.insert(MessageFlags::TIMEOUT),
                "highlighted" => flag_set.insert(MessageFlags::HIGHLIGHTED),
                "system" => flag_set.insert(MessageFlags::SYSTEM),
                "first-msg" => flag_set.insert(MessageFlags::FIRST_MESSAGE),
                "cheer-msg" => flag_set.insert(MessageFlags::CHEER_MESSAGE),
                "redemption" => {
                    flag_set.insert(MessageFlags::REDEEMED_CHANNEL_POINT_REWARD);
                    flag_set.insert(MessageFlags::REDEEMED_HIGHLIGHT);
                }
                "reply" => flag_set.insert(MessageFlags::REPLY_MESSAGE),
                "restricted" => flag_set.insert(MessageFlags::RESTRICTED_MESSAGE),
                "monitored" => flag_set.insert(MessageFlags::MONITORED_MESSAGE),
                "shared" => flag_set.insert(MessageFlags::SHARED_MESSAGE),
                "watch-streak" => flag_set.insert(MessageFlags::WATCH_STREAK),
                "announcement" => flag_set.insert(MessageFlags::ANNOUNCEMENT),
                _ => {}
            };
        }

        Self {
            flags: flag_set,
            negate,
        }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for MessageFlagsPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        let message_flags = message.flags.get();

        let result = if self.flags.contains(chat_model::flags::MessageFlags::SYSTEM)
            && !self
                .flags
                .contains(chat_model::flags::MessageFlags::TIMEOUT)
        {
            message_flags.intersects(self.flags)
                && !message_flags.contains(chat_model::flags::MessageFlags::TIMEOUT)
        } else {
            message_flags.intersects(self.flags)
        };

        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!("Flags: {:?} (negate: {})", self.flags, self.negate)
    }
}

/// A predicate that matches messages by regex.
/// Ported from `RegexPredicate` in `RegexPredicate.cpp`.
#[derive(Debug)]
pub struct RegexPredicate {
    regex: Option<Regex>,
    pattern: String,
    negate: bool,
}

impl RegexPredicate {
    /// Compiles using PCRE2, matching Chatterino's QRegularExpression
    /// semantics (including look-around and backreferences). An invalid
    /// pattern is retained as a non-matching predicate, as in Chatterino.
    pub fn new(pattern: &str, negate: bool) -> Self {
        let regex = RegexBuilder::new()
            // QRegularExpression is used with CaseInsensitiveOption only in
            // this predicate. Keep UCP disabled here; the ADR assigns UCP to
            // nickname/ignore/highlight patterns only.
            .utf(true)
            .caseless(true)
            .build(pattern)
            .ok();
        Self {
            regex,
            pattern: pattern.to_owned(),
            negate,
        }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for RegexPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        // A runtime PCRE2 limit/error and an invalid expression are
        // non-matches in Chatterino. Negation is applied afterwards.
        let result = self
            .regex
            .as_ref()
            .and_then(|regex| regex.is_match(message.message_text.as_bytes()).ok())
            .unwrap_or(false);
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!("Regex: {} (negate: {})", self.pattern, self.negate)
    }
}

/// A predicate that matches messages by substring (case-insensitive).
/// Ported from `SubstringPredicate` in `SubstringPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct SubstringPredicate {
    search: String,
}

impl SubstringPredicate {
    pub fn new(search: &str) -> Self {
        Self {
            search: search.to_lowercase(),
        }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for SubstringPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        message.search_text.to_lowercase().contains(&self.search)
    }

    fn description(&self) -> String {
        format!("Substring: {}", self.search)
    }
}

/// A predicate that matches messages by sub tier.
/// Ported from `SubtierPredicate` in `SubtierPredicate.cpp`.
#[derive(Debug, Clone)]
pub struct SubtierPredicate {
    subtiers: HashSet<char>,
    negate: bool,
}

impl SubtierPredicate {
    pub fn new(subtiers: &str, negate: bool) -> Self {
        // C++ stores each comma-separated string verbatim and compares it
        // with the single tier character. A token like "10" must not match
        // tier "1", and surrounding spaces are significant.
        let subtiers = subtiers
            .split(',')
            .filter_map(|value| {
                let mut chars = value.chars();
                let first = chars.next()?;
                chars.next().is_none().then_some(first)
            })
            .collect();
        Self { subtiers, negate }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for SubtierPredicate {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        // Chatterino returns as soon as it encounters the first subscriber
        // badge. Do not keep scanning: duplicate subscriber badges with
        // conflicting values must not change the result.
        let result = message
            .twitch_badges
            .iter()
            .find(|badge| badge.key == "subscriber")
            .is_some_and(|badge| {
                let tier_char = if badge.value.len() > 3 {
                    badge.value.chars().next().unwrap_or('1')
                } else {
                    '1'
                };
                self.subtiers.contains(&tier_char)
            });
        if self.negate { !result } else { result }
    }

    fn description(&self) -> String {
        format!(
            "Sub tier: {} (negate: {})",
            self.subtiers.iter().collect::<String>(),
            self.negate
        )
    }
}

/// Compound predicate that combines multiple predicates with AND logic.
pub struct AndPredicate<Img = (), Set = ()> {
    predicates: Vec<Box<dyn MessagePredicate<Img, Set>>>,
}

impl<Img, Set> AndPredicate<Img, Set> {
    pub fn new(predicates: Vec<Box<dyn MessagePredicate<Img, Set>>>) -> Self {
        Self { predicates }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for AndPredicate<Img, Set> {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        self.predicates.iter().all(|p| p.applies_to(message))
    }

    fn description(&self) -> String {
        format!(
            "AND({})",
            self.predicates
                .iter()
                .map(|p| p.description())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

/// Compound predicate that combines multiple predicates with OR logic.
pub struct OrPredicate<Img = (), Set = ()> {
    predicates: Vec<Box<dyn MessagePredicate<Img, Set>>>,
}

impl<Img, Set> OrPredicate<Img, Set> {
    pub fn new(predicates: Vec<Box<dyn MessagePredicate<Img, Set>>>) -> Self {
        Self { predicates }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for OrPredicate<Img, Set> {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        self.predicates.iter().any(|p| p.applies_to(message))
    }

    fn description(&self) -> String {
        format!(
            "OR({})",
            self.predicates
                .iter()
                .map(|p| p.description())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

/// Compound predicate that negates another predicate.
pub struct NotPredicate<Img = (), Set = ()> {
    predicate: Box<dyn MessagePredicate<Img, Set>>,
}

impl<Img, Set> NotPredicate<Img, Set> {
    pub fn new(predicate: Box<dyn MessagePredicate<Img, Set>>) -> Self {
        Self { predicate }
    }
}

impl<Img, Set> MessagePredicate<Img, Set> for NotPredicate<Img, Set> {
    fn applies_to(&self, message: &Message<Img, Set>) -> bool {
        !self.predicate.applies_to(message)
    }

    fn description(&self) -> String {
        format!("NOT({})", self.predicate.description())
    }
}

/// The predicates of a search query (`SearchPopup::parsePredicates`); a message has to satisfy
/// all of them. `name:value` or `name:"a value"` is a filter, which `!` or `-` in front
/// negates; anything else is text the message must have.
pub fn parse_search<Img, Set>(query: &str) -> Vec<Box<dyn MessagePredicate<Img, Set>>> {
    let mut predicates = Vec::new();
    let mut rest = query.trim_start();
    while !rest.is_empty() {
        let (length, predicate) = next_predicate(rest);
        predicates.push(predicate);
        rest = rest[length..].trim_start();
    }
    predicates
}

/// The predicate `text` starts with, and how many bytes of it that takes.
fn next_predicate<Img, Set>(text: &str) -> (usize, Box<dyn MessagePredicate<Img, Set>>) {
    let word = text.find(char::is_whitespace).unwrap_or(text.len());
    let plain = || -> (usize, Box<dyn MessagePredicate<Img, Set>>) {
        (word, Box::new(SubstringPredicate::new(&text[..word])))
    };

    let negate = text.starts_with(['!', '-']);
    let named = &text[usize::from(negate)..];
    let name_length = named
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(named.len());
    let (name, after) = named.split_at(name_length);
    let Some(value) = after.strip_prefix(':').filter(|_| !name.is_empty()) else {
        return plain();
    };
    // a quoted value may hold spaces, and has at least one character
    let quoted = value.strip_prefix('"').and_then(|inside| {
        let first = inside.chars().next()?.len_utf8();
        let close = inside[first..].find('"')? + first;
        Some(close + 2)
    });
    let value_length =
        quoted.unwrap_or_else(|| value.find(char::is_whitespace).unwrap_or(value.len()));
    if value_length == 0 {
        return plain();
    }
    let length = text.len() - value.len() + value_length;
    let value = &value[..value_length];
    let value = value.strip_prefix('"').unwrap_or(value);
    let value = value.strip_suffix('"').unwrap_or(value);
    let predicate: Box<dyn MessagePredicate<Img, Set>> = match name {
        "from" => Box::new(AuthorPredicate::new(value, negate)),
        "badge" => Box::new(BadgePredicate::new(value, negate)),
        "subtier" => Box::new(SubtierPredicate::new(value, negate)),
        "has" if value == "link" => Box::new(LinkPredicate::new(negate)),
        "in" => Box::new(ChannelPredicate::new(value, negate)),
        "is" => Box::new(MessageFlagsPredicate::new(value, negate)),
        "regex" => Box::new(RegexPredicate::new(value, negate)),
        _ => Box::new(SubstringPredicate::new(&text[..length])),
    };
    (length, predicate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chat_model::message::{Message, TwitchBadge};

    fn make_message(text: &str, login: &str, display: &str, channel: &str) -> Message<(), ()> {
        let mut msg = Message::new();
        msg.message_text = text.to_string();
        msg.search_text = text.to_string().to_lowercase();
        msg.login_name = login.to_string();
        msg.display_name = display.to_string();
        msg.channel_name = channel.to_string();
        msg
    }

    #[test]
    fn test_author_predicate() {
        let pred = AuthorPredicate::new("forsen, pajlada", false);
        let msg = make_message("hello", "forsen", "Forsen", "forsen");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("hello", "other", "Other", "forsen");
        assert!(!pred.applies_to(&msg2));

        let pred_neg = AuthorPredicate::new("forsen", true);
        assert!(!pred_neg.applies_to(&msg));
        assert!(pred_neg.applies_to(&msg2));
    }

    #[test]
    fn test_badge_predicate() {
        let pred = BadgePredicate::new("MOD,sub", false);
        let mut msg = make_message("hello", "forsen", "Forsen", "forsen");
        msg.twitch_badges.push(TwitchBadge::new("moderator", "1"));
        assert!(pred.applies_to(&msg));

        let mut msg2 = make_message("hello", "forsen", "Forsen", "forsen");
        msg2.twitch_badges.push(TwitchBadge::new("subscriber", "1"));
        assert!(pred.applies_to(&msg2));

        let mut msg3 = make_message("hello", "forsen", "Forsen", "forsen");
        msg3.twitch_badges.push(TwitchBadge::new("vip", "1"));
        assert!(!pred.applies_to(&msg3));
    }

    #[test]
    fn comma_predicates_preserve_chatterino_whitespace_semantics() {
        let author = AuthorPredicate::new("forsen, pajlada", false);
        assert!(author.applies_to(&make_message("x", "forsen", "Forsen", "channel")));
        assert!(!author.applies_to(&make_message("x", "pajlada", "Pajlada", "channel")));

        let channel = ChannelPredicate::new("forsen, pajlada", false);
        assert!(!channel.applies_to(&make_message("x", "user", "User", "pajlada")));
    }

    #[test]
    fn test_channel_predicate() {
        let pred = ChannelPredicate::new("forsen, pajlada", false);
        let msg = make_message("hello", "user", "User", "forsen");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("hello", "user", "User", "other");
        assert!(!pred.applies_to(&msg2));
    }

    #[test]
    fn test_link_predicate() {
        let pred = LinkPredicate::new(false);
        let msg = make_message("check https://example.com", "user", "User", "channel");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("no links here", "user", "User", "channel");
        assert!(!pred.applies_to(&msg2));
    }

    #[test]
    fn test_substring_predicate() {
        let pred = SubstringPredicate::new("hello");
        let msg = make_message("hello world", "user", "User", "channel");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("goodbye world", "user", "User", "channel");
        assert!(!pred.applies_to(&msg2));
    }

    #[test]
    fn test_regex_predicate() {
        let pred = RegexPredicate::new(r"\d+", false);
        let msg = make_message("user123", "user", "User", "channel");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("username", "user", "User", "channel");
        assert!(!pred.applies_to(&msg2));

        // QRegularExpression uses PCRE-compatible syntax. The Rust `regex`
        // crate does not support look-around, so this guards the chosen engine.
        let lookahead = RegexPredicate::new(r"foo(?=bar)", false);
        assert!(lookahead.applies_to(&make_message("FOOBAR", "user", "User", "channel")));
        assert!(!lookahead.applies_to(&make_message("FOOBAZ", "user", "User", "channel")));

        // Chatterino enables case-insensitive matching here but does not set
        // PCRE2_UCP. In UTF mode, shorthand classes therefore retain the
        // non-UCP behavior specified by ADR-004.
        let ascii_word = RegexPredicate::new(r"\w+", false);
        assert!(!ascii_word.applies_to(&make_message("é", "user", "User", "channel")));
        assert!(ascii_word.applies_to(&make_message("word", "user", "User", "channel")));

        let invalid = RegexPredicate::new("[", false);
        assert!(!invalid.applies_to(&make_message("anything", "user", "User", "channel")));
        let invalid_negated = RegexPredicate::new("[", true);
        assert!(invalid_negated.applies_to(&make_message("anything", "user", "User", "channel")));
    }

    #[test]
    fn test_subtier_predicate() {
        let pred = SubtierPredicate::new("1,3", false);
        let mut msg = make_message("hello", "user", "User", "channel");
        msg.twitch_badges
            .push(TwitchBadge::new("subscriber", "1000"));
        assert!(pred.applies_to(&msg));

        let mut msg2 = make_message("hello", "user", "User", "channel");
        msg2.twitch_badges
            .push(TwitchBadge::new("subscriber", "3000"));
        assert!(pred.applies_to(&msg2));

        let mut msg3 = make_message("hello", "user", "User", "channel");
        msg3.twitch_badges
            .push(TwitchBadge::new("subscriber", "2000"));
        assert!(!pred.applies_to(&msg3));
    }

    #[test]
    fn message_flag_names_are_case_sensitive_and_untrimmed() {
        let upper = MessageFlagsPredicate::new("SYSTEM", false);
        let message = make_message("x", "user", "User", "channel");
        message.flags.set(chat_model::flags::MessageFlags::SYSTEM);
        assert!(!upper.applies_to(&message));

        let spaced = MessageFlagsPredicate::new(" system", false);
        assert!(!spaced.applies_to(&message));
    }

    #[test]
    fn subtier_uses_first_subscriber_badge_like_chatterino() {
        let predicate = SubtierPredicate::new("1", false);
        let mut message = make_message("x", "user", "User", "channel");
        message
            .twitch_badges
            .push(TwitchBadge::new("subscriber", "2000"));
        message
            .twitch_badges
            .push(TwitchBadge::new("subscriber", "1000"));
        assert!(!predicate.applies_to(&message));
    }

    #[test]
    fn subtier_tokens_must_be_exactly_one_character() {
        let predicate = SubtierPredicate::new("10, 3", false);
        let mut tier_one = make_message("x", "user", "User", "channel");
        tier_one
            .twitch_badges
            .push(TwitchBadge::new("subscriber", "1000"));
        assert!(!predicate.applies_to(&tier_one));

        let tier_three = SubtierPredicate::new("3", false);
        let mut message = make_message("x", "user", "User", "channel");
        message
            .twitch_badges
            .push(TwitchBadge::new("subscriber", "3000"));
        assert!(tier_three.applies_to(&message));
    }

    #[test]
    fn test_and_predicate() {
        let pred1 = Box::new(SubstringPredicate::new("hello"));
        let pred2 = Box::new(SubstringPredicate::new("world"));
        let pred = AndPredicate::new(vec![pred1, pred2]);

        let msg = make_message("hello world", "user", "User", "channel");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("hello there", "user", "User", "channel");
        assert!(!pred.applies_to(&msg2));
    }

    #[test]
    fn test_or_predicate() {
        let pred1 = Box::new(SubstringPredicate::new("hello"));
        let pred2 = Box::new(SubstringPredicate::new("world"));
        let pred = OrPredicate::new(vec![pred1, pred2]);

        let msg = make_message("hello there", "user", "User", "channel");
        assert!(pred.applies_to(&msg));

        let msg2 = make_message("goodbye world", "user", "User", "channel");
        assert!(pred.applies_to(&msg2));

        let msg3 = make_message("goodbye there", "user", "User", "channel");
        assert!(!pred.applies_to(&msg3));
    }

    #[test]
    fn search_queries_are_parsed_like_chatterino() {
        let message = make_message("see https://a.com now 42", "cake", "Cake", "destiny");
        let found = |query: &str| {
            parse_search(query)
                .iter()
                .all(|predicate| predicate.applies_to(&message))
        };
        assert!(found(""));
        assert!(found("  SEE now "));
        assert!(found("from:someone,cake has:link"));
        assert!(!found("-from:cake"));
        assert!(!found("!has:link"));
        assert!(found(r#"regex:"now \d+" see"#));
        assert!(!found("regex:^now"));
        // unknown filters and a lone name are text
        assert!(!found("bogus:see"));
        assert!(!found("from:"));
        assert!(!found("-see"));
    }

    #[test]
    fn test_not_predicate() {
        let pred = Box::new(SubstringPredicate::new("hello"));
        let not_pred = NotPredicate::new(pred);

        let msg = make_message("hello world", "user", "User", "channel");
        assert!(!not_pred.applies_to(&msg));

        let msg2 = make_message("goodbye world", "user", "User", "channel");
        assert!(not_pred.applies_to(&msg2));
    }
}
