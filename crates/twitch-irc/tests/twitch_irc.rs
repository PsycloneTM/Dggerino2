// SPDX-License-Identifier: MIT
//! Port of `tests/src/TwitchIrc.cpp`, plus a check that every `IrcMessageHandler` snapshot parses.

use std::collections::HashMap;

use chat_util::irc_helpers::slash_key_value;
use twitch_irc::{
    IrcMessage, TwitchBadge, TwitchOccurrence, TwitchOccurrenceData, parse_badge_info_tag,
    parse_badge_tag, parse_twitch_occurrences,
};

#[test]
fn comma_separated_list_tag_parsing() {
    for (input, expected) in [
        ("broadcaster/1", ("broadcaster", "1")),
        ("predictions/foo/bar/baz", ("predictions", "foo/bar/baz")),
        ("test/", ("test", "")),
        ("/", ("", "")),
        ("/value", ("", "value")),
        ("", ("", "")),
    ] {
        assert_eq!(slash_key_value(input), expected, "{input}");
    }
}

type Pairs = &'static [(&'static str, &'static str)];

#[test]
fn badge_info_parsing() {
    let cases: &[(&str, Pairs, Pairs)] = &[
        (
            r##"@badge-info=predictions/<<<<<<\sHEAD[15A⸝asdf/test;badges=predictions/pink-2;client-nonce=9dbb88e516edf4efb055c011f91ea0cf;color=#FF4500;display-name=もっと頑張って;emotes=;first-msg=0;flags=;id=feb00b12-4ec5-4f77-9160-667de463dab1;mod=0;room-id=99631238;subscriber=0;tmi-sent-ts=1653494874297;turbo=0;user-id=648946956;user-type= :zniksbot!zniksbot@zniksbot.tmi.twitch.tv PRIVMSG #zneix :-tags""##,
            &[(r##"predictions"##, r##"<<<<<<\sHEAD[15A⸝asdf/test"##)],
            &[("predictions", "pink-2")],
        ),
        (
            r##"@badge-info=predictions/<<<<<<\sHEAD[15A⸝asdf/test,founder/17;badges=predictions/pink-2,vip/1,founder/0,bits/1;client-nonce=9b836e232170a9df213aefdcb458b67e;color=#696969;display-name=NotKarar;emotes=;first-msg=0;flags=;id=e00881bd-5f21-4993-8bbd-1736cd13d42e;mod=0;room-id=99631238;subscriber=1;tmi-sent-ts=1653494879409;turbo=0;user-id=89954186;user-type= :notkarar!notkarar@notkarar.tmi.twitch.tv PRIVMSG #zneix :-tags"##,
            &[
                (r##"predictions"##, r##"<<<<<<\sHEAD[15A⸝asdf/test"##),
                (r##"founder"##, r##"17"##),
            ],
            &[
                ("predictions", "pink-2"),
                ("vip", "1"),
                ("founder", "0"),
                ("bits", "1"),
            ],
        ),
        (
            r##"@badge-info=predictions/foo/bar/baz;badges=predictions/blue-1,moderator/1,glhf-pledge/1;client-nonce=f73f16228e6e32f8e92b47ab8283b7e1;color=#1E90FF;display-name=zneixbot;emotes=30259:6-12;first-msg=0;flags=;id=9682a5f1-a0b0-45e2-be9f-8074b58c5f8f;mod=1;room-id=99631238;subscriber=0;tmi-sent-ts=1653573594035;turbo=0;user-id=463521670;user-type=mod :zneixbot!zneixbot@zneixbot.tmi.twitch.tv PRIVMSG #zneix :-tags HeyGuys"##,
            &[(r##"predictions"##, r##"foo/bar/baz"##)],
            &[
                ("predictions", "blue-1"),
                ("moderator", "1"),
                ("glhf-pledge", "1"),
            ],
        ),
        (
            r##"@badge-info=subscriber/22;badges=broadcaster/1,subscriber/18,glhf-pledge/1;color=#F97304;display-name=zneix;emotes=;first-msg=0;flags=;id=1d99f67f-a566-4416-a4e2-e85d7fce9223;mod=0;room-id=99631238;subscriber=1;tmi-sent-ts=1653612232758;turbo=0;user-id=99631238;user-type= :zneix!zneix@zneix.tmi.twitch.tv PRIVMSG #zneix :-tags"##,
            &[(r##"subscriber"##, r##"22"##)],
            &[
                ("broadcaster", "1"),
                ("subscriber", "18"),
                ("glhf-pledge", "1"),
            ],
        ),
    ];
    for (input, info, badges) in cases {
        let message = IrcMessage::parse(input).unwrap();
        let info: HashMap<_, _> = info
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let badges: Vec<_> = badges
            .iter()
            .map(|(k, v)| TwitchBadge::new(*k, *v))
            .collect();
        assert_eq!(parse_badge_info_tag(&message.tags), info, "{input}");
        assert_eq!(parse_badge_tag(&message.tags, "badges"), badges, "{input}");
    }
}

fn emote(start: usize, length: usize, id: &str, name: &str) -> TwitchOccurrence {
    TwitchOccurrence {
        start,
        length,
        data: TwitchOccurrenceData::Emote {
            id: id.to_owned(),
            name: name.to_owned(),
        },
    }
}

fn gif(start: usize, length: usize, id: &str) -> TwitchOccurrence {
    TwitchOccurrence {
        start,
        length,
        data: TwitchOccurrenceData::Gif { id: id.to_owned() },
    }
}

/// `(start, length, emote ID, emote name)`
type Emotes = &'static [(usize, usize, &'static str, &'static str)];

#[test]
fn parse_twitch_specials() {
    let cases: &[(&str, Emotes)] = &[
        (
            "@badge-info=subscriber/80;badges=broadcaster/1,subscriber/3072,partner/1;color=#CC44FF;display-name=pajlada;emote-only=1;emotes=25:0-4;first-msg=0;flags=;id=90ef1e46-8baa-4bf2-9c54-272f39d6fa11;mod=0;returning-chatter=0;room-id=11148817;subscriber=1;tmi-sent-ts=1662206235860;turbo=0;user-id=11148817;user-type= :pajlada!pajlada@pajlada.tmi.twitch.tv PRIVMSG #pajlada :\x01ACTION Kappa\x01",
            &[(0, 5, "25", "Kappa")],
        ),
        (
            r##"@badge-info=subscriber/17;badges=subscriber/12,no_audio/1;color=#EBA2C0;display-name=jammehcow;emote-only=1;emotes=25:0-4;first-msg=0;flags=;id=9c2dd916-5a6d-4c1f-9fe7-a081b62a9c6b;mod=0;returning-chatter=0;room-id=11148817;subscriber=1;tmi-sent-ts=1662201093248;turbo=0;user-id=82674227;user-type= :jammehcow!jammehcow@jammehcow.tmi.twitch.tv PRIVMSG #pajlada :Kappa"##,
            &[(0, 5, "25", "Kappa")],
        ),
        (
            r##"@badge-info=;badges=no_audio/1;color=#DAA520;display-name=Mm2PL;emote-only=1;emotes=1902:0-4;first-msg=0;flags=;id=9b1c3cb9-7817-47ea-add1-f9d4a9b4f846;mod=0;returning-chatter=0;room-id=11148817;subscriber=0;tmi-sent-ts=1662201095690;turbo=0;user-id=117691339;user-type= :mm2pl!mm2pl@mm2pl.tmi.twitch.tv PRIVMSG #pajlada :Keepo"##,
            &[(0, 5, "1902", "Keepo")],
        ),
        (
            r##"@badge-info=;badges=no_audio/1;color=#DAA520;display-name=Mm2PL;emote-only=1;emotes=25:0-4/1902:6-10/305954156:12-19;first-msg=0;flags=;id=7be87072-bf24-4fa3-b3df-0ea6fa5f1474;mod=0;returning-chatter=0;room-id=11148817;subscriber=0;tmi-sent-ts=1662201102276;turbo=0;user-id=117691339;user-type= :mm2pl!mm2pl@mm2pl.tmi.twitch.tv PRIVMSG #pajlada :Kappa Keepo PogChamp"##,
            &[
                (0, 5, "25", "Kappa"),
                (6, 5, "1902", "Keepo"),
                (12, 8, "305954156", "PogChamp"),
            ],
        ),
        (
            r##"@badge-info=subscriber/80;badges=broadcaster/1,subscriber/3072,partner/1;color=#CC44FF;display-name=pajlada;emote-only=1;emotes=25:0-4,6-10;first-msg=0;flags=;id=f7516287-e5d1-43ca-974e-fe0cff84400b;mod=0;returning-chatter=0;room-id=11148817;subscriber=1;tmi-sent-ts=1662204375009;turbo=0;user-id=11148817;user-type= :pajlada!pajlada@pajlada.tmi.twitch.tv PRIVMSG #pajlada :Kappa Kappa"##,
            &[(0, 5, "25", "Kappa"), (6, 5, "25", "Kappa")],
        ),
        (
            r##"@badge-info=subscriber/80;badges=broadcaster/1,subscriber/3072,partner/1;color=#CC44FF;display-name=pajlada;emotes=25:0-4,8-12;first-msg=0;flags=;id=44f85d39-b5fb-475d-8555-f4244f2f7e82;mod=0;returning-chatter=0;room-id=11148817;subscriber=1;tmi-sent-ts=1662204423418;turbo=0;user-id=11148817;user-type= :pajlada!pajlada@pajlada.tmi.twitch.tv PRIVMSG #pajlada :Kappa 😂 Kappa"##,
            &[(0, 5, "25", "Kappa"), (9, 5, "25", "Kappa")],
        ),
        (
            r##"@emotes=84608:9-10 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[],
        ),
        (
            r##"@emotes=84608:0-0 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[(0, 1, "84608", "f")],
        ),
        (
            r##"@emotes=84609:0-1 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[(0, 2, "84609", "fo")],
        ),
        (
            r##"@emotes=84608:0-15 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[],
        ),
        (
            r##"@emotes=84608:15-2 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[],
        ),
        (
            r##"@emotes=84608:4-7 :test!test@test.tmi.twitch.tv PRIVMSG #pajlada :foo bar"##,
            &[],
        ),
    ];
    for (input, expected) in cases {
        let message = IrcMessage::parse(input).unwrap();
        let expected: Vec<_> = expected
            .iter()
            .map(|(start, length, id, name)| emote(*start, *length, id, name))
            .collect();
        assert_eq!(
            parse_twitch_occurrences(&message.tags, message.content(), 0),
            expected,
            "{input}"
        );
    }
}

// The C++ tests cover neither an offset nor GIFs.
#[test]
fn occurrences_after_a_removed_reply_mention() {
    let message = IrcMessage::parse("@emotes=25:0-1,3-7 PRIVMSG #c :@a Kappa").unwrap();
    assert_eq!(
        parse_twitch_occurrences(&message.tags, "Kappa", 3),
        [emote(0, 5, "25", "Kappa")]
    );
}

#[test]
fn gifs() {
    let message = IrcMessage::parse(
        "@gifs=2-4|abc|https://example.com/a,0-0|no-link,9-9|far|https://example.com/b \
         PRIVMSG #c :😂 gif",
    )
    .unwrap();
    assert_eq!(
        parse_twitch_occurrences(&message.tags, message.content(), 0),
        [gif(3, 3, "abc")]
    );
}

#[test]
fn too_long_message_has_no_occurrences() {
    let message = IrcMessage::parse("@emotes=25:0-0 PRIVMSG #c :x").unwrap();
    let at_limit = "a".repeat(usize::from(u16::MAX));
    assert_eq!(
        parse_twitch_occurrences(&message.tags, &at_limit, 0).len(),
        1
    );
    assert!(parse_twitch_occurrences(&message.tags, &(at_limit + "a"), 0).is_empty());
}

#[test]
fn every_snapshot_input_parses() {
    let dir = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/snapshots/IrcMessageHandler"
    );
    let mut count = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let message = IrcMessage::parse(json["input"].as_str().unwrap()).unwrap();
        assert!(message.param(0).starts_with('#'), "{}", path.display());
        assert!(
            [
                "PRIVMSG",
                "USERNOTICE",
                "NOTICE",
                "CLEARCHAT",
                "CLEARMSG",
                "ROOMSTATE"
            ]
            .contains(&message.command.as_str()),
            "{}: {}",
            path.display(),
            message.command
        );
        count += 1;
    }
    assert_eq!(count, 120);
}
