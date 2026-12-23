// SPDX-License-Identifier: MIT
//! Running a filter. [`Value`] stands in for `QVariant`, converting between types as the C++
//! expressions rely on. Named colours such as `"red"` are not read, only `#` ones.

use chat_model::{color::Rgba, flags::MessageFlags};
use pcre2::bytes::Regex;

use super::{
    Subject,
    parse::{Expr, Field, Op},
};
use crate::{highlights::parse_color, pattern::same_text};

/// What a filter or a part of it evaluates to.
#[derive(Debug, Clone)]
pub enum Value<'a> {
    /// Yes or no.
    Bool(bool),
    /// A whole number.
    Int(i32),
    /// Text.
    String(String),
    /// `None` is the invalid colour.
    Color(Option<Rgba>),
    /// A list of text only.
    StringList(Vec<String>),
    /// A list of mixed values.
    List(Vec<Value<'a>>),
    /// A pattern; `None` if it is invalid.
    Regex(Option<&'a Regex>),
}

impl PartialEq for Value<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::String(a), Self::String(b)) => a == b,
            (Self::Color(a), Self::Color(b)) => a == b,
            (Self::StringList(a), Self::StringList(b)) => a == b,
            (Self::List(a), Self::List(b)) => a == b,
            (Self::Regex(a), Self::Regex(b)) => {
                a.map(Regex::as_str) == b.map(Regex::as_str)
            }
            _ => false,
        }
    }
}

impl<'a> Value<'a> {
    /// The value as a boolean, if it can be one.
    #[must_use]
    pub fn to_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            Self::Int(value) => Some(*value != 0),
            Self::String(value) => Some(
                !(value.is_empty() || value == "0" || value.eq_ignore_ascii_case("false")),
            ),
            _ => None,
        }
    }

    fn to_int(&self) -> Option<i32> {
        match self {
            Self::Bool(value) => Some(i32::from(*value)),
            Self::Int(value) => Some(*value),
            Self::String(value) => value.trim().parse().ok(),
            _ => None,
        }
    }

    fn to_text(&self) -> Option<String> {
        match self {
            Self::Bool(value) => Some(value.to_string()),
            Self::Int(value) => Some(value.to_string()),
            Self::String(value) => Some(value.clone()),
            Self::Color(color) => {
                let color = color.unwrap_or(Rgba::new(0, 0, 0, 255));
                Some(format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b))
            }
            Self::StringList(list) => match list.as_slice() {
                [only] => Some(only.clone()),
                _ => None,
            },
            Self::List(_) | Self::Regex(_) => None,
        }
    }

    /// The value as the type of `like`, if it converts.
    fn converted_like(&self, like: &Value<'_>) -> Option<Value<'a>> {
        match like {
            Value::Bool(_) => self.to_bool().map(Value::Bool),
            Value::Int(_) => self.to_int().map(Value::Int),
            Value::String(_) => self.to_text().map(Value::String),
            Value::Color(_) => match self {
                Value::Color(color) => Some(Value::Color(*color)),
                Value::String(text) => parse_color(text).map(|color| Value::Color(Some(color))),
                _ => None,
            },
            Value::StringList(_) => match self {
                Value::StringList(list) => Some(Value::StringList(list.clone())),
                Value::String(text) => Some(Value::StringList(vec![text.clone()])),
                _ => None,
            },
            Value::List(_) => match self {
                Value::List(list) => Some(Value::List(list.clone())),
                _ => None,
            },
            Value::Regex(_) => match self {
                Value::Regex(regex) => Some(Value::Regex(*regex)),
                _ => None,
            },
        }
    }
}

/// Equality after converting one side to the other's type.
fn loosely_equal(left: &Value<'_>, right: &Value<'_>) -> bool {
    if let Some(converted) = right.converted_like(left) {
        return *left == converted;
    }
    left.converted_like(right)
        .is_some_and(|converted| converted == *right)
}

fn equal(left: &Value<'_>, right: &Value<'_>) -> bool {
    match (left, right) {
        (Value::String(a), Value::String(b)) => same_text(a, b, false),
        _ => loosely_equal(left, right),
    }
}

/// `contains`, `startswith` or `endswith`.
fn search(op: Op, left: &Value<'_>, right: &Value<'_>) -> bool {
    match left {
        Value::StringList(list) => right.to_text().is_some_and(|wanted| {
            let is = |item: &String| same_text(item, &wanted, false);
            match op {
                Op::StartsWith => list.first().is_some_and(is),
                Op::EndsWith => list.last().is_some_and(is),
                _ => list.iter().any(is),
            }
        }),
        Value::List(list) => match op {
            Op::StartsWith => list.first() == Some(right),
            Op::EndsWith => list.last() == Some(right),
            _ => list.contains(right),
        },
        _ => {
            let (Some(text), Some(wanted)) = (left.to_text(), right.to_text()) else {
                return false;
            };
            let text = text.to_lowercase();
            let wanted = wanted.to_lowercase();
            match op {
                Op::StartsWith => text.starts_with(&wanted),
                Op::EndsWith => text.ends_with(&wanted),
                _ => text.contains(&wanted),
            }
        }
    }
}

fn matching<'a>(left: &Value<'_>, right: &Value<'_>) -> Value<'a> {
    let Some(text) = left.to_text() else {
        return Value::Bool(false);
    };
    match right {
        Value::Regex(regex) => Value::Bool(
            regex.is_some_and(|regex| regex.is_match(text.as_bytes()).unwrap_or(false)),
        ),
        Value::List(list) => {
            let [Value::Regex(regex), Value::Int(group)] = list.as_slice() else {
                return Value::Bool(false);
            };
            let captured = regex.and_then(|regex| {
                let groups = regex.captures(text.as_bytes()).ok()??;
                let found = groups.get(usize::try_from(*group).ok()?)?;
                Some(String::from_utf8_lossy(found.as_bytes()).into_owned())
            });
            Value::String(captured.unwrap_or_default())
        }
        _ => Value::Bool(false),
    }
}

fn binary<'a>(op: Op, left: &Value<'_>, right: &Value<'_>) -> Value<'a> {
    let ints = || Some((left.to_int()?, right.to_int()?));
    let bools = || Some((left.to_bool()?, right.to_bool()?));
    // Division by zero and overflow give 0 rather than a crash.
    let math = |run: fn(i32, i32) -> Option<i32>| {
        Value::Int(ints().and_then(|(a, b)| run(a, b)).unwrap_or(0))
    };
    let compare = |run: fn(i32, i32) -> bool| Value::Bool(ints().is_some_and(|(a, b)| run(a, b)));
    match op {
        Op::Plus => {
            if let Value::String(start) = left
                && let Some(end) = right.to_text()
            {
                return Value::String(format!("{start}{end}"));
            }
            math(i32::checked_add)
        }
        Op::Minus => math(i32::checked_sub),
        Op::Multiply => math(i32::checked_mul),
        Op::Divide => math(i32::checked_div),
        Op::Mod => math(i32::checked_rem),
        Op::Or => Value::Bool(bools().is_some_and(|(a, b)| a || b)),
        Op::And => Value::Bool(bools().is_some_and(|(a, b)| a && b)),
        Op::Eq => Value::Bool(equal(left, right)),
        Op::NotEq => Value::Bool(!equal(left, right)),
        Op::Lt => compare(|a, b| a < b),
        Op::Gt => compare(|a, b| a > b),
        Op::Lte => compare(|a, b| a <= b),
        Op::Gte => compare(|a, b| a >= b),
        Op::Contains | Op::StartsWith | Op::EndsWith => Value::Bool(search(op, left, right)),
        Op::Match => matching(left, right),
    }
}

fn saturating(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn field<'a>(field: Field, subject: &Subject<'_>) -> Value<'a> {
    let badge_info = |key: &str| subject.twitch_badge_infos.and_then(|infos| infos.get(key));
    let text = |value: &str| Value::String(value.to_owned());
    match field {
        Field::AuthorBadges => Value::StringList(
            subject
                .twitch_badges
                .iter()
                .map(|badge| badge.key.clone())
                .collect(),
        ),
        Field::AuthorExternalBadges => Value::StringList(subject.external_badges.to_vec()),
        Field::AuthorColor => Value::Color(subject.color),
        Field::AuthorName => text(subject.display_name),
        Field::AuthorUserId => text(subject.user_id),
        Field::AuthorNoColor => Value::Bool(subject.color.is_none()),
        Field::AuthorSubbed => Value::Bool(
            subject
                .twitch_badges
                .iter()
                .any(|badge| badge.key == "subscriber" || badge.key == "founder"),
        ),
        Field::AuthorSubLength => Value::Int(
            badge_info("subscriber")
                .or_else(|| badge_info("founder"))
                .and_then(|months| months.parse().ok())
                .unwrap_or(0),
        ),
        Field::BitsAmount => Value::Int(i32::try_from(subject.bits).unwrap_or(i32::MAX)),
        Field::ChannelName => text(subject.channel_name),
        Field::ChannelWatching => Value::Bool(subject.channel_watching),
        Field::ChannelLive => Value::Bool(subject.channel_live),
        Field::Flag(flag) => Value::Bool(flag != MessageFlags::empty() && subject.flags.contains(flag)),
        Field::MessageContent => text(subject.text),
        // UTF-16 units, as `QString::length`.
        Field::MessageLength => Value::Int(saturating(subject.text.encode_utf16().count())),
        Field::RewardTitle => text(subject.reward.map_or("", |(_, title, _)| title)),
        Field::RewardCost => Value::Int(subject.reward.map_or(-1, |(_, _, cost)| cost)),
        Field::RewardId => text(subject.reward.map_or("", |(id, _, _)| id)),
    }
}

impl Expr {
    pub(super) fn execute<'a>(&'a self, subject: &Subject<'_>) -> Value<'a> {
        match self {
            Self::Int(value) => Value::Int(*value),
            Self::Str(value) => Value::String(value.clone()),
            Self::Regex { regex, .. } => Value::Regex(regex.as_ref()),
            Self::Field(_, name) => field(*name, subject),
            Self::List(items) => {
                let values: Vec<Value<'a>> =
                    items.iter().map(|item| item.execute(subject)).collect();
                if values.iter().all(|value| matches!(value, Value::String(_))) {
                    Value::StringList(values.iter().filter_map(Value::to_text).collect())
                } else {
                    Value::List(values)
                }
            }
            Self::Not(right) => {
                Value::Bool(right.execute(subject).to_bool().is_some_and(|value| !value))
            }
            Self::Binary(op, left, right) => {
                binary(*op, &left.execute(subject), &right.execute(subject))
            }
        }
    }
}
