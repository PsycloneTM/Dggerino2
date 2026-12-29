// SPDX-License-Identifier: MIT
//! Emote and badge images for the live chat: fetches them, and turns the DGG assets into
//! `chat-images` images.

use std::{
    borrow::Cow,
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use chat_images::{
    AnimationClock, Bitmap, Image, ImageLoader, ImagePtr, ImageRuntime, ImageSet,
    emoji::{EmojiPart, Emojis},
    install_runtime, runtime,
};
use chat_model::emote::{Emote, EmotePtr};
use chat_net::NetworkClient;
use chat_util::aliases::{Tooltip, Url};
use dgg::{
    assets::{BadgeAsset, EmoteAsset, EmoteImage},
    builder::{
        board::{BOARD_SCALE, board_picture},
        combo::{ImageFactory, LineImage},
        words::{EmoteFactory, WordPart},
    },
};
use gpui::AssetSource as _;
use tokio::sync::{
    Semaphore,
    mpsc::{UnboundedSender, unbounded_channel},
};

use crate::{icons::Icons, image_cache::ImageCache, overlay_text::OverlayText};

/// Images fetched and decoded at the same time.
const PARALLEL_LOADS: usize = 8;

/// How long after the start the old cached images are removed, as in C++.
const CLEANUP_DELAY: Duration = Duration::from_secs(60);

type Done = Box<dyn FnOnce(Option<Vec<u8>>) + Send>;

struct Loader {
    requests: UnboundedSender<(String, Done)>,
}

impl ImageLoader for Loader {
    fn load(&self, url: &Url, done: Done) {
        if let Err(error) = self.requests.send((url.as_str().to_owned(), done)) {
            let (_, done) = error.0;
            done(None);
        }
    }
}

async fn fetch(network: &NetworkClient, url: &str) -> Option<Vec<u8>> {
    match network.get(url).await {
        Ok(result) if result.is_success() => Some(result.get_data().to_vec()),
        Ok(result) => {
            tracing::warn!(%url, error = %result.format_error(), "could not load an image");
            None
        }
        Err(error) => {
            tracing::warn!(%url, %error, "could not load an image");
            None
        }
    }
}

/// Starts the address of an image below `resources/`, as Qt writes one.
const BUNDLED: &str = ":/";

/// The image at `url`: a bundled one, or from the cache or else from the network.
async fn load(network: &NetworkClient, cache: Option<ImageCache>, url: String) -> Option<Vec<u8>> {
    if let Some(path) = url.strip_prefix(BUNDLED) {
        return Icons.load(path).ok().flatten().map(Cow::into_owned);
    }
    let Some(cache) = cache else {
        return fetch(network, &url).await;
    };
    let (reader, wanted) = (cache.clone(), url.clone());
    let cached = tokio::task::spawn_blocking(move || reader.read(&wanted)).await;
    if let Ok(Some(data)) = cached {
        return Some(data);
    }
    let data = fetch(network, &url).await?;
    let written = tokio::task::spawn_blocking(move || {
        if let Err(error) = cache.write(&url, &data) {
            tracing::warn!(%error, "could not cache an image");
        }
        data
    });
    written.await.ok()
}

/// The cache the image thread uses, for a change of `/cache/path`.
static CACHE: OnceLock<ImageCache> = OnceLock::new();

/// Keeps the images asked for from now on in `directory`.
pub(crate) fn set_cache_directory(directory: PathBuf) {
    if let Some(cache) = CACHE.get() {
        cache.set_directory(directory);
    }
}

/// Starts the image thread and installs the image runtime. Call once, before any image is used.
///
/// `dirty` is set whenever layouts have to be redone because an image arrived. Without a
/// `cache_directory`, nothing is kept on disk.
pub(crate) fn start(
    dirty: Arc<AtomicBool>,
    cache_directory: Option<PathBuf>,
) -> Arc<AnimationClock> {
    let (requests, mut received) = unbounded_channel::<(String, Done)>();
    let cache = cache_directory.map(ImageCache::new);
    if let Some(cache) = &cache {
        // fails if started before, and then the first one stays
        let _ = CACHE.set(cache.clone());
    }
    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                tracing::error!(%error, "could not start loading images");
                return;
            }
        };
        runtime.block_on(async move {
            let network = match NetworkClient::new() {
                Ok(network) => network,
                Err(error) => {
                    tracing::error!(%error, "could not set up HTTP for images");
                    return;
                }
            };
            let slots = Arc::new(Semaphore::new(PARALLEL_LOADS));
            if let Some(cache) = cache.clone() {
                tokio::spawn(async move {
                    tokio::time::sleep(CLEANUP_DELAY).await;
                    let removed =
                        tokio::task::spawn_blocking(move || cache.remove_old(SystemTime::now()));
                    if let Err(error) = removed.await {
                        tracing::warn!(%error, "could not clean up the image cache");
                    }
                });
            }
            // Several images can want one address at once: the first fetches it, the rest
            // then find it in the cache.
            let mut fetching: HashMap<String, Arc<tokio::sync::Mutex<()>>> = HashMap::new();
            while let Some((url, done)) = received.recv().await {
                let network = network.clone();
                let slots = slots.clone();
                let cache = cache.clone();
                let turn = fetching.entry(url.clone()).or_default().clone();
                tokio::spawn(async move {
                    let turn = turn.lock_owned().await;
                    // The semaphore is never closed.
                    let _slot = slots.acquire_owned().await;
                    let data = load(&network, cache, url).await;
                    drop(turn);
                    // `done` decodes, which must not hold up the other downloads.
                    if let Err(error) = tokio::task::spawn_blocking(move || done(data)).await {
                        tracing::warn!(%error, "decoding an image failed");
                    }
                });
            }
        });
    });
    let clock = Arc::new(AnimationClock::new());
    let images = ImageRuntime::new(
        Arc::new(Loader { requests }),
        clock.clone(),
        Arc::new(move || dirty.store(true, Ordering::Relaxed)),
    );
    images.set_text_renderer(Some(Arc::new(OverlayText::new())));
    install_runtime(Arc::new(images));
    clock
}

fn image(source: &EmoteImage, animation_start_position: Option<u64>) -> ImagePtr {
    match source {
        EmoteImage::Autoscaled { url, size } => {
            Image::from_autoscaled_url(&Url::from(url.as_str()), *size)
        }
        EmoteImage::Whole { url, scale, size } => {
            let expected =
                (!size.is_empty()).then(|| (size.w.unsigned_abs(), size.h.unsigned_abs()));
            Image::from_url(&Url::from(url.as_str()), *scale, expected)
        }
        EmoteImage::SpriteSheet { url, spec } => Image::from_sprite_sheet_with_start(
            &Url::from(url.as_str()),
            spec,
            animation_start_position,
        ),
    }
}

fn emote(
    name: &str,
    tooltip: &str,
    source: &EmoteImage,
    animation_start_position: Option<u64>,
) -> EmotePtr<ImageSet> {
    let mut emote = Emote::new(
        name,
        ImageSet::from_image(image(source, animation_start_position)),
    );
    emote.tooltip = Tooltip::from(tooltip);
    Arc::new(emote)
}

/// An emote of Kick's (`KickEmotes::emoteForID`).
pub(crate) fn kick_emote(id: &str, name: &str) -> EmotePtr<ImageSet> {
    let source = EmoteImage::Autoscaled {
        url: format!("https://files.kick.com/emotes/{id}/fullsize"),
        size: 28,
    };
    emote(name, &format!("{name}\nKick Emote"), &source, None)
}

/// A badge of Kick's, drawn at the height of the others.
pub(crate) fn kick_badge(url: &str, title: &str) -> EmotePtr<ImageSet> {
    let source = EmoteImage::Autoscaled {
        url: url.to_owned(),
        size: 18,
    };
    emote(title, title, &source, None)
}

/// A badge of Kick's that the application carries.
pub(crate) fn kick_site_badge(file: &str, title: &str) -> EmotePtr<ImageSet> {
    let of = |side: u16, scale| {
        let url = format!("{BUNDLED}kick/badges/{file}-{side}.webp");
        let size = (u32::from(side), u32::from(side));
        Image::from_url(&Url::from(url.as_str()), scale, Some(size))
    };
    let images = ImageSet::new(of(18, 1.0), of(36, 0.5), Image::empty());
    let mut emote = Emote::new(title, images);
    emote.tooltip = Tooltip::from(title);
    Arc::new(emote)
}

/// Makes the real images of the DGG builders.
pub(crate) struct Factory {
    /// `None` leaves emoji as text.
    emojis: Option<Emojis>,
}

impl Factory {
    /// With the emoji images of the set called `emoji_set`.
    pub(crate) fn new(emoji_set: &str) -> Self {
        let emojis = Emojis::embedded()
            .map(|mut emojis| {
                emojis.set_emoji_set(emoji_set);
                emojis
            })
            .map_err(|error| tracing::warn!(%error, "could not load the emoji"))
            .ok();
        Self { emojis }
    }
}

impl EmoteFactory<ImageSet> for Factory {
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<ImageSet> {
        emote(
            &asset.name,
            &asset.tooltip,
            &asset.image,
            asset.animation_start_position,
        )
    }

    fn animation_clock_position(&self) -> Option<u64> {
        runtime().map(|runtime| runtime.clock.position())
    }

    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<ImageSet> {
        emote(&asset.name, &asset.tooltip, &asset.image, None)
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ImageSet>> {
        let Some(emojis) = &self.emojis else {
            return vec![WordPart::Text(text)];
        };
        emojis
            .parse(text)
            .into_iter()
            .map(|part| match part {
                EmojiPart::Emote(emote) => WordPart::Emoji(emote),
                EmojiPart::Text(text) => WordPart::Text(text),
            })
            .collect()
    }
}

impl ImageFactory<ImagePtr> for Factory {
    fn image(&self, line: &LineImage) -> ImagePtr {
        match line {
            LineImage::Whole { url } => Image::from_url(&Url::from(url.as_str()), 1.0, None),
            LineImage::SpriteSheet { url, spec } => {
                Image::from_sprite_sheet(&Url::from(url.as_str()), spec)
            }
            LineImage::Board { rows } => board_picture(rows)
                .and_then(|picture| Bitmap::new(picture.width, picture.height, picture.rgba))
                .map_or_else(Image::empty, |bitmap| {
                    Image::from_bitmap(Arc::new(bitmap), 1.0 / f64::from(BOARD_SCALE))
                }),
            LineImage::Spacer { width } => {
                let width = u32::from(*width).max(1);
                Bitmap::new(width, 1, vec![0; width as usize * 4])
                    .map_or_else(Image::empty, |bitmap| {
                        Image::from_bitmap(Arc::new(bitmap), 1.0)
                    })
            }
        }
    }
}
