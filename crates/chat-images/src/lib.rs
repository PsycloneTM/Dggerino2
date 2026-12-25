// SPDX-License-Identifier: MIT
//! Image decode (PNG/JPEG/GIF/WebP/APNG), ImageSet, shared animation clock, emoji set.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md.
//!
//! Implemented: the APNG decoder ([`apng`]), the pixel buffer ([`bitmap`]), still and animated
//! decoding ([`decode`]), frame playback ([`frames`]), the shared clock ([`clock`]), lazily
//! loaded shared images with expiry ([`image`]), [`image_set`], the application hooks
//! ([`runtime`]) and the emoji set ([`emoji`]).
//!
//! Sprite sheets: the slicing and drawing functions are in [`sprite`], including overlays (text
//! through an [`OverlayTextRenderer`]), image layers and the radial mask. [`load_pixmap`] is
//! `util/LoadPixmap`. AVIF decodes with the `avif` cargo feature (default).

pub mod apng;
pub mod bitmap;
pub mod clock;
pub mod decode;
pub mod emoji;
pub mod frames;
pub mod image;
pub mod image_set;
pub mod load_pixmap;
pub mod runtime;
pub mod sprite;

pub use apng::{ApngAnimation, ApngError, ApngFrame, DEFAULT_MAX_BYTES, decode_apng, is_apng};
pub use bitmap::{Bitmap, limited_autoscale_size};
pub use clock::{AnimationClock, FRAME_LENGTH_MS};
pub use decode::{DecodeError, DecodeOptions, DecodedImage, Frame, MAX_BYTES_RAM, decode_image};
pub use emoji::{EmojiData, EmojiError, EmojiPart, EmojiStyle, EmojiStyles, Emojis};
pub use frames::Frames;
pub use image::{
    IMAGE_POOL_CLEANUP_INTERVAL, IMAGE_POOL_IMAGE_LIFETIME, Image, ImagePtr, MarginsF,
    advance_animations, free_all_images, free_old_images,
};
pub use image_set::ImageSet;
pub use load_pixmap::load_bitmap_from_url;
pub use runtime::{ImageLoader, ImageRuntime, install_runtime, runtime, uninstall_runtime};
pub use sprite::{
    OverlayFont, OverlayTextRenderer, SpriteFrame, TextCanvas, TextMetrics, apply_sprite_filters,
    apply_sprite_pose, compose_image_layers_bitmap, pad_sprite_frame, slice_sprite_sheet,
    slice_sprite_sheet_with,
};
