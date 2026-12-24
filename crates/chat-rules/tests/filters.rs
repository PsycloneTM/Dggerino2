// SPDX-License-Identifier: MIT
//! Ported from `tests/src/Filters.cpp`: `Validity`, `TypeSynthesis`, `Evaluation`.

use chat_model::{color::Rgba, element_flags::MessageElementFlags, message::TwitchBadge};
use chat_rules::filters::{Filter, Subject, Type, Value};

#[test]
fn validity() {
    let cases = [
        ("", false),
        (r###"1 + 1"###, true),
        (r###"1 + (1==1)"###, false),
        (r###"(1==1) + 1"###, false),
        (r###"1 + (1 + (1==1))"###, false),
        (r###"1 % """###, false),
        (r###""" % 1"###, false),
        (r###"1 - """###, false),
        (r###""" - 1"###, false),
        (r###"1 * """###, false),
        (r###""" * 1"###, false),
        (r###"1 / """###, false),
        (r###""" / 1"###, false),
        (r###""" || (1==1)"###, false),
        (r###"(1!=1) && 1"###, false),
        (r###"1 < """###, false),
        (r###""" > 1"###, false),
        (r###""" >= 1"###, false),
        (r###"author.badges <= 1"###, false),
        (r###"1 + "###, false),
        (r###"1 + 1)"###, false),
        (r###"(1 + 1"###, false),
        (r###"author.name contains "icelys""###, true),
        (r###"author.color == "#ff0000""###, true),
        (r###"author.name - 5"###, false),
        (
            r###"message.content match {r"(\d\d)/(\d\d)/(\d\d\d\d)", 3}"###,
            true,
        ),
        (r###""abc" + 123 == "abc123""###, true),
        (r###"123 + "abc" == "hello""###, false),
        (r###"flags.reply && flags.automod"###, true),
        (r###"unknown.identifier"###, false),
        (r###"10 startswith 1"###, false),
        (r###"10 startswith """###, false),
        (r###""10" endswith 1"###, false),
        (r###"1 contains """###, false),
        (r###""10" contains 1"###, false),
        (r###"(1+"") contains 1"###, false),
        (r###""10" match 1"###, false),
        (r###"1 match r"1""###, false),
        (
            r###"channel.name == "forsen" && author.badges contains "moderator""###,
            true,
        ),
        (r###"{(1+""), 2}"###, false),
        (r###""abc" match {ri"foo", "bar"}"###, false),
        (r###"!{}"###, false),
        (r###"!(1+"")"###, false),
        (r###"{"###, false),
        (r###"{,"###, false),
        (r###"{1!"###, false),
        (r###"(1) """###, false),
        (r###"("###, false),
        (r###")""###, false),
        (r###"(1()""###, false),
        (r###""foo"###, false),
        (r###"foo""###, false),
    ];
    let wrong: Vec<_> = cases
        .iter()
        .filter(|(i, ok)| Filter::parse(i).is_ok() != *ok)
        .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn type_synthesis() {
    let cases = [
        (r###"1 + 1"###, Type::Int),
        (r###"author.color"###, Type::Color),
        (r###"author.name"###, Type::String),
        (r###"!author.subbed"###, Type::Bool),
        (r###"author.badges"###, Type::StringList),
        (
            r###"channel.name == "forsen" && author.badges contains "moderator""###,
            Type::Bool,
        ),
        (
            r###"message.content match {r"(\d\d)/(\d\d)/(\d\d\d\d)", 3}"###,
            Type::String,
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(
            Filter::parse(input).map(|f| f.return_type()),
            Ok(expected),
            "{input}"
        );
    }
}

#[test]
fn evaluation() {
    let badges = [
        TwitchBadge {
            key: "moderator".into(),
            value: String::new(),
            flag: MessageElementFlags::BADGE_VANITY,
        },
        TwitchBadge {
            key: "staff".into(),
            value: String::new(),
            flag: MessageElementFlags::BADGE_VANITY,
        },
    ];
    let external = ["frankerfacez:bot".to_owned()];
    let subject = Subject {
        display_name: "icelys",
        color: Some(Rgba::new(0xff, 0, 0, 0xff)),
        text: "hey there :) 2038-01-19 123 456",
        channel_name: "forsen",
        twitch_badges: &badges,
        external_badges: &external,
        ..Subject::default()
    };
    let cases = [
        (r###"1 + 1"###, Value::Int(2)),
        (r###"!(1 == 1)"###, Value::Bool(false)),
        (r###"2 + 3 * 4"###, Value::Int(20)),
        (r###"1 > 2 || 3 >= 3"###, Value::Bool(true)),
        (r###"1 > 2 && 3 > 1"###, Value::Bool(false)),
        (r###"1 > 0 && 3 > 1"###, Value::Bool(true)),
        (r###"0 <= 0 && 3 < 1"###, Value::Bool(false)),
        (r###""abc" + 123"###, Value::String("abc123".to_owned())),
        (r###""abc" + "456""###, Value::String("abc456".to_owned())),
        (r###"3 - 4"###, Value::Int(-1)),
        (r###"3 * 4"###, Value::Int(12)),
        (r###"8 / 3"###, Value::Int(2)),
        (r###"7 % 3"###, Value::Int(1)),
        (r###"5 == 5"###, Value::Bool(true)),
        (r###"5 == "5""###, Value::Bool(true)),
        (r###"5 != 7"###, Value::Bool(true)),
        (r###"5 == "abc""###, Value::Bool(false)),
        (r###""ABC123" == "abc123""###, Value::Bool(true)),
        (r###""ABC123" != "abc123""###, Value::Bool(false)),
        (r###""Hello world" contains "Hello""###, Value::Bool(true)),
        (r###""Hello world" contains "LLO W""###, Value::Bool(true)),
        (r###"{"abc", "def"} contains "abc""###, Value::Bool(true)),
        (r###"{"abc", "def"} contains "ABC""###, Value::Bool(true)),
        (r###"{123, "def"} contains "DEF""###, Value::Bool(false)),
        (
            r###"{"a123", "b456"} startswith "a123""###,
            Value::Bool(true),
        ),
        (
            r###"{"a123", "b456"} startswith "A123""###,
            Value::Bool(true),
        ),
        (r###"{"a123", 1} startswith "A123""###, Value::Bool(false)),
        (r###"{"a123", 1} startswith "a123""###, Value::Bool(true)),
        (r###"{} startswith "A123""###, Value::Bool(false)),
        (r###""Hello world" startswith "Hello""###, Value::Bool(true)),
        (
            r###""Hello world" startswith "world""###,
            Value::Bool(false),
        ),
        (r###"{"a123", "b456"} endswith "b456""###, Value::Bool(true)),
        (r###"{"a123", "b456"} endswith "B456""###, Value::Bool(true)),
        (r###""Hello world" endswith "world""###, Value::Bool(true)),
        (r###""Hello world" endswith "Hello""###, Value::Bool(false)),
        (r###"author.name"###, Value::String("icelys".to_owned())),
        (r###"!author.subbed"###, Value::Bool(true)),
        (r###"author.color == "#ff0000""###, Value::Bool(true)),
        (
            r###"channel.name == "forsen" && author.badges contains "moderator""###,
            Value::Bool(true),
        ),
        (
            r###"author.external_badges contains "frankerfacez:bot""###,
            Value::Bool(true),
        ),
        (
            r###"message.content match {r"(\d\d\d\d)\-(\d\d)\-(\d\d)", 3}"###,
            Value::String("19".to_owned()),
        ),
        (
            r###"message.content match {r"forsen", 3}"###,
            Value::String("".to_owned()),
        ),
        (
            r###"message.content match r"HEY THERE""###,
            Value::Bool(false),
        ),
        (
            r###"message.content match ri"HEY THERE""###,
            Value::Bool(true),
        ),
    ];
    let mut wrong = Vec::new();
    for (input, expected) in &cases {
        match Filter::parse(input) {
            Ok(filter) => {
                let got = filter.execute(&subject);
                if got != *expected {
                    wrong.push(format!("{input}: {got:?}, not {expected:?}"));
                }
            }
            Err(error) => wrong.push(format!("{input}: {error}")),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
