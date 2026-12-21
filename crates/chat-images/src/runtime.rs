// SPDX-License-Identifier: MIT
//! What `Image` needs from the application, behind traits so the crate stays headless.
//!
//! The C++ client reaches for singletons (the network stack, the GIF timer, the window manager,
//! the settings). Here the application installs one [`ImageRuntime`] at start-up with
//! [`install_runtime`]; until then images stay unloaded.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError, RwLock};

use chat_util::aliases::Url;

use crate::clock::AnimationClock;
use crate::sprite::OverlayTextRenderer;

/// Fetches the bytes behind an image URL.
pub trait ImageLoader: Send + Sync {
    /// Starts fetching `url` and calls `done` with the bytes, or `None` if the fetch failed.
    ///
    /// `done` may be called on any thread and does the decoding, so call it on a worker thread,
    /// never on the UI thread. URLs that start with `:/` are built-in resources, not network
    /// addresses (the C++ client reads them from the Qt resource system on a thread pool).
    fn load(&self, url: &Url, done: Box<dyn FnOnce(Option<Vec<u8>>) + Send>);
}

/// Everything the image code takes from the application.
pub struct ImageRuntime {
    /// Where image bytes come from.
    pub loader: Arc<dyn ImageLoader>,
    /// The shared animation clock.
    pub clock: Arc<AnimationClock>,
    /// Called when an image finished loading and message layouts have to be redone (C++
    /// `forceLayoutChannelViews`). It can be called many times in a row, so the callback should
    /// coalesce them, like the C++ one does with one queued invalidation per event-loop turn.
    pub on_layout_invalidated: Arc<dyn Fn() + Send + Sync>,
    emote_scale_bits: AtomicU32,
    text_renderer: RwLock<Option<Arc<dyn OverlayTextRenderer>>>,
}

impl ImageRuntime {
    /// A runtime with an emote scale of 1.
    pub fn new(
        loader: Arc<dyn ImageLoader>,
        clock: Arc<AnimationClock>,
        on_layout_invalidated: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            loader,
            clock,
            on_layout_invalidated,
            emote_scale_bits: AtomicU32::new(1.0f32.to_bits()),
            text_renderer: RwLock::new(None),
        }
    }

    /// Installs the renderer that draws the text of sprite overlays (a `::before` with an emoji
    /// or a line of digits). Without one that text is left out. Images that are already loaded
    /// keep what they were drawn with.
    pub fn set_text_renderer(&self, renderer: Option<Arc<dyn OverlayTextRenderer>>) {
        *self
            .text_renderer
            .write()
            .unwrap_or_else(PoisonError::into_inner) = renderer;
    }

    /// The installed overlay text renderer, if any.
    pub fn text_renderer(&self) -> Option<Arc<dyn OverlayTextRenderer>> {
        self.text_renderer
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The emote scale setting (C++ `getSettings()->emoteScale`).
    pub fn emote_scale(&self) -> f32 {
        f32::from_bits(self.emote_scale_bits.load(Ordering::Relaxed))
    }

    /// Changes the emote scale setting.
    pub fn set_emote_scale(&self, scale: f32) {
        self.emote_scale_bits
            .store(scale.to_bits(), Ordering::Relaxed);
    }
}

static RUNTIME: RwLock<Option<Arc<ImageRuntime>>> = RwLock::new(None);

/// Installs the runtime, replacing any earlier one.
pub fn install_runtime(runtime: Arc<ImageRuntime>) {
    *RUNTIME.write().unwrap_or_else(PoisonError::into_inner) = Some(runtime);
}

/// Removes the runtime (at shutdown; loading does nothing afterwards).
pub fn uninstall_runtime() {
    *RUNTIME.write().unwrap_or_else(PoisonError::into_inner) = None;
}

/// The installed runtime, if any.
pub fn runtime() -> Option<Arc<ImageRuntime>> {
    RUNTIME
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// The emote scale setting, or 1 without a runtime.
pub(crate) fn emote_scale() -> f32 {
    runtime().map_or(1.0, |runtime| runtime.emote_scale())
}
