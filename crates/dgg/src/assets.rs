// SPDX-License-Identifier: MIT
//! The destiny.gg emotes and flairs, loaded from the CDN manifests and the emote stylesheet. Port
//! of `DggAssets.*`.
//!
//! The manifest says which image an emote has, but not how it is shown: many of the images are
//! sprite sheets, and the stylesheet (`emotes.css`) is what cuts the right part out for the right
//! user. Without the stylesheet (it failed to load) emotes are shown as their whole image.
//!
//! Images themselves belong to `chat-images` (WP-105): this module only says *which* image and
//! *how* to cut it ([`EmoteImage`]), so it needs no image decoder and no UI.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use chat_net::{NetworkClient, NetworkRequestType};
use emote_css::{DggEmoteContext, DggEmoteCss, DggEmoteStyle, Size, SpriteSheetSpec};
use serde_json::Value;
use url::Url;

use crate::flairs::tier_flair_name;
use crate::manifest::{
    DggEmoteDef, DggFlairDef, DggImageRef, can_use_emote, nick_color_flair, parse_emotes,
    parse_flair_css, parse_flairs,
};
use crate::user::DggUser;

/// DGG moved newer assets to `r2cdn.destiny.gg` (that's where flair127 lives, for example), and the
/// older host can serve stale lists. Ask the new host first and fall back to the old one.
const NEW_CDN: &str = "https://r2cdn.destiny.gg/";
const OLD_CDN: &str = "https://cdn.destiny.gg/";

const REQUEST_TIMEOUT_MS: u64 = 15_000;

fn cdn_urls(path: &str, now_seconds: i64) -> Vec<String> {
    // chat-gui adds `?_=<cache key>` to get around the CDN cache
    let stamp = now_seconds / 60;
    vec![
        format!("{NEW_CDN}{path}?_={stamp}"),
        format!("{NEW_CDN}{path}"),
        format!("{OLD_CDN}{path}"),
    ]
}

/// Moves an image URL of the old host to the new one. The old host keeps its files in a versioned
/// directory (`/4.68.0/emotes/x.gif`), the new one doesn't (`/emotes/x.gif`). URLs that already
/// point elsewhere stay as is.
#[must_use]
pub fn to_new_cdn(url: &str) -> String {
    let Ok(mut parsed) = Url::parse(url) else {
        return url.to_owned();
    };
    if parsed.host_str() != Some("cdn.destiny.gg") {
        return url.to_owned();
    }
    let path = parsed.path().to_owned();
    // `^/\d+\.\d+\.\d+(?=/)`
    let stripped = path
        .strip_prefix('/')
        .and_then(|rest| {
            let (first, tail) = rest.split_once('/')?;
            let is_version = {
                let parts: Vec<&str> = first.split('.').collect();
                parts.len() == 3
                    && parts
                        .iter()
                        .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
            };
            is_version.then(|| format!("/{tail}"))
        })
        .unwrap_or(path);
    if parsed.set_host(Some("r2cdn.destiny.gg")).is_err() {
        return url.to_owned();
    }
    parsed.set_path(&stripped);
    parsed.to_string()
}

fn directory_of(url: &str) -> String {
    let clean = url.split('?').next().unwrap_or(url);
    clean
        .rfind('/')
        .map_or_else(String::new, |i| clean[..=i].to_owned())
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn sheet_size_of(image: &DggImageRef) -> Size {
    if image.width > 0 && image.height > 0 {
        Size::new(image.width, image.height)
    } else {
        Size::default()
    }
}

/// How the image of an emote or badge is to be used. Built the way `imageSetFor` chose it in C++.
#[derive(Debug, Clone, PartialEq)]
pub enum EmoteImage {
    /// The whole image, which may be animated, drawn as a square of `size` pixels.
    Autoscaled {
        /// Where the image is.
        url: String,
        /// Edge of the square.
        size: u16,
    },
    /// The whole image at `scale` (`size` is the image's own size, empty if unknown).
    Whole {
        /// Where the image is.
        url: String,
        /// Scale factor.
        scale: f64,
        /// The image's own size.
        size: Size,
    },
    /// A sprite sheet, cut into frames by `spec`.
    SpriteSheet {
        /// Where the image is.
        url: String,
        /// Which parts, in which order, with which filters.
        spec: Box<SpriteSheetSpec>,
    },
}

/// An emote, ready for the message builder.
#[derive(Debug, Clone, PartialEq)]
pub struct EmoteAsset {
    /// The word that turns into the emote.
    pub name: String,
    /// The tooltip, as the HTML subset the tooltip widget takes.
    pub tooltip: String,
    /// The creator, empty if unknown.
    pub author: String,
    /// The image and how to cut it.
    pub image: EmoteImage,
    /// What the stylesheet said (`valid` is false without a stylesheet rule).
    pub style: DggEmoteStyle,
    /// Shared clock position at which the containing message was built. Set for finite CSS
    /// animations so image loading latency does not shift their start relative to sibling emotes.
    pub animation_start_position: Option<u64>,
}

/// A flair badge, ready for the message builder.
#[derive(Debug, Clone, PartialEq)]
pub struct BadgeAsset {
    /// The flair's label.
    pub name: String,
    /// The tooltip.
    pub tooltip: String,
    /// The image.
    pub image: EmoteImage,
    /// Image size from the stylesheet or manifest (width, height), if known.
    pub size: Size,
}

fn image_for(image: &DggImageRef, style: &DggEmoteStyle) -> EmoteImage {
    let size = sheet_size_of(image);
    let url = image.url.clone();
    if style.is_scaled_whole_image() {
        // `background-size`: the whole (possibly animated) image, drawn at another size. A square
        // target is the common case (BlueWave: 32px).
        let target = style.background_size;
        if target.w == target.h {
            if let Ok(size) = u16::try_from(target.w) {
                return EmoteImage::Autoscaled { url, size };
            }
        } else if !size.is_empty() {
            return EmoteImage::Whole {
                url,
                scale: f64::from(target.w) / f64::from(size.w),
                size,
            };
        }
    }
    if style.valid && !style.is_whole_image(size) {
        return EmoteImage::SpriteSheet {
            url,
            spec: Box::new(style.sprite.clone()),
        };
    }
    EmoteImage::Whole {
        url,
        scale: 1.0,
        size,
    }
}

fn make_emote(
    def: &DggEmoteDef,
    style: &DggEmoteStyle,
    animation_start_position: Option<u64>,
) -> EmoteAsset {
    let mut tooltip = format!("{}<br>DGG Emote", html_escape(&def.prefix));
    if def.patreon_only {
        tooltip.push_str("<br>Patreon only");
    } else if def.minimum_sub_tier > 0 {
        tooltip.push_str(&format!("<br>Subscriber tier {}+", def.minimum_sub_tier));
    }
    if !def.creator.is_empty() {
        tooltip.push_str(&format!("<br>By: {}", html_escape(&def.creator)));
    }
    EmoteAsset {
        name: def.prefix.clone(),
        tooltip,
        author: def.creator.clone(),
        image: image_for(&def.image, style),
        style: style.clone(),
        animation_start_position: style
            .sprite
            .plays_once()
            .then_some(animation_start_position)
            .flatten(),
    }
}

fn make_badge(def: &DggFlairDef) -> BadgeAsset {
    let mut tooltip = html_escape(&def.label);
    if !def.description.is_empty() {
        tooltip.push_str("<br>");
        tooltip.push_str(&html_escape(&def.description));
    }
    BadgeAsset {
        name: def.label.clone(),
        tooltip,
        image: image_for(&def.image, &DggEmoteStyle::default()),
        size: Size::new(def.image.width, def.image.height),
    }
}

/// How the nick is drawn, from the user's flairs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NickStyle {
    /// `None` if no flair has a colour (and none is rainbow). For a rainbow flair this is its plain
    /// colour, if it has one, used when paints are turned off. As `[r, g, b]`.
    pub color: Option<[u8; 3]>,
    /// The winning flair is rainbow-coloured.
    pub rainbow: bool,
}

/// `#RGB` or `#RRGGBB`.
fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |i: usize, len: usize| u8::from_str_radix(&hex[i..i + len], 16).ok();
    match hex.len() {
        3 => Some([digit(0, 1)? * 17, digit(1, 1)? * 17, digit(2, 1)? * 17]),
        6 => Some([digit(0, 2)?, digit(2, 2)?, digit(4, 2)?]),
        _ => None,
    }
}

/// Who may use an emote, in the order the emote menu lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EmoteAccess {
    /// Everybody.
    Everyone,
    /// Subscribers of this tier and up.
    Tier(i32),
    /// Patreon members.
    Patreon,
}

/// An emote of the emote menu, with who may use it.
#[derive(Debug, Clone, PartialEq)]
pub struct MenuEmote {
    /// The emote.
    pub emote: Arc<EmoteAsset>,
    /// 0 means everyone may use it.
    pub minimum_sub_tier: i32,
    /// Only Patreon members may use it.
    pub patreon_only: bool,
}

impl MenuEmote {
    /// Who may use it.
    #[must_use]
    pub fn access(&self) -> EmoteAccess {
        if self.patreon_only {
            EmoteAccess::Patreon
        } else if self.minimum_sub_tier > 0 {
            EmoteAccess::Tier(self.minimum_sub_tier)
        } else {
            EmoteAccess::Everyone
        }
    }
}

struct EmoteEntry {
    def: DggEmoteDef,
    /// The emote in a context without a user (the same for everybody if the stylesheet doesn't have
    /// per-user rules for it).
    emote: Arc<EmoteAsset>,
    /// The stylesheet has rules that depend on the user or the message.
    contextual: bool,
    /// The style `emote` was built from (for a plain context).
    style: DggEmoteStyle,
}

/// What a download of the four assets brought. `None` is a failed or unusable download: it keeps
/// what was loaded before.
#[derive(Debug, Clone, Default)]
pub struct FetchedAssets {
    /// `emotes/emotes.json`
    pub emotes: Option<Vec<Value>>,
    /// `flairs/flairs.json`
    pub flairs: Option<Vec<Value>>,
    /// `emotes/emotes.css`
    pub emote_css: Option<String>,
    /// `flairs/flairs.css` with the URL it came from.
    pub flair_css: Option<(String, String)>,
}

async fn fetch_first<T>(
    client: &NetworkClient,
    urls: &[String],
    mut usable: impl FnMut(&chat_net::NetworkResult) -> Option<T>,
) -> Option<(T, String)> {
    for url in urls {
        match client
            .request(NetworkRequestType::Get, url)
            .timeout(REQUEST_TIMEOUT_MS)
            .send()
            .await
        {
            Ok(result) if result.is_success() => {
                if let Some(value) = usable(&result) {
                    tracing::debug!(target: "dgg", "loaded {url}");
                    return Some((value, url.clone()));
                }
                // Answered, but with nothing we can use: try the next one
                tracing::warn!(target: "dgg", "unusable answer from {url}");
            }
            Ok(result) => {
                tracing::warn!(target: "dgg", "failed to load {url}: {}", result.format_error())
            }
            Err(error) => tracing::warn!(target: "dgg", "failed to load {url}: {error}"),
        }
    }
    None
}

fn nonempty_array(result: &chat_net::NetworkResult) -> Option<Vec<Value>> {
    result.parse_json_array().filter(|a| !a.is_empty())
}

fn nonblank_text(result: &chat_net::NetworkResult) -> Option<String> {
    let text = String::from_utf8_lossy(result.get_data()).into_owned();
    (!text.trim().is_empty()).then_some(text)
}

/// Downloads both manifests and both stylesheets at once, each from the first CDN host that
/// answers with something usable.
pub async fn fetch_assets(client: &NetworkClient, now_seconds: i64) -> FetchedAssets {
    let emotes_urls = cdn_urls("emotes/emotes.json", now_seconds);
    let flairs_urls = cdn_urls("flairs/flairs.json", now_seconds);
    let emote_css_urls = cdn_urls("emotes/emotes.css", now_seconds);
    let flair_css_urls = cdn_urls("flairs/flairs.css", now_seconds);

    let (emotes, flairs, emote_css, flair_css) = tokio::join!(
        fetch_first(client, &emotes_urls, nonempty_array),
        fetch_first(client, &flairs_urls, nonempty_array),
        fetch_first(client, &emote_css_urls, nonblank_text),
        fetch_first(client, &flair_css_urls, nonblank_text),
    );
    FetchedAssets {
        emotes: emotes.map(|(v, _)| v),
        flairs: flairs.map(|(v, _)| v),
        emote_css: emote_css.map(|(v, _)| v),
        flair_css,
    }
}

/// The emotes and flairs. Build it, [`load`](Self::load) it, then share it (`Arc<RwLock<_>>`);
/// every lookup takes `&self`.
#[derive(Default)]
pub struct DggAssets {
    emotes: Vec<EmoteEntry>,
    emote_index: HashMap<String, usize>,
    css: DggEmoteCss,

    /// Emotes in a context that gives them a different look from `EmoteEntry::emote`, by emote
    /// name and style.
    styled: Mutex<HashMap<String, Arc<EmoteAsset>>>,
    next_play_id: AtomicU64,

    flairs: Vec<DggFlairDef>,
    /// Flairs that have an image in `flairs.css`. The manifest misses some.
    css_flairs: Vec<DggFlairDef>,
    /// The raw `flairs.css`; parsed again whenever the manifest changes.
    flair_css: String,
    /// The directory `flairs.css` came from; its relative URLs start there.
    flair_css_base: String,
    badges: HashMap<String, Arc<BadgeAsset>>,
    /// CSS `order` of the badges that have one, by flair name.
    badge_order: HashMap<String, i32>,
    reported_missing: Mutex<HashSet<String>>,

    ready: bool,
}

impl std::fmt::Debug for DggAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DggAssets")
            .field("emotes", &self.emotes.len())
            .field("flairs", &self.flairs.len())
            .field("badges", &self.badges.len())
            .field("ready", &self.ready)
            .finish_non_exhaustive()
    }
}

impl DggAssets {
    /// No assets: every lookup finds nothing until [`Self::load`] or [`Self::apply`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Downloads and applies the assets. A failed download keeps what was loaded before. After the
    /// first call (whether or not the downloads worked) [`Self::is_ready`] is true: messages that
    /// arrive before this would be built without emotes, so the chat server holds them back until
    /// then.
    pub async fn load(&mut self, client: &NetworkClient, now_seconds: i64) {
        let fetched = fetch_assets(client, now_seconds).await;
        self.apply(&fetched);
    }

    /// Applies downloaded assets (see [`fetch_assets`]). Useful to download without holding the
    /// lock around the whole assets object.
    pub fn apply(&mut self, fetched: &FetchedAssets) {
        if let Some(json) = &fetched.emotes {
            self.apply_emotes(json);
        }
        if let Some(json) = &fetched.flairs {
            self.apply_flairs(json);
        }
        if let Some(css) = &fetched.emote_css {
            self.apply_css(css);
        }
        if let Some((css, url)) = &fetched.flair_css {
            self.apply_flair_css(css, url);
        }
        self.ready = true;
    }

    /// Whether the first load has finished.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    fn apply_emotes(&mut self, json: &[Value]) {
        let defs = parse_emotes(json);
        if defs.is_empty() {
            // An unreadable or empty answer keeps what we had.
            tracing::warn!(target: "dgg", "the emote manifest has no emotes");
            return;
        }

        let mut entries = Vec::with_capacity(defs.len());
        let mut index = HashMap::with_capacity(defs.len());
        for mut def in defs {
            def.image.url = to_new_cdn(&def.image.url);
            if !def.image.is_valid() || index.contains_key(&def.prefix) {
                continue;
            }
            index.insert(def.prefix.clone(), entries.len());
            let style = DggEmoteStyle::default();
            entries.push(EmoteEntry {
                emote: Arc::new(make_emote(&def, &style, None)),
                def,
                contextual: false,
                style,
            });
        }
        tracing::debug!(target: "dgg", "loaded {} emotes", entries.len());
        self.emotes = entries;
        self.emote_index = index;

        // The emotes look different with and without the stylesheet, and it may have arrived
        // first.
        self.rebuild_emotes();
    }

    fn apply_css(&mut self, css: &str) {
        let parsed = DggEmoteCss::parse(css);
        if parsed.is_empty() {
            // Keep what we had, like for the manifests.
            tracing::warn!(target: "dgg", "the emote stylesheet has no usable rules");
            return;
        }
        let stats = parsed.stats();
        tracing::debug!(
            target: "dgg",
            "loaded the emote stylesheet: {} rules for {} emotes, {} keyframes, {} rules skipped",
            stats.rules,
            stats.emotes,
            stats.keyframes,
            stats.unsupported_rules
        );
        for reason in parsed.describe_unsupported() {
            tracing::debug!(target: "dgg", "  skipped: {reason}");
        }
        self.css = parsed;
        self.rebuild_emotes();
    }

    fn rebuild_emotes(&mut self) {
        self.styled
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();

        for entry in &mut self.emotes {
            let mut style = DggEmoteStyle::default();
            entry.contextual = false;
            if self.css.has_emote(&entry.def.prefix) {
                style = self.css.resolve(
                    &entry.def.prefix,
                    &DggEmoteContext::default(),
                    sheet_size_of(&entry.def.image),
                );
                entry.contextual = self.css.depends_on_context(&entry.def.prefix);
            }
            if !style.notes.is_empty() {
                tracing::debug!(
                    target: "dgg",
                    "emote {} is not fully reproduced: {}",
                    entry.def.prefix,
                    style.notes.join("; ")
                );
            }
            entry.emote = Arc::new(make_emote(&entry.def, &style, None));
            entry.style = style;
        }
    }

    fn apply_flairs(&mut self, json: &[Value]) {
        let mut defs = parse_flairs(json);
        if defs.is_empty() {
            tracing::warn!(target: "dgg", "the flair manifest has no flairs");
            return;
        }
        for def in &mut defs {
            def.image.url = to_new_cdn(&def.image.url);
        }
        tracing::debug!(target: "dgg", "loaded {} flairs", defs.len());
        self.flairs = defs;
        self.rebuild_badges();
    }

    fn apply_flair_css(&mut self, css: &str, source_url: &str) {
        if css.trim().is_empty() {
            // Keep what we had, like for the manifests.
            tracing::warn!(target: "dgg", "the flair stylesheet is empty");
            return;
        }
        // Parsed in rebuild_badges: the image URLs in it are relative, and which directory they
        // belong to is only known once the manifest has arrived.
        self.flair_css = css.to_owned();
        self.flair_css_base = directory_of(source_url);
        self.rebuild_badges();
    }

    fn rebuild_badges(&mut self) {
        // The stylesheet's `url("abc.png")` is relative to the directory it was served from
        // (https://r2cdn.destiny.gg/flairs/ for flair127). The old host keeps files in a
        // versioned directory instead, so when the stylesheet only came from there, borrow that
        // directory from the manifest.
        let mut css_base = self.flair_css_base.clone();
        if !css_base.starts_with(NEW_CDN) {
            for def in &self.flairs {
                let url = &def.image.url;
                if let (true, Some(slash)) = (def.image.is_valid(), url.rfind('/'))
                    && slash > 0
                {
                    css_base = url[..=slash].to_owned();
                    break;
                }
            }
        }
        if css_base.is_empty() {
            css_base = format!("{NEW_CDN}flairs/");
        }
        self.css_flairs.clear();
        if !self.flair_css.is_empty() {
            self.css_flairs = parse_flair_css(&self.flair_css, &css_base);
            tracing::debug!(
                target: "dgg",
                "loaded {} flair images from the stylesheet, base {css_base}",
                self.css_flairs.len()
            );
        }

        // The stylesheet is the main source for badge images and their order. The manifest only
        // fills in flairs the stylesheet has no image for (its images are the same ones in most
        // cases).
        let manifest_by_name: HashMap<&str, &DggFlairDef> = self
            .flairs
            .iter()
            .rev()
            .map(|f| (f.name.as_str(), f))
            .collect();

        let mut badges: HashMap<String, Arc<BadgeAsset>> = HashMap::new();
        let mut orders: HashMap<String, i32> = HashMap::new();
        for def in &self.css_flairs {
            orders.entry(def.name.clone()).or_insert(def.order);
            if !def.image.is_valid() {
                continue;
            }
            // The stylesheet has no names: take the label and description from the manifest when
            // it lists the flair.
            let mut named = def.clone();
            if let Some(manifest) = manifest_by_name.get(def.name.as_str()) {
                named.label.clone_from(&manifest.label);
                named.description.clone_from(&manifest.description);
            }
            badges
                .entry(def.name.clone())
                .or_insert_with(|| Arc::new(make_badge(&named)));
        }

        let mut from_manifest = 0usize;
        for def in &self.flairs {
            if def.image.is_valid() && !badges.contains_key(&def.name) {
                badges.insert(def.name.clone(), Arc::new(make_badge(def)));
                from_manifest += 1;
            }
        }
        tracing::debug!(
            target: "dgg",
            "{} flair badges, {from_manifest} of them only from the manifest",
            badges.len()
        );
        self.badges = badges;
        self.badge_order = orders;
    }

    /// Every emote, whoever may use it: the emote menu shows all of them. Each emote looks the way
    /// it does without a user. In the order of the manifest.
    #[must_use]
    pub fn menu_emotes(&self) -> Vec<MenuEmote> {
        self.emotes
            .iter()
            .map(|e| MenuEmote {
                emote: Arc::clone(&e.emote),
                minimum_sub_tier: e.def.minimum_sub_tier,
                patreon_only: e.def.patreon_only,
            })
            .collect()
    }

    /// The emote called `name` as the emote menu has it.
    #[must_use]
    pub fn menu_emote(&self, name: &str) -> Option<Arc<EmoteAsset>> {
        self.entry(name).map(|e| Arc::clone(&e.emote))
    }

    fn entry(&self, name: &str) -> Option<&EmoteEntry> {
        self.emote_index.get(name).and_then(|&i| self.emotes.get(i))
    }

    /// Whether `word` is an emote that `user` may use, without building anything. Used to work out
    /// which elements a message has before the emotes are styled (selectors such as
    /// `.emote + .emote.Chatting` look at the neighbours). Matching is case-sensitive and on whole
    /// words only, like chat-gui.
    #[must_use]
    pub fn is_emote_for(&self, word: &str, user: &DggUser) -> bool {
        self.entry(word)
            .is_some_and(|e| can_use_emote(&e.def, user))
    }

    /// The emote for `word`, if there is one and `user` may use it, in a plain chat line.
    #[must_use]
    pub fn emote_for(&self, word: &str, user: &DggUser) -> Option<Arc<EmoteAsset>> {
        self.emote_for_in(word, user, &self.emote_context_for(user, false, false))
    }

    /// Like [`Self::emote_for`], but the emote looks the way the stylesheet makes it look in a
    /// message in `context` (which part of its image, what size, which colours: it depends on who
    /// wrote the message).
    #[must_use]
    pub fn emote_for_in(
        &self,
        word: &str,
        user: &DggUser,
        context: &DggEmoteContext,
    ) -> Option<Arc<EmoteAsset>> {
        let entry = self.entry(word)?;
        if !can_use_emote(&entry.def, user) {
            return None;
        }
        Some(self.emote_in_context(entry, context))
    }

    /// The emote of a combo line, which looks different from the one in a chat line: it has no
    /// author, so nobody's rules apply to it, and `combo_count` can pick another look at higher
    /// counts. Whoever may use the emote: a combo needs the *last* line's author to be allowed,
    /// which the caller checks. `None` if there is no such emote.
    #[must_use]
    pub fn combo_emote_for(&self, name: &str, combo_count: i32) -> Option<Arc<EmoteAsset>> {
        let entry = self.entry(name)?;
        let context = DggEmoteContext {
            combo_message: true,
            combo_count,
            ..DggEmoteContext::default()
        };
        Some(self.emote_in_context(entry, &context))
    }

    fn emote_in_context(&self, entry: &EmoteEntry, context: &DggEmoteContext) -> Arc<EmoteAsset> {
        if !entry.contextual {
            if entry.style.valid && entry.style.sprite.plays_once() {
                // Standalone finite animations start when their image is ready. The shared
                // message timestamp is reserved for context-dependent CSS (notably sibling
                // combos), where separate emote images must enter the same animation timeline.
                return Arc::new(make_emote(
                    &entry.def,
                    &self.with_own_play(entry.style.clone()),
                    None,
                ));
            }
            return Arc::clone(&entry.emote);
        }

        let style = self
            .css
            .resolve(&entry.def.prefix, context, sheet_size_of(&entry.def.image));
        if style.valid && style.sprite.plays_once() {
            return Arc::new(make_emote(
                &entry.def,
                &self.with_own_play(style),
                context.animation_start_position,
            ));
        }
        let key = format!("{}|{}", entry.def.prefix, style.cache_key());
        let mut styled = self.styled.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(cached) = styled.get(&key) {
            return Arc::clone(cached);
        }
        let emote = Arc::new(make_emote(&entry.def, &style, None));
        styled.insert(key, Arc::clone(&emote));
        emote
    }

    /// `style` for one use of an emote that plays a limited number of times. Each use gets its own
    /// image instance, and the message's CSS animation start position is retained separately so
    /// asynchronous image loading cannot restart or desynchronize it.
    fn with_own_play(&self, mut style: DggEmoteStyle) -> DggEmoteStyle {
        style.sprite.instance_id = self.next_play_id.fetch_add(1, Ordering::Relaxed) + 1;
        style
    }

    /// What chat-gui's page around the emotes of a message looks like, as far as the stylesheet can
    /// tell. `is_action` is a `/me` line, `backlog` one from the history replay.
    #[must_use]
    pub fn emote_context_for(
        &self,
        user: &DggUser,
        is_action: bool,
        backlog: bool,
    ) -> DggEmoteContext {
        let mut message_classes = user.features.clone();
        if is_action {
            message_classes.push("msg-me".to_owned());
        }
        if backlog {
            message_classes.push("msg-historical".to_owned());
        }
        DggEmoteContext {
            username: user.nick.to_lowercase(),
            message_classes,
            // The nick only gets the class of the flair that colours it
            nick_color_flair: nick_color_flair(&self.flairs, &user.features)
                .map(|f| f.name.clone())
                .unwrap_or_default(),
            ..DggEmoteContext::default()
        }
    }

    /// Badge images for the user's flairs. chat-gui draws them in a flex row, so the CSS `order` of
    /// `flairs.css` decides (lower first), and flairs with the same value stay in the order of the
    /// user's `features`. Flairs without an image are skipped, and so are the subscription badges
    /// (`subscriber` and the Tier 1 to 5 flairs).
    #[must_use]
    pub fn badges_for(&self, user: &DggUser) -> Vec<Arc<BadgeAsset>> {
        // The subscription badges are not shown: the generic `subscriber` one and the tier ones.
        // The nick colour (and the Tier 5 rainbow) comes from the flairs, not from this list, and
        // is unchanged.
        let is_hidden = |feature: &str| {
            feature == "subscriber" || (1..=5).any(|tier| tier_flair_name(tier) == Some(feature))
        };

        let mut found: Vec<(i32, Arc<BadgeAsset>)> = Vec::new();
        for feature in &user.features {
            if is_hidden(feature) {
                continue;
            }
            let Some(badge) = self.badges.get(feature) else {
                if feature.starts_with("flair")
                    && self
                        .reported_missing
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(feature.clone())
                {
                    tracing::debug!(
                        target: "dgg",
                        "no badge image for {feature} (not in flairs.css with an image, nor in flairs.json)"
                    );
                }
                continue;
            };
            found.push((
                self.badge_order.get(feature).copied().unwrap_or(0),
                Arc::clone(badge),
            ));
        }
        // Stable, so equal orders keep the order of the features
        found.sort_by_key(|(order, _)| *order);
        found.into_iter().map(|(_, badge)| badge).collect()
    }

    /// How the nick is drawn, from the user's flairs.
    #[must_use]
    pub fn nick_style_for(&self, user: &DggUser) -> NickStyle {
        let Some(flair) = nick_color_flair(&self.flairs, &user.features) else {
            return NickStyle::default();
        };
        NickStyle {
            color: parse_hex_color(&flair.color),
            rainbow: flair.rainbow_color,
        }
    }

    /// The `features` name of the manifest flair with this label (compared without case), e.g.
    /// "VIP" -> its name. `None` if the manifest has none. Used where a flair's name isn't known up
    /// front.
    #[must_use]
    pub fn flair_name_for_label(&self, label: &str) -> Option<String> {
        let wanted = label.to_lowercase();
        self.flairs
            .iter()
            .find(|f| f.label.to_lowercase() == wanted)
            .map(|f| f.name.clone())
    }
}
