// SPDX-License-Identifier: MIT
//! Where the site and its services are. Everything that names a host or a path of destiny.gg
//! lives here, nowhere else. `CHATTERINO_DGG_SITE` (e.g. `https://www.destiny.gg`) and
//! `CHATTERINO_DGG_LOGS` (the log search page, to which `?username=<nick>` is added) override the
//! defaults. Port of the URL helpers of `DggMessage.cpp`.

use url::Url;

/// Default site.
pub const DEFAULT_SITE: &str = "https://www.destiny.gg";
/// Default log search page.
pub const DEFAULT_LOGS: &str = "https://rustlesearch.dev/";

/// Parses a URL literal of this crate. They are constants that parse, tested by every caller.
#[allow(clippy::expect_used)]
pub(crate) fn static_url(literal: &'static str) -> Url {
    Url::parse(literal).expect("a URL literal of this crate")
}

fn env_or(name: &str, default: &str) -> Url {
    std::env::var(name)
        .ok()
        .filter(|v| !v.is_empty())
        .and_then(|v| Url::parse(&v).ok())
        .or_else(|| Url::parse(default).ok())
        .unwrap_or_else(|| static_url(DEFAULT_SITE))
}

/// The site, with `path` (absolute or relative to the root) resolved against it.
#[must_use]
pub fn site_url(path: &str) -> Url {
    let base = env_or("CHATTERINO_DGG_SITE", DEFAULT_SITE);
    if path.is_empty() {
        return base;
    }
    let path = if path.starts_with('/') {
        path.to_owned()
    } else {
        format!("/{path}")
    };
    base.join(&path).unwrap_or(base)
}

/// The embedded chat page.
#[must_use]
pub fn chat_page_url() -> Url {
    site_url("/embed/chat")
}

/// `/api/chat/userinfo?username=<nick>`
#[must_use]
pub fn user_info_url(nick: &str) -> Url {
    let mut url = site_url("/api/chat/userinfo");
    url.query_pairs_mut().append_pair("username", nick);
    url
}

/// A user's profile page.
#[must_use]
pub fn profile_url(nick: &str) -> Url {
    let mut url = site_url("/");
    if let Ok(mut segments) = url.path_segments_mut() {
        segments.clear().push("u").push(nick);
    }
    url
}

/// The bigscreen page of a stream, as chat-gui links it (`#<platform>/<id>`).
#[must_use]
pub fn bigscreen_url(platform: &str, id: &str) -> Url {
    let mut url = site_url("/bigscreen");
    url.set_fragment(Some(&format!("{platform}/{id}")));
    url
}

/// The log search for a nick (lower-cased).
#[must_use]
pub fn logs_url(nick: &str) -> Url {
    let mut url = env_or("CHATTERINO_DGG_LOGS", DEFAULT_LOGS);
    url.query_pairs_mut()
        .append_pair("username", &nick.to_lowercase());
    url
}
