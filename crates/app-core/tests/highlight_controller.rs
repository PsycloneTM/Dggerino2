// SPDX-License-Identifier: MIT
//! `tests/src/HighlightController.cpp`: the C++ test's version 0 settings are upgraded, and the
//! highlights made from them are asked about its lines.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use app_core::settings::SettingsStore;
use chat_model::color::Rgba;
use chat_model::message::TwitchBadge;
use chat_rules::highlights::{HighlightMatch, Highlights, Line};
use serde_json::{Value, json};

/// `SETTINGS_DEFAULT`, without the accounts: the name is given to the highlights directly.
const SETTINGS_DEFAULT: &str = r##"{
    "accounts": {
        "uid117166826": {
            "username": "testaccount_420",
            "userID": "117166826",
            "clientID": "abc",
            "oauthToken": "def"
        },
        "current": "testaccount_420"
    },
    "highlighting": {
        "selfHighlight": {
            "enableSound": true
        },
        "blacklist": [
            {
                "pattern": "zenix",
                "regex": false
            }
        ],
        "users": [
            {
                "pattern": "pajlada",
                "showInMentions": false,
                "alert": false,
                "sound": false,
                "regex": false,
                "case": false,
                "soundUrl": "",
                "color": "#30000001"
            },
            {
                "pattern": "testaccount_420",
                "showInMentions": false,
                "alert": false,
                "sound": false,
                "regex": false,
                "case": false,
                "soundUrl": "",
                "color": "#30000002"
            },
            {
                "pattern": "gempir",
                "showInMentions": true,
                "alert": true,
                "sound": false,
                "regex": false,
                "case": false,
                "soundUrl": "",
                "color": "#30000003"
            }
        ],
        "alwaysPlaySound": true,
        "highlights": [
            {
                "pattern": "!testmanxd",
                "showInMentions": true,
                "alert": true,
                "sound": true,
                "regex": false,
                "case": false,
                "soundUrl": "",
                "color": "#10000001"
            }
        ],
        "badges": [
            {
                "name": "broadcaster",
                "displayName": "Broadcaster",
                "alert": false,
                "sound": false,
                "soundUrl": "",
                "color": "#20000001"
            },
            {
                "name": "subscriber",
                "displayName": "Subscriber",
                "alert": false,
                "sound": false,
                "soundUrl": "",
                "color": "#20000002"
            },
            {
                "name": "founder",
                "displayName": "Founder",
                "alert": true,
                "sound": false,
                "soundUrl": "",
                "color": "#20000003"
            },
            {
                "name": "vip",
                "displayName": "VIP",
                "showInMentions": true,
                "alert": false,
                "sound": false,
                "soundUrl": "",
                "color": "#20000004"
            }
        ],
        "subHighlightColor": "#64ffd641"
    }
}"##;

const ACCOUNT: &str = "testaccount_420";
const PING: &str = "qrc:/sounds/ping2.wav";
const WHISPER_COLOR: Rgba = Rgba::new(127, 63, 73, 127);

fn store(name: &str, json: &str) -> SettingsStore {
    let directory =
        std::env::temp_dir().join(format!("dggerino-highlights-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let file = directory.join("settings.json");
    std::fs::write(&file, json).unwrap();
    let settings = SettingsStore::load(&file).unwrap();
    std::fs::remove_dir_all(&directory).unwrap();
    settings
}

fn highlights(settings: &SettingsStore, account: Option<&str>) -> Highlights {
    let list = |path: &str| match settings.value(path) {
        Some(Value::Array(entries)) => entries,
        _ => Vec::new(),
    };
    let entry = |value| serde_json::from_value(value).unwrap();
    Highlights::new(
        account,
        &list("/highlighting/highlights2")
            .into_iter()
            .map(entry)
            .collect::<Vec<_>>(),
        list("/highlighting/blacklist")
            .into_iter()
            .map(|value| serde_json::from_value(value).unwrap())
            .collect(),
    )
}

fn line<'a>(sender: &'a str, text: &'a str) -> Line<'a> {
    Line {
        sender,
        text,
        is_self: sender == ACCOUNT,
        ..Line::default()
    }
}

/// An outcome with a `#AARRGGBB` colour of `alpha` 0x10, 0x20 or 0x30.
fn outcome(alpha: u8, blue: u8, alert: bool, mentions: bool) -> HighlightMatch {
    HighlightMatch {
        color: Some(Rgba::new(0, 0, blue, alpha)),
        show_in_mentions: mentions,
        alert,
        sound: None,
    }
}

#[test]
fn logged_in_and_configured() {
    let settings = store("configured", SETTINGS_DEFAULT);
    settings.upgrade();
    let highlights = highlights(&settings, Some(ACCOUNT));

    // a highlighted sender
    assert_eq!(
        highlights.check(&line("pajlada", "hello!")),
        Some(outcome(0x30, 1, false, false))
    );
    assert_eq!(highlights.check(&line("pajlada2", "hello!")), None);
    assert_eq!(
        highlights.check(&line("gempir", "a")),
        Some(outcome(0x30, 3, true, true))
    );
    // badges; the colour is that of the sender's highlight, which comes first
    let (founder, vip) = (
        [TwitchBadge::new("founder", "0")],
        [TwitchBadge::new("vip", "0")],
    );
    let with_badges = |sender, text, badges| Line {
        badges,
        ..line(sender, text)
    };
    assert_eq!(
        highlights.check(&with_badges("pajlada22", "hello!", &founder)),
        Some(outcome(0x20, 3, true, false))
    );
    assert_eq!(
        highlights.check(&with_badges("pajlada", "hello!", &founder)),
        Some(outcome(0x30, 1, true, false))
    );
    assert_eq!(
        highlights.check(&with_badges("badge", "show in mentions only", &vip)),
        Some(outcome(0x20, 4, false, true))
    );
    // a phrase, with its sound
    assert_eq!(
        highlights.check(&line("a", "!testmanxd")),
        Some(HighlightMatch {
            sound: Some(PING.to_owned()),
            ..outcome(0x10, 1, true, true)
        })
    );
    // the user's own line is no match for a phrase, but still is for its sender
    assert_eq!(
        highlights.check(&line(ACCOUNT, "!testmanxd")),
        Some(outcome(0x30, 2, false, false))
    );

    let whisper = |text| Line {
        received_whisper: true,
        ..line("forsen", text)
    };
    assert_eq!(
        highlights.check(&whisper("Hello NymN!")),
        Some(HighlightMatch {
            color: Some(WHISPER_COLOR),
            show_in_mentions: false,
            alert: false,
            sound: None,
        })
    );
    assert_eq!(
        highlights.check(&whisper("!testmanxd")),
        Some(HighlightMatch {
            color: Some(WHISPER_COLOR),
            show_in_mentions: true,
            alert: true,
            sound: Some(PING.to_owned()),
        })
    );
}

#[test]
fn anonymous_and_empty() {
    let settings = store("empty", "{}");
    settings.upgrade();
    let highlights = highlights(&settings, None);
    assert_eq!(highlights.check(&line("pajlada2", "hello!")), None);
    assert_eq!(highlights.check(&line("pajlada2", "justinfan64537")), None);
}

/// `BillTinHighlights`: the clean-up adds every built-in highlight that is missing.
#[test]
fn clean_up_adds_the_built_in_highlights() {
    let settings = store(
        "built-in",
        &json!({"misc": {"settingsVersion": 1}}).to_string(),
    );
    assert_eq!(settings.value("/highlighting/highlights2"), None);
    settings.upgrade();
    let Some(Value::Array(entries)) = settings.value("/highlighting/highlights2") else {
        panic!("no highlights");
    };
    // the variants of C++'s `AnyHighlight`, less the four the user makes and the invalid one
    assert_eq!(entries.len(), 19);
    assert!(!settings.upgrade(), "nothing is missing any more");
}
