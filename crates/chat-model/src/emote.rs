// SPDX-License-Identifier: MIT
//! Emote data and caches (port of `messages/Emote`).
//!
//! `ImageSet` is owned by `chat-images`, which `chat-model` must not depend on (plan section
//! 4.2), so [`Emote`] is generic over its image set `I`. Downstream crates use
//! `Emote<chat_images::ImageSet>`. JSON export (`Emote::toJson`) is left to the serde decision
//! (ADR-003) and is not ported yet.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use chat_util::aliases::{EmoteAuthor, EmoteId, EmoteName, Tooltip, Url};

/// A single emote.
#[derive(Debug, Clone)]
pub struct Emote<I> {
    /// Name used to type the emote.
    pub name: EmoteName,
    /// Images at each scale.
    pub images: I,
    /// Tooltip text.
    pub tooltip: Tooltip,
    /// Page describing the emote.
    pub home_page: Url,
    /// Whether the emote overlays the previous one.
    pub zero_width: bool,
    /// Provider id.
    pub id: EmoteId,
    /// Creator.
    pub author: EmoteAuthor,
    /// If aliased, the original (base) name.
    pub base_name: Option<EmoteName>,
    /// Search tags.
    pub tags: Vec<String>,
}

impl<I: Default> Emote<I> {
    /// An emote with the given name and images and everything else empty.
    pub fn new(name: impl Into<EmoteName>, images: I) -> Self {
        Self {
            name: name.into(),
            images,
            tooltip: Tooltip::default(),
            home_page: Url::default(),
            zero_width: false,
            id: EmoteId::default(),
            author: EmoteAuthor::default(),
            base_name: None,
            tags: Vec::new(),
        }
    }
}

impl<I> Emote<I> {
    /// The text copied when the emote is copied (`getCopyString`).
    pub fn copy_string(&self) -> &str {
        self.name.as_str()
    }
}

/// Like the C++ `operator==`: only home page, name, tooltip and images are compared.
impl<I: PartialEq> PartialEq for Emote<I> {
    fn eq(&self, other: &Self) -> bool {
        self.home_page == other.home_page
            && self.name == other.name
            && self.tooltip == other.tooltip
            && self.images == other.images
    }
}

/// Shared immutable emote (`EmotePtr`).
pub type EmotePtr<I> = Arc<Emote<I>>;

/// Emotes keyed by name. Lookups by `&str` work without allocating.
#[derive(Debug, Clone)]
pub struct EmoteMap<I>(pub HashMap<EmoteName, EmotePtr<I>>);

impl<I> Default for EmoteMap<I> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<I> EmoteMap<I> {
    /// Finds an emote by id, using `name_hint` (may be empty) as a fast path.
    ///
    /// 1. Look up `name_hint` and accept it if the ids match.
    /// 2. Otherwise scan the whole map for the id.
    pub fn find_emote(
        &self,
        name_hint: &str,
        emote_id: &str,
    ) -> Option<(&EmoteName, &EmotePtr<I>)> {
        if !name_hint.is_empty()
            && let Some((name, emote)) = self.0.get_key_value(name_hint)
            && emote.id.as_str() == emote_id
        {
            return Some((name, emote));
        }
        self.0
            .iter()
            .find(|(_, emote)| emote.id.as_str() == emote_id)
    }
}

/// Returns the cached emote of the same name if it is equal, else a new shared emote.
pub fn cached_or_make_emote<I: PartialEq>(emote: Emote<I>, cache: &EmoteMap<I>) -> EmotePtr<I> {
    match cache.0.get(emote.name.as_str()) {
        Some(existing) if **existing == emote => Arc::clone(existing),
        _ => Arc::new(emote),
    }
}

/// Weak cache keyed by emote id, shared between threads.
pub type EmoteIdCache<I> = Mutex<HashMap<EmoteId, Weak<Emote<I>>>>;

/// Returns the live emote cached under `id` if it is equal, else stores and returns a new one.
pub fn cached_or_make_emote_by_id<I: PartialEq>(
    emote: Emote<I>,
    cache: &EmoteIdCache<I>,
    id: &EmoteId,
) -> EmotePtr<I> {
    // A poisoned lock only means another thread panicked; the map itself is still valid.
    let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(shared) = guard.get(id).and_then(Weak::upgrade)
        && *shared == emote
    {
        return shared;
    }
    let shared = Arc::new(emote);
    guard.insert(id.clone(), Arc::downgrade(&shared));
    shared
}
