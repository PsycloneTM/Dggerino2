// SPDX-License-Identifier: MIT
//! `DggEmoteStyle`: the result of evaluating `emotes.css` for one emote in one context.

use crate::sprite::{Margins, Point, Size, SpriteSheetSpec};

/// The result of evaluating `emotes.css` for one emote in one context.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DggEmoteStyle {
    /// False if the stylesheet doesn't know the emote or doesn't give it a size. Nothing else in
    /// here means anything then, and the image should be shown as it is.
    pub valid: bool,
    /// The size the emote is drawn at (CSS `width` and `height`). This is *not* the size of the
    /// image: for a sprite sheet it's one frame.
    pub frame_size: Size,
    /// Which parts of the image are shown, in which order, and how they are coloured.
    pub sprite: SpriteSheetSpec,
    /// How far the frames of a sprite animation reach beyond the emote's box. Only set by
    /// `compute_style()`; `resolve()` turns it into a canvas of the sprite where that can be drawn.
    pub sheet_overhang: Margins,
    /// `background-size` in pixels, or empty if the stylesheet sets none.
    pub background_size: Size,
    /// Things in the stylesheet that apply to this emote but that are not reproduced.
    pub notes: Vec<String>,
}

impl DggEmoteStyle {
    /// True if a single-frame emote is just its whole image scaled by `background-size`.
    #[must_use]
    pub fn is_scaled_whole_image(&self) -> bool {
        self.valid
            && !self.background_size.is_empty()
            && !self.sprite.has_poses()
            && self.sprite.offsets.len() == 1
            && self.sprite.offsets[0] == Point::new(0, 0)
            && self.sprite.filters.is_empty()
            && !self.sprite.has_overlays()
            && self.sprite.canvas_size.is_empty()
    }

    /// Whether the emote is animated.
    #[must_use]
    pub fn animated(&self) -> bool {
        self.sprite.animated()
    }

    /// True if drawing the unmodified image gives the same picture: a single frame at the origin
    /// that is as big as the whole image, and no filters.
    #[must_use]
    pub fn is_whole_image(&self, sheet_size: Size) -> bool {
        self.valid
            && !sheet_size.is_empty()
            && !self.sprite.has_poses()
            && self.sprite.offsets.len() == 1
            && self.sprite.offsets[0] == Point::new(0, 0)
            && self.frame_size == sheet_size
            && self.sprite.filters.is_empty()
            && !self.sprite.has_image_layers()
            && !self.sprite.has_overlays()
            && self.sprite.canvas_size.is_empty()
    }

    /// Equal for styles that draw the same thing.
    #[must_use]
    pub fn cache_key(&self) -> String {
        if !self.valid {
            return "plain".to_owned();
        }
        format!(
            "{}|bg{}x{}",
            self.sprite.cache_key(),
            self.background_size.w,
            self.background_size.h
        )
    }
}
