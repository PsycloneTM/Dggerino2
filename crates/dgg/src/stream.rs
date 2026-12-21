// SPDX-License-Identifier: MIT
//! What the site says about the broadcast. Port of `DggStream.*`.

use serde_json::{Map, Value};
use url::Url;

use crate::json::{I64_LIMIT, bool_of, clamped_i64, str_of};
use crate::site::site_url;
use crate::time::{now_seconds, parse_iso_seconds};

/// One live platform: where to find the stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DggLiveStream {
    /// `youtube`, `kick`, ...
    pub platform: String,
    /// The video id (`youtube`) or the channel (`kick`), as in the bigscreen link.
    pub id: String,
}

/// What the site says about the broadcast, boiled down from `/api/info/stream`.
///
/// The site lists one entry per platform (`youtube`, `kick`, `twitch`, ...; null when the platform
/// has nothing). Destiny is often live on several at once, so this folds them together: he is
/// live if any of them is, the viewers are added up, and the title, game and thumbnail come from
/// the first live platform that has one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DggStreamInfo {
    /// Live on at least one platform.
    pub is_live: bool,
    /// Names of the platforms that are live (`youtube`, `kick`), sorted.
    pub platforms: Vec<String>,
    /// The live platforms with their ids, in the order of `platforms`. A platform that didn't say
    /// its id is only in `platforms`.
    pub streams: Vec<DggLiveStream>,
    /// The stream title.
    pub title: String,
    /// The game.
    pub game: String,
    /// A picture of the stream. A common format (jpg) is preferred over `.webp`.
    pub thumbnail_url: String,
    /// When the earliest live platform went live, as Unix seconds. `None` if not told.
    pub started_at: Option<i64>,
    /// Viewers on all live platforms together.
    pub viewers: u64,
}

impl DggStreamInfo {
    /// How long the stream has been live at `now` (Unix seconds), like `1h 23m` or `43m`. Empty if
    /// the start isn't known.
    #[must_use]
    pub fn uptime_at(&self, now: i64) -> String {
        self.started_at
            .map_or_else(String::new, |s| format_uptime(now - s))
    }

    /// [`Self::uptime_at`] for the current time.
    #[must_use]
    pub fn uptime(&self) -> String {
        self.uptime_at(now_seconds())
    }
}

/// `/api/info/stream`
#[must_use]
pub fn stream_info_url() -> Url {
    site_url("/api/info/stream")
}

/// `seconds` as `1h 23m`, `43m` or `<1m`. Empty if negative.
#[must_use]
pub fn format_uptime(seconds: i64) -> String {
    if seconds < 0 {
        return String::new();
    }
    let minutes = seconds / 60;
    if minutes < 1 {
        return "<1m".to_owned();
    }
    let hours = minutes / 60;
    if hours < 1 {
        return format!("{minutes}m");
    }
    format!("{hours}h {}m", minutes % 60)
}

fn is_webp(url: &str) -> bool {
    let path = Url::parse(url).map_or_else(|_| url.to_owned(), |u| u.path().to_owned());
    path.to_ascii_lowercase().ends_with(".webp")
}

/// Folds the per-platform entries (`{"youtube": {...}|null, ...}`) into one answer. Shared by the
/// HTTP answer and the live socket's frame.
fn fold_streams(streams: &Map<String, Value>) -> DggStreamInfo {
    let mut out = DggStreamInfo::default();
    let mut have_jpg_thumbnail = false;

    // Sorted by key, which keeps the result stable (and `platforms` sorted).
    let mut entries: Vec<(&String, &Value)> = streams.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));

    for (platform, value) in entries {
        // `null` is how the site says "nothing on this platform".
        if !value.is_object() || !bool_of(value, "live") {
            continue;
        }

        out.is_live = true;
        out.platforms.push(platform.clone());
        let id = str_of(value, "id");
        if !id.is_empty() {
            out.streams.push(DggLiveStream {
                platform: platform.clone(),
                id,
            });
        }
        let viewers = clamped_i64(
            value.get("viewers").and_then(Value::as_f64).unwrap_or(0.0),
            I64_LIMIT,
        );
        out.viewers = out
            .viewers
            .saturating_add(u64::try_from(viewers.max(0)).unwrap_or(0));

        if out.title.is_empty() {
            out.title = str_of(value, "status_text");
        }
        if out.game.is_empty() {
            out.game = str_of(value, "game");
        }

        let preview = str_of(value, "preview");
        if !preview.is_empty() {
            let webp = is_webp(&preview);
            if out.thumbnail_url.is_empty() || (!have_jpg_thumbnail && !webp) {
                out.thumbnail_url = preview;
                have_jpg_thumbnail = !webp;
            }
        }

        // `2026-11-22T18:15:56+0000`
        if let Some(started) = parse_iso_seconds(&str_of(value, "started_at"))
            && out.started_at.is_none_or(|s| started < s)
        {
            out.started_at = Some(started);
        }
    }
    out
}

fn streams_of(data: &Value) -> Option<&Map<String, Value>> {
    data.get("streams")?.as_object()
}

/// Reads the answer of the site's stream info:
/// `{"success": true, "data": {"streams": {"youtube": {...}|null, ...}}}`.
///
/// `None` if the site said no or sent something else, so that the caller keeps what it knew
/// instead of calling a failed request "offline". An answer where every platform is null is a real
/// answer: not live.
#[must_use]
pub fn parse_stream_info(root: &Value) -> Option<DggStreamInfo> {
    if !bool_of(root, "success") {
        return None;
    }
    streams_of(root.get("data")?).map(fold_streams)
}

/// Reads a frame of the live socket (`wss://live.destiny.gg/`):
/// `{"type": "dggApi:streamInfo", "data": {"streams": {...}}}`. It carries the same per-platform
/// entries as the HTTP answer, without the `success` flag.
///
/// `None` if the frame is of another type or has no `streams`.
#[must_use]
pub fn parse_stream_info_frame(message: &Value) -> Option<DggStreamInfo> {
    if message.get("type").and_then(Value::as_str) != Some("dggApi:streamInfo") {
        return None;
    }
    streams_of(message.get("data")?).map(fold_streams)
}
