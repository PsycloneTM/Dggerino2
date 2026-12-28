// SPDX-License-Identifier: MIT
//! What is behind the links in chat. Ported from `src/providers/links/LinkInfo.cpp` and
//! `LinkResolver.cpp`. Messages with the same link share what is known about it.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use tokio::runtime::Handle;

use crate::images::{int, text};

/// The usual API. `%1` stands for the link.
pub const API_URL: &str = "https://braize.pajlada.com/chatterino/link_resolver/%1";

const TIMEOUT_MS: u64 = 30_000;

/// How many links are remembered.
const LIMIT: usize = 5000;

/// What `QUrl::toPercentEncoding` escapes, except `/` and `:`.
const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/')
    .remove(b':');

/// How far a link is. It can only go on, never back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LinkState {
    /// Nothing was asked yet.
    Created,
    /// The API was asked.
    Loading,
    /// The API answered.
    Resolved,
    /// The API didn't answer.
    Errored,
}

/// What is known about a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkInfo {
    original_url: String,
    /// Where a click leads. Another address than in the message if links are unshortened.
    pub url: String,
    /// The text to show for the link, which can have HTML.
    pub tooltip: String,
    /// The address of a picture, or an empty text.
    pub thumbnail: String,
    state: LinkState,
}

impl LinkInfo {
    /// A link of which only the address is known.
    pub fn new(url: &str) -> Self {
        Self {
            original_url: url.to_owned(),
            url: url.to_owned(),
            tooltip: url.to_owned(),
            thumbnail: String::new(),
            state: LinkState::Created,
        }
    }

    /// The address in the message.
    pub fn original_url(&self) -> &str {
        &self.original_url
    }

    /// How far it is.
    pub fn state(&self) -> LinkState {
        self.state
    }

    /// Whether it was resolved or failed.
    pub fn is_loaded(&self) -> bool {
        self.state > LinkState::Loading
    }

    /// Goes on to `state`. Returns whether that changed anything.
    pub fn set_state(&mut self, state: LinkState) -> bool {
        let is_new = state > self.state;
        self.state = self.state.max(state);
        is_new
    }

    fn apply(&mut self, result: &NetworkResult, unshorten: bool) {
        if !result.is_success() {
            self.tooltip = format!("No link info found ({})", result.format_error());
            self.set_state(LinkState::Errored);
            return;
        }
        let answer = result.parse_json().unwrap_or_default();
        let shown = if int(&answer["status"]) == 200 {
            text(&answer["thumbnail"]).clone_into(&mut self.thumbnail);
            if let Some(link) = answer.get("link").filter(|_| unshorten) {
                text(link).clone_into(&mut self.url);
            }
            &answer["tooltip"]
        } else {
            &answer["message"]
        };
        let shown = percent_decode_str(text(shown)).decode_utf8_lossy();
        self.tooltip = shown.into_owned();
        self.set_state(LinkState::Resolved);
    }
}

/// The settings of links.
#[derive(Debug, Clone, Copy, Default)]
pub struct LinkSettings {
    /// `linkInfoTooltip`: links are only resolved if this is on.
    pub enabled: bool,
    /// `unshortLinks`.
    pub unshorten: bool,
}

#[derive(Default)]
struct Known {
    infos: HashMap<String, LinkInfo>,
    /// The links from old to new.
    order: VecDeque<String>,
}

type OnChange = Arc<dyn Fn(&LinkInfo) + Send + Sync>;

/// Asks the API about links.
pub struct LinkResolver {
    network: NetworkClient,
    url: String,
    runtime: Handle,
    settings: RwLock<LinkSettings>,
    known: Mutex<Known>,
    on_change: OnChange,
}

impl std::fmt::Debug for LinkResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkResolver")
            .field("url", &self.url)
            .finish_non_exhaustive()
    }
}

impl LinkResolver {
    /// `url` is usually [`API_URL`]. `on_change` is told when more is known about a link.
    pub fn new(
        network: NetworkClient,
        url: &str,
        settings: LinkSettings,
        runtime: Handle,
        on_change: impl Fn(&LinkInfo) + Send + Sync + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            network,
            url: url.to_owned(),
            runtime,
            settings: RwLock::new(settings),
            known: Mutex::default(),
            on_change: Arc::new(on_change),
        })
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn settings(&self) -> LinkSettings {
        let settings = self.settings.read();
        *settings.unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the settings for the links that are resolved from now on.
    pub fn set_settings(&self, settings: LinkSettings) {
        let mut current = self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        *current = settings;
    }

    /// What is known about a link. None if nothing was asked.
    pub fn info(&self, url: &str) -> Option<LinkInfo> {
        self.known().infos.get(url).cloned()
    }

    /// Asks about a link, unless that was done before or links aren't resolved.
    pub fn resolve(self: &Arc<Self>, url: &str) {
        if !self.settings().enabled {
            return;
        }
        {
            let mut known = self.known();
            if known.infos.contains_key(url) {
                return;
            }
            let mut info = LinkInfo::new(url);
            "Loading...".clone_into(&mut info.tooltip);
            info.set_state(LinkState::Loading);
            known.infos.insert(url.to_owned(), info);
            known.order.push_back(url.to_owned());
            if known.order.len() > LIMIT
                && let Some(oldest) = known.order.pop_front()
            {
                known.infos.remove(&oldest);
            }
        }
        let (this, url) = (self.clone(), url.to_owned());
        self.runtime.spawn(async move { this.ask(&url).await });
    }

    async fn ask(&self, url: &str) {
        let escaped = utf8_percent_encode(url, ESCAPED).to_string();
        let address = self.url.replace("%1", &escaped);
        let request = self.network.request(NetworkRequestType::Get, &address);
        let result = request.timeout(TIMEOUT_MS).send().await;
        let result = result.unwrap_or_else(|error| NetworkResult::err(error, None));
        let unshorten = self.settings().unshorten;
        let info = self.known().infos.get_mut(url).map(|info| {
            info.apply(&result, unshorten);
            info.clone()
        });
        if let Some(info) = info {
            (self.on_change)(&info);
        }
    }
}
