// SPDX-License-Identifier: MIT
//! Emote and badge images for the live chat: fetches them, and turns the DGG assets into
//! `chat-images` images.

use std::{
    borrow::Cow,
    collections::HashMap,
    num::NonZero,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock, PoisonError,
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
use chat_net::types::NetworkError;
use chat_net::{NetworkClient, NetworkRequestType, NetworkResult};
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
use tokio::{
    sync::{
        Semaphore,
        mpsc::{UnboundedSender, unbounded_channel},
    },
    task::JoinError,
};

use crate::{icons::Icons, image_cache::ImageCache, overlay_text::OverlayText};

/// Starts the address of an image below `resources/`, as Qt writes one.
const BUNDLED: &str = ":/";

/// Images fetched from one server at the same time.
const PARALLEL_LOADS: usize = 16;

/// A server that doesn't answer must not keep its place for ever.
const TIMEOUT_MS: u64 = 30_000;

const RETRY_DELAYS: [Duration; 2] = [Duration::from_millis(200), Duration::from_secs(2)];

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

/// Threads that read and decode images. C++ uses as many as the computer has cores; half of them
/// keep it usable while an emote menu with hundreds of emotes opens.
fn worker_count() -> usize {
    let cores = std::thread::available_parallelism().map_or(1, NonZero::get);
    (cores / 2).max(1)
}

/// Downloads images. Each server has its own room, so that a slow one holds up only its own images.
struct Downloads {
    network: NetworkClient,
    cache: Option<ImageCache>,
    workers: Semaphore,
    servers: Mutex<HashMap<String, Arc<Semaphore>>>,
}

impl Downloads {
    fn new(network: NetworkClient, cache: Option<ImageCache>) -> Self {
        Self {
            network,
            cache,
            workers: Semaphore::new(worker_count()),
            servers: Mutex::default(),
        }
    }

    /// Runs `work` on its own thread, when one of the workers is free.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, JoinError> {
        // The semaphore is never closed.
        let _worker = self.workers.acquire().await;
        tokio::task::spawn_blocking(work).await
    }

    fn slots(&self, url: &str) -> Arc<Semaphore> {
        let server = url.split('/').nth(2).unwrap_or_default().to_owned();
        let mut servers = self.servers.lock().unwrap_or_else(PoisonError::into_inner);
        let slots = servers.entry(server);
        slots
            .or_insert_with(|| Arc::new(Semaphore::new(PARALLEL_LOADS)))
            .clone()
    }

    async fn request(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        // The semaphore is never closed.
        let _slot = self.slots(url).acquire_owned().await;
        let request = self.network.request(NetworkRequestType::Get, url);
        request.timeout(TIMEOUT_MS).send().await
    }

    /// Asks again if the connection broke, which servers do with one that was idle: an image that
    /// failed isn't asked for again until the next start.
    async fn fetch(&self, url: &str) -> Option<Vec<u8>> {
        let mut answer = self.request(url).await;
        for delay in RETRY_DELAYS {
            let Err(NetworkError::ConnectionError(error)) = &answer else {
                break;
            };
            tracing::debug!(%url, %error, "asking for an image again");
            tokio::time::sleep(delay).await;
            answer = self.request(url).await;
        }
        match answer {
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

    /// The image at `url`: a bundled one, or from the cache or else from the network.
    async fn load(&self, url: String) -> Option<Vec<u8>> {
        if let Some(path) = url.strip_prefix(BUNDLED) {
            return Icons.load(path).ok().flatten().map(Cow::into_owned);
        }
        let Some(cache) = self.cache.clone() else {
            return self.fetch(&url).await;
        };
        let (reader, wanted) = (cache.clone(), url.clone());
        let cached = self.run(move || reader.read(&wanted)).await;
        if let Ok(Some(data)) = cached {
            return Some(data);
        }
        let data = self.fetch(&url).await?;
        let written = self.run(move || {
            if let Err(error) = cache.write(&url, &data) {
                tracing::warn!(%error, "could not cache an image");
            }
            data
        });
        written.await.ok()
    }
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
            let downloads = Arc::new(Downloads::new(network, cache.clone()));
            if let Some(cache) = cache {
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
                let downloads = downloads.clone();
                let turn = fetching.entry(url.clone()).or_default().clone();
                tokio::spawn(async move {
                    let turn = turn.lock_owned().await;
                    let data = downloads.load(url).await;
                    drop(turn);
                    // `done` decodes, which must not hold up the other downloads.
                    if let Err(error) = downloads.run(move || done(data)).await {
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use chat_net::NetworkClient;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    use super::{Downloads, PARALLEL_LOADS, worker_count};

    async fn server() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/image", listener.local_addr().unwrap());
        (listener, url)
    }

    async fn answer(mut stream: TcpStream) {
        let _ = stream.read(&mut [0; 1024]).await.unwrap();
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\nabc";
        stream.write_all(answer).await.unwrap();
    }

    #[tokio::test]
    async fn a_server_that_hangs_holds_up_only_its_own_images() {
        let downloads = Arc::new(Downloads::new(NetworkClient::new().unwrap(), None));
        // takes connections, but never answers
        let (_hanging, slow) = server().await;
        let (listener, fast) = server().await;
        tokio::spawn(async move { answer(listener.accept().await.unwrap().0).await });
        let mut hanging = tokio::task::JoinSet::new();
        for _ in 0..PARALLEL_LOADS {
            let (downloads, slow) = (downloads.clone(), slow.clone());
            hanging.spawn(async move { downloads.load(slow).await });
        }
        let load = async {
            while downloads.slots(&slow).available_permits() > 0 {
                tokio::task::yield_now().await;
            }
            downloads.load(fast).await
        };
        let data = tokio::time::timeout(Duration::from_secs(20), load).await;
        assert_eq!(data.unwrap().as_deref(), Some(&b"abc"[..]));
    }

    #[tokio::test]
    async fn only_a_few_images_are_decoded_at_once() {
        let downloads = Arc::new(Downloads::new(NetworkClient::new().unwrap(), None));
        let running = Arc::new(AtomicUsize::new(0));
        let mut images = tokio::task::JoinSet::new();
        for _ in 0..worker_count() * 4 {
            let (downloads, running) = (downloads.clone(), running.clone());
            images.spawn(async move {
                let decode = move || {
                    let others = running.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(5));
                    running.fetch_sub(1, Ordering::SeqCst);
                    others + 1
                };
                downloads.run(decode).await.unwrap()
            });
        }
        let at_once = images.join_all().await.into_iter().max();
        assert!(at_once.unwrap() <= worker_count());
    }

    #[tokio::test]
    async fn asks_again_after_a_broken_connection() {
        let downloads = Downloads::new(NetworkClient::new().unwrap(), None);
        let (listener, url) = server().await;
        tokio::spawn(async move {
            drop(listener.accept().await.unwrap());
            answer(listener.accept().await.unwrap().0).await;
        });
        assert_eq!(downloads.load(url).await.as_deref(), Some(&b"abc"[..]));
    }
}
