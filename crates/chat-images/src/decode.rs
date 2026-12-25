// SPDX-License-Identifier: MIT
//! Still and animated image decoding (C++ `Image::actuallyLoad` and `detail::readFrames`).
//!
//! PNG, JPEG, GIF and WebP go through the `image` crate; APNG goes through [`crate::apng`]
//! (the `png` crate itself does not composite APNG frames the way the C++ client does). Every
//! decoded frame is a full-canvas premultiplied [`Bitmap`]. The loop count of an animation is
//! ignored on purpose: the caller loops.
//!
//! Still and animated AVIF are decoded by [`avif`] when the `avif` cargo feature is on (the
//! default). Without the feature an AVIF file is unreadable, like the C++ client built without its AVIF
//! plugin.

#[cfg(feature = "avif")]
mod avif;

use std::io::Cursor;
use std::sync::Arc;

use image::{AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, Limits};

use crate::apng::{decode_apng, is_apng, premultiply};
use crate::bitmap::{Bitmap, limited_autoscale_size};

/// Maximum amount of RAM one image may use, in bytes (C++ `Image::maxBytesRam`).
pub const MAX_BYTES_RAM: u64 = 20 * 1024 * 1024;

/// Largest width or height we agree to decode, before any allocation happens.
const MAX_DIMENSION: u32 = 16384;

/// Animations whose handler can't count frames are read until this many (C++ 512).
const MAX_UNCOUNTED_FRAMES: usize = 512;

/// One frame of an image: a bitmap and how long it is shown.
#[derive(Debug, Clone)]
pub struct Frame {
    /// The whole canvas.
    pub bitmap: Arc<Bitmap>,
    /// Display time in milliseconds (never below 20).
    pub duration_ms: u32,
}

/// A decoded image, still or animated.
#[derive(Debug, Clone)]
pub struct DecodedImage {
    /// The size of the file's canvas before any rescaling.
    pub native_size: (u32, u32),
    /// At least one frame. Frames are rescaled when the autoscale limit applied.
    pub frames: Vec<Frame>,
}

/// Why an image could not be decoded. The C++ client marks the image empty for all of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecodeError {
    /// The data is not an image we can read.
    Unreadable,
    /// The image has no pixels, or its canvas is absurdly large.
    BadSize,
    /// The decoded image would need more than the allowed RAM.
    TooLarge,
    /// The image is readable but no frame could be decoded.
    NoFrames,
}

impl std::fmt::Display for DecodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "image can't be read",
            Self::BadSize => "image size out of range",
            Self::TooLarge => "image too large in RAM",
            Self::NoFrames => "image has no readable frame",
        })
    }
}

impl std::error::Error for DecodeError {}

/// How to decode.
#[derive(Debug, Clone, Copy)]
pub struct DecodeOptions {
    /// If set, the image is limited to twice this size (see [`limited_autoscale_size`]).
    pub auto_scale: Option<u16>,
    /// RAM budget for all frames, in bytes.
    pub max_bytes: u64,
}

impl Default for DecodeOptions {
    fn default() -> Self {
        Self {
            auto_scale: None,
            max_bytes: MAX_BYTES_RAM,
        }
    }
}

/// Browsers show frames that ask for 10 ms or less for 100 ms; nothing is shorter than 20 ms.
pub fn normalize_duration_ms(duration_ms: u32) -> u32 {
    let duration = if duration_ms <= 10 { 100 } else { duration_ms };
    duration.max(20)
}

/// Decodes `data`, a PNG/APNG/JPEG/GIF/WebP/AVIF file.
pub fn decode_image(data: &[u8], options: DecodeOptions) -> Result<DecodedImage, DecodeError> {
    // Qt's PNG handler only returns the default image of an APNG, so decode those ourselves and
    // treat the result like any other animated image. An APNG that can't be decoded, or that has
    // a single frame, falls back to the still image.
    let apng = if is_apng(data) {
        match decode_apng(data, options.max_bytes) {
            Ok(animation) if animation.frames.len() >= 2 => Some(animation),
            Ok(_) => None,
            Err(error) => {
                tracing::warn!(%error, "APNG could not be decoded, showing the still image");
                None
            }
        }
    } else {
        None
    };

    if let Some(animation) = apng {
        let native = (animation.width, animation.height);
        let (target, rescale) = limited_autoscale_size(native, options.auto_scale);
        check_ram(target, animation.frames.len(), options.max_bytes)?;
        let mut frames = Vec::with_capacity(animation.frames.len());
        for frame in animation.frames {
            let bitmap = Bitmap::new(native.0, native.1, frame.rgba_premultiplied)
                .ok_or(DecodeError::NoFrames)?;
            let bitmap = if rescale {
                bitmap
                    .scaled(target.0, target.1)
                    .ok_or(DecodeError::BadSize)?
            } else {
                bitmap
            };
            frames.push(Frame {
                bitmap: Arc::new(bitmap),
                duration_ms: frame.duration_ms,
            });
        }
        return Ok(DecodedImage {
            native_size: native,
            frames,
        });
    }

    #[cfg(feature = "avif")]
    if avif::is_avif(data) {
        return avif::decode_avif(data, options);
    }

    decode_with_image_crate(data, options)
}

fn check_ram(size: (u32, u32), frame_count: usize, max_bytes: u64) -> Result<(), DecodeError> {
    // use floats, like C++ uses "double", so nothing overflows
    let estimate = f64::from(size.0) * f64::from(size.1) * frame_count.max(1) as f64 * 4.0;
    if estimate > max_bytes as f64 {
        Err(DecodeError::TooLarge)
    } else {
        Ok(())
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits
}

/// Collects frames while enforcing the RAM budget (C++ `readFrames`).
struct FrameSink {
    rescale: Option<(u32, u32)>,
    max_bytes: u64,
    decoded_bytes: u64,
    frames: Vec<Frame>,
}

impl FrameSink {
    /// Adds a frame of straight (non-premultiplied) RGBA. Returns `false` once reading should
    /// stop because the memory limit was reached.
    fn push(&mut self, rgba: image::RgbaImage, delay_ms: u32) -> bool {
        let (width, height) = rgba.dimensions();
        let mut data = rgba.into_raw();
        for px in data.as_chunks_mut::<4>().0 {
            premultiply(px);
        }
        let Some(mut bitmap) = Bitmap::new(width, height, data) else {
            return true;
        };
        if let Some((w, h)) = self.rescale {
            let Some(scaled) = bitmap.scaled(w, h) else {
                return true;
            };
            bitmap = scaled;
        }
        let frame_bytes = bitmap.byte_len();
        if self.decoded_bytes + frame_bytes > self.max_bytes && !self.frames.is_empty() {
            tracing::debug!(
                frames = self.frames.len(),
                "stopped decoding at the image memory limit"
            );
            return false;
        }
        self.decoded_bytes += frame_bytes;
        self.frames.push(Frame {
            bitmap: Arc::new(bitmap),
            duration_ms: normalize_duration_ms(delay_ms),
        });
        true
    }
}

fn delay_to_ms(delay: image::Delay) -> u32 {
    let (num, den) = delay.numer_denom_ms();
    if den == 0 {
        return 0;
    }
    (u64::from(num) / u64::from(den)).min(u64::from(u32::MAX)) as u32
}

fn decode_with_image_crate(
    data: &[u8],
    options: DecodeOptions,
) -> Result<DecodedImage, DecodeError> {
    let format = image::guess_format(data).map_err(|_| DecodeError::Unreadable)?;

    // Peek at the size first, so an oversized image is refused before anything is decoded.
    let native = probe_size(data, format)?;
    if native.0 == 0 || native.1 == 0 || native.0 > MAX_DIMENSION || native.1 > MAX_DIMENSION {
        return Err(DecodeError::BadSize);
    }
    let (target, needs_limit) = limited_autoscale_size(native, options.auto_scale);
    check_ram(target, 1, options.max_bytes)?;

    let mut sink = FrameSink {
        rescale: needs_limit.then_some(target),
        max_bytes: options.max_bytes,
        decoded_bytes: 0,
        frames: Vec::new(),
    };

    match format {
        ImageFormat::Gif => {
            let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(data))
                .map_err(|_| DecodeError::Unreadable)?;
            decoder
                .set_limits(limits())
                .map_err(|_| DecodeError::BadSize)?;
            read_animation(decoder.into_frames(), &mut sink);
        }
        ImageFormat::WebP => {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(data))
                .map_err(|_| DecodeError::Unreadable)?;
            decoder
                .set_limits(limits())
                .map_err(|_| DecodeError::BadSize)?;
            if decoder.has_animation() {
                read_animation(decoder.into_frames(), &mut sink);
            } else {
                read_still(decoder, &mut sink)?;
            }
        }
        _ => {
            let mut reader = image::ImageReader::new(Cursor::new(data));
            reader.set_format(format);
            let mut decoder = reader.into_decoder().map_err(|_| DecodeError::Unreadable)?;
            decoder
                .set_limits(limits())
                .map_err(|_| DecodeError::BadSize)?;
            read_still(decoder, &mut sink)?;
        }
    }

    if sink.frames.is_empty() {
        return Err(DecodeError::NoFrames);
    }
    Ok(DecodedImage {
        native_size: native,
        frames: sink.frames,
    })
}

fn read_animation(frames: image::Frames<'_>, sink: &mut FrameSink) {
    for (index, frame) in frames.enumerate() {
        if index >= MAX_UNCOUNTED_FRAMES {
            break;
        }
        // A broken frame ends the animation but keeps what was read, like `reader.read()`.
        let Ok(frame) = frame else { break };
        let delay = delay_to_ms(frame.delay());
        if !sink.push(frame.into_buffer(), delay) {
            break;
        }
    }
}

fn read_still(decoder: impl ImageDecoder, sink: &mut FrameSink) -> Result<(), DecodeError> {
    let image = DynamicImage::from_decoder(decoder).map_err(|_| DecodeError::Unreadable)?;
    sink.push(image.into_rgba8(), 0);
    Ok(())
}

fn probe_size(data: &[u8], format: ImageFormat) -> Result<(u32, u32), DecodeError> {
    let mut reader = image::ImageReader::new(Cursor::new(data));
    reader.set_format(format);
    reader
        .into_dimensions()
        .map_err(|_| DecodeError::Unreadable)
}
