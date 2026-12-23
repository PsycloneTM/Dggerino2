// SPDX-License-Identifier: MIT
//! Upgrades of older `settings.json` files (WP-308), port of `Settings::migrate`,
//! `Settings::cleanup` and the legacy emote setting in `singletons/Settings.cpp`.
//!
//! Everything works on the raw document, so entries and keys this client doesn't know are kept
//! (ADR-003). If `/highlighting/highlights2` is something other than an array, the highlight
//! steps leave it alone.

use std::collections::HashSet;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher as _;

use serde_json::{Map, Value, json};

/// The built-in highlights, in the order they are added.
const BUILT_IN: [&str; 19] = [
    "firstmessage",
    "watchstreak",
    "subscriptions",
    "whispers",
    "yourusername",
    "yourmessages",
    "subscribedthread",
    "announcements",
    "channelpoints",
    "automodcaught",
    "lowtrustuser",
    "uncategorizednotification",
    "dggsubscription",
    "dgggift",
    "dggdonation",
    "dggspotlight",
    "dggbroadcast",
    "dggxpost",
    "dggvestaboard",
];

/// The highlights the user defines, by their `type`.
const USER_TYPES: [&str; 4] = ["message", "user", "badge", "filter"];

/// Where the version 0 settings of one built-in highlight are, below `/highlighting/`.
#[derive(Clone, Copy)]
struct Legacy {
    id: &'static str,
    enabled: Option<&'static str>,
    show_in_mentions: Option<&'static str>,
    alert: Option<&'static str>,
    /// Whether to play a sound, and which.
    sound: Option<(&'static str, &'static str)>,
    color: Option<&'static str>,
}

const NONE: Legacy = Legacy {
    id: "",
    enabled: None,
    show_in_mentions: None,
    alert: None,
    sound: None,
    color: None,
};

const FIRST_MESSAGE: Legacy = Legacy {
    id: "firstmessage",
    enabled: Some("firstMessageHighlight/highlighted"),
    color: Some("firstMessageHighlightColor"),
    ..NONE
};

const WATCH_STREAK: Legacy = Legacy {
    id: "watchstreak",
    enabled: Some("watchStreak/enabled"),
    color: Some("watchStreak/color"),
    ..NONE
};

const SUBSCRIPTIONS: Legacy = Legacy {
    id: "subscriptions",
    enabled: Some("subHighlight/subsHighlighted"),
    alert: Some("subHighlight/enableTaskbarFlashing"),
    sound: Some(("subHighlight/enableSound", "subHighlightSoundUrl")),
    color: Some("subHighlightColor"),
    ..NONE
};

const WHISPERS: Legacy = Legacy {
    id: "whispers",
    enabled: Some("whisperHighlight/whispersHighlighted"),
    alert: Some("whisperHighlight/enableTaskbarFlashing"),
    sound: Some(("whisperHighlight/enableSound", "whisperHighlightSoundUrl")),
    color: Some("whisperHighlightColor"),
    ..NONE
};

const YOUR_USERNAME: Legacy = Legacy {
    id: "yourusername",
    enabled: Some("selfHighlight/nameIsHighlightKeyword"),
    show_in_mentions: Some("selfHighlight/showSelfHighlightInMentions"),
    alert: Some("selfHighlight/enableTaskbarFlashing"),
    sound: Some(("selfHighlight/enableSound", "selfHighlightSoundUrl")),
    color: Some("selfHighlightColor"),
};

const YOUR_MESSAGES: Legacy = Legacy {
    id: "yourmessages",
    enabled: Some("selfMessageHighlight/enabled"),
    show_in_mentions: Some("selfMessageHighlight/showInMentions"),
    color: Some("selfMessageHighlight/color"),
    ..NONE
};

const SUBSCRIBED_THREAD: Legacy = Legacy {
    id: "subscribedthread",
    enabled: Some("thread/nameIsHighlightKeyword"),
    show_in_mentions: Some("thread/showSelfHighlightInMentions"),
    alert: Some("thread/enableTaskbarFlashing"),
    sound: Some(("thread/enableSound", "threadHighlightSoundUrl")),
    color: Some("threadHighlightColor"),
};

const ANNOUNCEMENTS: Legacy = Legacy {
    id: "announcements",
    enabled: Some("announcement/enabled"),
    color: Some("announcement/color"),
    ..NONE
};

const CHANNEL_POINTS: Legacy = Legacy {
    id: "channelpoints",
    enabled: Some("redeemedHighlight/highlighted"),
    color: Some("redeemedHighlightColor"),
    ..NONE
};

const AUTOMOD_CAUGHT: Legacy = Legacy {
    id: "automodcaught",
    enabled: Some("automod/enabled"),
    show_in_mentions: Some("automod/showInMentions"),
    alert: Some("automod/enableTaskbarFlashing"),
    sound: Some(("automod/enableSound", "automod/soundUrl")),
    color: Some("automod/color"),
};

/// Shared its settings with the `AutoMod` highlight.
const LOW_TRUST_USER: Legacy = Legacy {
    id: "lowtrustuser",
    enabled: Some("automod/enabled"),
    color: Some("automod/color"),
    ..NONE
};

fn old<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    root.pointer(&format!("/highlighting/{path}"))
}

fn old_bool(root: &Value, path: Option<&str>) -> Option<bool> {
    old(root, path?)?.as_bool()
}

fn text<'a>(entry: &'a Value, key: &str) -> Option<&'a str> {
    entry.get(key)?.as_str()
}

fn flag(entry: &Value, key: &str) -> bool {
    entry.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A colour as `#aarrggbb`, or `none` for one that isn't a colour. Names such as `red` are kept
/// as written, which Qt reads too.
fn color(value: &str) -> String {
    if value == "transparent" {
        return "#00000000".to_owned();
    }
    let Some(hex) = value.strip_prefix('#') else {
        let named = !value.is_empty() && value != "none";
        return if named && value.bytes().all(|b| b.is_ascii_alphabetic()) {
            value.to_owned()
        } else {
            "none".to_owned()
        };
    };
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return "none".to_owned();
    }
    let hex = hex.to_ascii_lowercase();
    match hex.len() {
        3 => {
            let doubled: String = hex.chars().flat_map(|c| [c, c]).collect();
            format!("#ff{doubled}")
        }
        6 => format!("#ff{hex}"),
        8 => format!("#{hex}"),
        9 => format!("#ff{}{}{}", &hex[0..2], &hex[3..5], &hex[6..8]),
        12 => format!("#ff{}{}{}", &hex[0..2], &hex[4..6], &hex[8..10]),
        _ => "none".to_owned(),
    }
}

fn built_in(root: &Value, legacy: Legacy) -> Value {
    let mut entry = Map::new();
    entry.insert("id".to_owned(), json!(legacy.id));
    for (key, path) in [
        ("enabled", legacy.enabled),
        ("showInMentions", legacy.show_in_mentions),
        ("alert", legacy.alert),
    ] {
        if let Some(value) = old_bool(root, path) {
            entry.insert(key.to_owned(), json!(value));
        }
    }
    if let Some((enabled, url)) = legacy.sound
        && let Some(enabled) = old_bool(root, Some(enabled))
    {
        let url = old(root, url).and_then(Value::as_str).unwrap_or_default();
        let sound = match (enabled, url) {
            (false, _) => "",
            (true, "") => "001-ping2",
            (true, url) => url,
        };
        entry.insert("sound".to_owned(), json!(sound));
    }
    if let Some(value) = legacy.color.and_then(|path| old(root, path)?.as_str()) {
        entry.insert("backgroundColor".to_owned(), json!(color(value)));
    }
    Value::Object(entry)
}

/// The kinds of version 0 list.
#[derive(Clone, Copy)]
enum List {
    Messages,
    Users,
    Badges,
}

/// Converts one version 0 list. `count` numbers the entries of all the lists together.
fn custom(
    root: &Value,
    list: List,
    count: &mut u32,
    new_id: &mut impl FnMut(&'static str, u32) -> String,
) -> Vec<Value> {
    let (path, prefix, kind, from, to) = match list {
        List::Messages => ("highlights", "test", "message", "pattern", "pattern"),
        List::Users => ("users", "test-user", "user", "pattern", "username"),
        List::Badges => ("badges", "test-badge", "badge", "name", "badgeName"),
    };
    let entries = old(root, path).and_then(Value::as_array);
    entries
        .into_iter()
        .flatten()
        .map(|source| {
            *count += 1;
            let sound = match (flag(source, "sound"), text(source, "soundUrl")) {
                (false, _) => "",
                (true, None | Some("")) => "001-ping2",
                (true, Some(url)) => url,
            };
            let mut entry = Map::new();
            entry.insert("id".to_owned(), json!(new_id(prefix, *count)));
            entry.insert("type".to_owned(), json!(kind));
            if let Some(value) = text(source, from) {
                entry.insert(to.to_owned(), json!(value));
            }
            if matches!(list, List::Messages) {
                entry.insert("regex".to_owned(), json!(flag(source, "regex")));
                entry.insert("caseSensitive".to_owned(), json!(flag(source, "case")));
            }
            let mentions = flag(source, "showInMentions");
            entry.insert("showInMentions".to_owned(), json!(mentions));
            entry.insert("alert".to_owned(), json!(flag(source, "alert")));
            entry.insert("sound".to_owned(), json!(sound));
            let background = color(text(source, "color").unwrap_or_default());
            if background != "none" {
                entry.insert("backgroundColor".to_owned(), json!(background));
            }
            Value::Object(entry)
        })
        .collect()
}

/// `/highlighting/highlights2`, created if missing. `None` if something else is in the way.
fn highlights(root: &mut Value) -> Option<&mut Vec<Value>> {
    root.as_object_mut()?
        .entry("highlighting")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()?
        .entry("highlights2")
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
}

/// Brings the document to `/misc/settingsVersion` 1: the highlight settings of version 0 are
/// added to `/highlighting/highlights2`. The old settings stay. `new_id` names each highlight of
/// the user's, from a prefix and a running number.
pub fn migrate(root: &mut Value, mut new_id: impl FnMut(&'static str, u32) -> String) {
    let version = root.pointer("/misc/settingsVersion");
    if version.and_then(Value::as_i64).unwrap_or(0) >= 1 {
        return;
    }
    // the version could not be recorded, so a later start would migrate again
    if root.get("misc").is_some_and(|misc| !misc.is_object()) {
        return;
    }

    let mut count = 0;
    let mut added: Vec<Value> = [
        FIRST_MESSAGE,
        WATCH_STREAK,
        SUBSCRIPTIONS,
        WHISPERS,
        YOUR_USERNAME,
    ]
    .map(|legacy| built_in(root, legacy))
    .into();
    added.extend(custom(root, List::Messages, &mut count, &mut new_id));
    added.push(built_in(root, YOUR_MESSAGES));
    added.extend(custom(root, List::Users, &mut count, &mut new_id));
    added.push(built_in(root, SUBSCRIBED_THREAD));
    added.extend(custom(root, List::Badges, &mut count, &mut new_id));

    let mut announcements = built_in(root, ANNOUNCEMENTS);
    let colored = "announcement/coloredAnnouncement/enabled";
    if let Some(colored) = old_bool(root, Some(colored)) {
        announcements["overrideColoredAnnouncements"] = json!(!colored);
    }
    added.push(announcements);
    added.extend(
        [CHANNEL_POINTS, AUTOMOD_CAUGHT, LOW_TRUST_USER].map(|legacy| built_in(root, legacy)),
    );
    added.push(json!({"id": "uncategorizednotification"}));

    let Some(list) = highlights(root) else {
        return;
    };
    list.extend(added);
    if let Some(root) = root.as_object_mut() {
        let misc = root
            .entry("misc")
            .or_insert_with(|| Value::Object(Map::new()));
        misc["settingsVersion"] = json!(1);
    }
}

/// Removes highlights that can't be read or repeat an ID, then adds the missing built-in ones.
pub fn clean_up(root: &mut Value) {
    let Some(list) = highlights(root) else {
        return;
    };
    let mut seen = HashSet::new();
    list.retain(|entry| {
        let Some(id) = text(entry, "id") else {
            return false;
        };
        let readable = BUILT_IN.contains(&id)
            || text(entry, "type").is_some_and(|kind| USER_TYPES.contains(&kind));
        id != "invalid" && readable && seen.insert(id.to_owned())
    });
    for id in BUILT_IN {
        if !seen.contains(id) {
            list.push(json!({ "id": id }));
        }
    }
}

/// `/emotes/showUnlistedEmotes` became `/emotes/showUnlistedSevenTVEmotes`.
pub fn rename_unlisted_emotes(root: &mut Value) {
    let Some(emotes) = root.get_mut("emotes").and_then(Value::as_object_mut) else {
        return;
    };
    let is_on = |key: &str| emotes.get(key).and_then(Value::as_bool) == Some(true);
    if is_on("showUnlistedEmotes") && !is_on("showUnlistedSevenTVEmotes") {
        emotes.insert("showUnlistedSevenTVEmotes".to_owned(), json!(true));
        emotes.remove("showUnlistedEmotes");
    }
}

/// A random (version 4) UUID, to tell highlights apart. Not for secrets.
pub(crate) fn random_id() -> String {
    let half = || u128::from(RandomState::new().hash_one(0_u8));
    let mut bits = (half() << 64) | half();
    bits = (bits & !(0xf << 76)) | (0x4 << 76);
    bits = (bits & !(0x3 << 62)) | (0x2 << 62);
    let hex = format!("{bits:032x}");
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}
