// SPDX-License-Identifier: MIT
//! The pixel buffer type shared by the decoders, frames and images.
//!
//! Replaces the `QPixmap`/`QImage` pair of the C++ client. A [`Bitmap`] is always `width * height`
//! pixels of **premultiplied** RGBA8 in R, G, B, A byte order, which is what the APNG decoder
//! already produces and what Qt's `ARGB32_Premultiplied` means. It holds no UI toolkit types, so a
//! renderer can upload the bytes however it likes.

use image::imageops::FilterType;

/// A premultiplied RGBA8 pixel buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Bitmap {
    /// Wraps `data`. Returns `None` if the buffer is not exactly `width * height * 4` bytes.
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let expected = u64::from(width) * u64::from(height) * 4;
        (data.len() as u64 == expected).then_some(Self {
            width,
            height,
            data,
        })
    }

    /// Width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// `(width, height)`.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The premultiplied RGBA bytes, row after row, without padding.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Bytes of RAM the pixels take (what C++ `memoryUsage` counts).
    pub fn byte_len(&self) -> u64 {
        self.data.len() as u64
    }

    /// Whether the bitmap has no pixels.
    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// A smoothly scaled copy, ignoring the aspect ratio (`Qt::IgnoreAspectRatio`,
    /// `Qt::SmoothTransformation`). Premultiplied data scales correctly channel by channel.
    pub fn scaled(&self, width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        if (width, height) == self.size() {
            return Some(self.clone());
        }
        let source = image::RgbaImage::from_raw(self.width, self.height, self.data.clone())?;
        let out = image::imageops::resize(&source, width, height, FilterType::Triangle);
        Self::new(width, height, out.into_raw())
    }
}

/// The size an image is limited to when it has an autoscale of `auto_scale` (C++
/// `limitedAutoScaleSize`): at most twice the autoscale in its larger direction. Returns the new
/// size and whether it differs from the original.
///
/// "2x ought to be enough for everyone." Like `Qt::KeepAspectRatioByExpanding`, the result covers
/// an `m x m` box with `m = auto_scale * 2`.
pub fn limited_autoscale_size(original: (u32, u32), auto_scale: Option<u16>) -> ((u32, u32), bool) {
    let Some(auto_scale) = auto_scale else {
        return (original, false);
    };
    let max_autoscale = u32::from(auto_scale) * 2;
    let (w, h) = original;
    if w.max(h).max(1) <= max_autoscale {
        return (original, false);
    }
    if w == 0 || h == 0 {
        return (original, false);
    }
    // expand: the smaller side becomes `max_autoscale`
    let scale = f64::max(
        f64::from(max_autoscale) / f64::from(w),
        f64::from(max_autoscale) / f64::from(h),
    );
    let nw = ((f64::from(w) * scale).round() as u32).max(1);
    let nh = ((f64::from(h) * scale).round() as u32).max(1);
    ((nw, nh), true)
}
