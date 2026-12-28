// SPDX-License-Identifier: MIT
//! Opening links as "Open links in incognito/private mode" says.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::App;

pub(crate) const OPEN_PRIVATE: &str = "/misc/openLinksIncognito";
pub(crate) const SEARCH_PRIVATE: &str = "/behaviour/search/incognito";

static LINKS: AtomicBool = AtomicBool::new(false);
static SEARCHES: AtomicBool = AtomicBool::new(false);

/// Takes a new value of the setting at `path`, if it is one of the two here.
pub(crate) fn configure(path: &str, on: bool) {
    match path {
        OPEN_PRIVATE => LINKS.store(on, Ordering::Relaxed),
        SEARCH_PRIVATE => SEARCHES.store(on, Ordering::Relaxed),
        _ => {}
    }
}

/// Opens a link a chat, the embed list or a split header offers.
pub(crate) fn open(url: &str, cx: &mut App) {
    open_as(url, LINKS.load(Ordering::Relaxed), cx);
}

/// Opens `url` privately if asked to and the default browser has such windows. As in C++, a
/// private window that fails to start is not replaced by a normal one.
pub(crate) fn open_as(url: &str, private: bool, cx: &mut App) {
    if private && platform::incognito::is_supported() {
        platform::incognito::open(url);
    } else {
        cx.open_url(url);
    }
}

/// Whether a search for selected text opens a private window.
pub(crate) fn searches_privately() -> bool {
    SEARCHES.load(Ordering::Relaxed) && platform::incognito::is_supported()
}
