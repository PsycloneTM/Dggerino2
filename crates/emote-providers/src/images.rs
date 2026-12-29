// SPDX-License-Identifier: MIT
//! Makes emotes with the application's images.

use std::sync::Arc;

use chat_model::emote::{Emote, EmoteIdCache, EmotePtr, cached_or_make_emote_by_id};
use chat_model::image_url::ImageUrl;
use serde_json::Value;

/// Makes an image set of the images for 1x, 2x and 4x.
pub type MakeImages<Set> = Arc<dyn Fn([ImageUrl; 3]) -> Set + Send + Sync>;

/// Makes the emotes of one provider. Channels share those that are the same.
pub(crate) struct Maker<Set> {
    pub(crate) make_images: MakeImages<Set>,
    cache: EmoteIdCache<Set>,
}

impl<Set: PartialEq> Maker<Set> {
    pub(crate) fn new(make_images: MakeImages<Set>) -> Self {
        Self {
            make_images,
            cache: EmoteIdCache::default(),
        }
    }

    pub(crate) fn images(&self, images: [ImageUrl; 3]) -> Set {
        (self.make_images)(images)
    }

    /// The emote that another channel uses already if it is the same, else this one.
    pub(crate) fn shared(&self, emote: Emote<Set>, id: &str) -> EmotePtr<Set> {
        cached_or_make_emote_by_id(emote, &self.cache, &id.into())
    }
}

/// The text of a JSON value, or an empty one.
pub(crate) fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// The entries of a JSON array, or none.
pub(crate) fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// A JSON number that fits in 32 bits, or 0.
pub(crate) fn int(value: &Value) -> i64 {
    let value = value.as_i64().unwrap_or_default();
    i32::try_from(value).map_or(0, i64::from)
}

/// A width or height.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn length(value: &Value, default: u32) -> u32 {
    value.as_f64().map_or(default, |value| value as u32)
}
