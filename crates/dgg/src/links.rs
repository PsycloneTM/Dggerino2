// SPDX-License-Identifier: MIT
//! Hash links (`#youtube/<id>`), stream page URLs and markdown links. Port of the link helpers
//! of `DggMessage.cpp`; the other URL helpers are in [`crate::site`].

use url::Url;

use crate::site::site_url;

const INVALID: &str = "Invalid link";

const HASH_PLATFORMS: [&str; 9] = [
    "twitch-clip",
    "twitch-vod",
    "twitch",
    "youtube",
    "rumble",
    "angelthump",
    "linkers",
    "kick-vod",
    "kick",
];

/// The bigscreen page for a hash word as chat-gui links it (`#youtube/<id>`, `#kick/<name>`,
/// ...). `None` for anything else.
#[must_use]
pub fn hash_link_url(word: &str) -> Option<Url> {
    let fragment = word.strip_prefix('#')?;
    let (platform, id) = fragment.split_once('/')?;
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"_-/?=&.".contains(&b);
    if !HASH_PLATFORMS.contains(&platform) || id.is_empty() || !id.bytes().all(allowed) {
        return None;
    }
    let mut url = site_url("/bigscreen");
    url.set_fragment(Some(fragment));
    Some(url)
}

/// Turns a stream link into the hash word chat makes an embed of (for `/embed` and
/// `/postembed`). The scheme may be left out. The error is the text to show the user.
pub fn convert_to_hash_link(link: &str) -> Result<String, &'static str> {
    let trimmed = link.trim();
    if trimmed.is_empty() {
        return Err("Missing argument");
    }
    // `Url` silently encodes or drops these; the C++ app parses strictly.
    if trimmed
        .chars()
        .any(|c| c.is_whitespace() || c.is_control() || "<>\"{}|\\^`".contains(c))
    {
        return Err(INVALID);
    }
    let lower = trimmed.to_ascii_lowercase();
    let full = if lower.starts_with("http://") || lower.starts_with("https://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let url = Url::parse(&full).map_err(|_| INVALID)?;
    let word = hash_word(&url)?;
    // A word chat would not make a link of (`twitch.tv` alone gives `#twitch/`) is no embed.
    if hash_link_url(&word).is_none() {
        return Err(INVALID);
    }
    Ok(word)
}

/// The value of a query item, still percent-encoded.
fn query_item<'a>(url: &'a Url, key: &str) -> Option<&'a str> {
    url.query()?.split('&').find_map(|item| {
        let (name, value) = item.split_once('=').unwrap_or((item, ""));
        (name == key).then_some(value)
    })
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn is_word_or_dash(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A lowercase hex UUID (8-4-4-4-12).
fn is_uuid(text: &str) -> bool {
    text.len() == 36
        && text.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => matches!(b, b'0'..=b'9' | b'a'..=b'f'),
        })
}

fn youtube_word(url: &Url, video_id: &str) -> String {
    match query_item(url, "t").filter(|t| !t.is_empty()) {
        Some(time) => format!("#youtube/{video_id}?t={time}"),
        None => format!("#youtube/{video_id}"),
    }
}

/// chat-gui's switch over the host.
fn hash_word(url: &Url) -> Result<String, &'static str> {
    let host = url.host_str().ok_or(INVALID)?.to_ascii_lowercase();
    let path = url.path();
    let path = path.strip_prefix('/').unwrap_or(path);

    Ok(match host.as_str() {
        "twitch.tv" | "www.twitch.tv" => {
            let clip = path.split_once("/clip/").filter(|(channel, slug)| {
                !channel.is_empty()
                    && !channel.contains('/')
                    && (slug.is_empty() || is_word_or_dash(slug))
            });
            let vod = path
                .strip_prefix("videos/")
                .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
            if let Some((_, slug)) = clip {
                format!("#twitch-clip/{slug}")
            } else if let Some(id) = vod {
                format!("#twitch-vod/{id}")
            } else {
                format!("#twitch/{path}")
            }
        }
        "clips.twitch.tv" => format!("#twitch-clip/{path}"),
        "youtube.com" | "www.youtube.com" => {
            let embedded = || {
                ["shorts/", "live/", "embed/"]
                    .iter()
                    .find_map(|prefix| path.strip_prefix(prefix))
                    .filter(|id| id.len() == 11 && is_word_or_dash(id))
            };
            let video_id = query_item(url, "v")
                .or_else(embedded)
                .filter(|id| !id.is_empty())
                .ok_or("Invalid Youtube link - Missing video id")?;
            youtube_word(url, video_id)
        }
        "youtu.be" | "www.youtu.be" => youtube_word(url, path),
        "rumble.com" | "www.rumble.com" => {
            let id = path
                .strip_prefix("embed/")
                .map(|rest| rest.strip_suffix('/').unwrap_or(rest))
                .filter(|id| {
                    !id.is_empty()
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
                })
                .ok_or("Rumble links have to be embed links - https://rumble.com/embed/<id>")?;
            format!("#rumble/{id}")
        }
        "angelthump.com" => format!("#angelthump/{path}"),
        "linkers.ooo" | "www.linkers.ooo" => {
            let user = path
                .strip_prefix("user/")
                .map(|rest| rest.strip_suffix('/').unwrap_or(rest))
                .filter(|user| is_word(user))
                .ok_or("Linkers links have to be user links - https://linkers.ooo/user/<n>")?;
            format!("#linkers/{user}")
        }
        "kick.com" | "www.kick.com" => {
            if query_item(url, "clip").is_some() {
                return Err(INVALID);
            }
            match path
                .split_once("/videos/")
                .filter(|(channel, id)| is_word_or_dash(channel) && is_uuid(id))
            {
                Some((channel, id)) => format!("#kick-vod/{channel}/{id}"),
                None => format!("#kick/{path}"),
            }
        }
        _ => return Err(INVALID),
    })
}

/// Like `QUrl::toPercentEncoding`: everything but unreserved characters is escaped.
fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The link of a stream on its own site. `None` for an unknown platform. The id comes from the
/// server, so it is escaped.
#[must_use]
pub fn platform_url(platform: &str, id: &str) -> Option<Url> {
    // `Url` would resolve these away and point somewhere else.
    if id == "." || id == ".." {
        return None;
    }
    let id = percent_encode(id);
    let url = match platform {
        "twitch" => format!("https://www.twitch.tv/{id}"),
        "kick" => format!("https://kick.com/{id}"),
        "angelthump" => format!("https://angelthump.com/{id}"),
        "youtube" => format!("https://www.youtube.com/watch?v={id}"),
        "rumble" => format!("https://rumble.com/embed/{id}/"),
        "linkers" => format!("https://linkers.ooo/user/{id}"),
        _ => return None,
    };
    Url::parse(&url).ok()
}

/// The page of the stream a hash word stands for, for hover info.
#[must_use]
pub fn hash_link_preview_url(word: &str) -> Option<Url> {
    hash_link_url(word)?;
    let (platform, rest) = word.strip_prefix('#')?.split_once('/')?;
    // the id may carry a query (`?t=42`)
    let id = rest.split(['?', '&']).next().unwrap_or_default();
    if id.is_empty() || id == "." || id == ".." {
        return None;
    }
    match platform {
        "twitch-clip" => {
            Url::parse(&format!("https://clips.twitch.tv/{}", percent_encode(id))).ok()
        }
        "twitch-vod" => Url::parse(&format!(
            "https://www.twitch.tv/videos/{}",
            percent_encode(id)
        ))
        .ok(),
        _ => platform_url(platform, id),
    }
}

/// The address to give Streamlink: [`platform_url`], except where Streamlink can't play it.
#[must_use]
pub fn streamlink_url(platform: &str, id: &str) -> Option<Url> {
    if platform == "rumble" || platform == "linkers" {
        return None;
    }
    platform_url(platform, id)
}

/// `youtube` as `YouTube`, for menus. Unknown platforms are capitalized.
#[must_use]
pub fn platform_name(platform: &str) -> String {
    match platform {
        "youtube" => "YouTube".to_owned(),
        "angelthump" => "AngelThump".to_owned(),
        _ => {
            let mut chars = platform.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        }
    }
}

/// `[text](url)` for a markdown label. Server text and addresses are escaped so neither can add a
/// link of its own.
#[must_use]
pub fn markdown_link(text: &str, url: &Url) -> String {
    let mut escaped = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        // CommonMark: every ASCII punctuation character can be escaped
        if c.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    let mut target = String::with_capacity(url.as_str().len());
    for c in url.as_str().chars() {
        match c {
            '(' => target.push_str("%28"),
            ')' => target.push_str("%29"),
            '[' => target.push_str("%5B"),
            ']' => target.push_str("%5D"),
            '<' => target.push_str("%3C"),
            '>' => target.push_str("%3E"),
            '\\' => target.push_str("%5C"),
            ' ' => target.push_str("%20"),
            '"' => target.push_str("%22"),
            other => target.push(other),
        }
    }
    format!("[{escaped}]({target})")
}

#[cfg(test)]
mod tests {
    use super::convert_to_hash_link;

    #[test]
    fn converts_stream_links() {
        for (link, word) in [
            ("twitch.tv/destiny", "#twitch/destiny"),
            ("https://www.twitch.tv/videos/123", "#twitch-vod/123"),
            (
                "https://youtu.be/dQw4w9WgXcQ?t=42",
                "#youtube/dQw4w9WgXcQ?t=42",
            ),
            ("kick.com/destiny", "#kick/destiny"),
        ] {
            assert_eq!(convert_to_hash_link(link), Ok(word.to_owned()), "{link}");
        }
        assert!(convert_to_hash_link("twitch.tv").is_err());
        assert!(convert_to_hash_link("https://example.com/x").is_err());
    }
}
