// SPDX-License-Identifier: MIT
//! Built-in APNG decoder (replaces C++ `messages/ApngDecoder.*`).
//!
//! Qt's PNG handler ignores `acTL` and returns only the default image, so the C++ client splits
//! the file into chunks itself, repackages every frame's pixel data as a plain PNG, decodes that,
//! and composites the frames on the canvas as the APNG specification describes (dispose ops
//! none/background/previous, blend ops source/over, sub-frames at an offset). This port keeps the
//! same structure and the same edge-case behaviour, and decodes the repackaged frames with the
//! `png` crate instead of Qt.
//!
//! The loop count of the file is ignored on purpose: the caller loops.

use std::io::Cursor;

/// Default RAM budget for the decoded frames of one animation (C++ `maxBytes`).
pub const DEFAULT_MAX_BYTES: u64 = 256 * 1024 * 1024;

const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

const MAX_CANVAS_DIMENSION: u32 = 8192;
const MAX_FRAMES: usize = 2000;

const DISPOSE_BACKGROUND: u8 = 1;
const DISPOSE_PREVIOUS: u8 = 2;
const BLEND_OVER: u8 = 1;

/// One fully composited frame of an APNG animation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApngFrame {
    /// The whole canvas after this frame was drawn: `width * height * 4` bytes of **premultiplied**
    /// RGBA (the same pixel meaning as Qt's `ARGB32_Premultiplied`, in R, G, B, A byte order).
    pub rgba_premultiplied: Vec<u8>,
    /// How long the frame is shown, in milliseconds (never below 20).
    pub duration_ms: u32,
}

/// A decoded APNG animation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApngAnimation {
    /// Canvas width (the `IHDR` width).
    pub width: u32,
    /// Canvas height (the `IHDR` height).
    pub height: u32,
    /// At least one frame.
    pub frames: Vec<ApngFrame>,
}

/// Why an APNG could not be decoded. The C++ decoder returns "nothing" for all of these.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApngError {
    /// Bad PNG signature, or a chunk runs past the end of the file.
    NotPng,
    /// No usable `IHDR`.
    BadHeader,
    /// The canvas is empty or larger than 8192 pixels in either direction.
    BadCanvasSize,
    /// A malformed `fcTL` or `fdAT` chunk, or more than 2000 frames.
    BadFrameChunk,
    /// No frame carries any pixel data.
    NoFrames,
    /// The decoded frames would need more than the allowed amount of RAM.
    TooLarge,
    /// A frame is empty or reaches outside the canvas.
    BadFrameRect,
    /// A frame's pixel data could not be decoded as a PNG of the declared size.
    BadFrameData,
}

impl std::fmt::Display for ApngError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            Self::NotPng => "not a PNG file or truncated chunk",
            Self::BadHeader => "missing or malformed IHDR",
            Self::BadCanvasSize => "canvas size out of range",
            Self::BadFrameChunk => "malformed frame chunk or too many frames",
            Self::NoFrames => "no frame with pixel data",
            Self::TooLarge => "animation needs too much memory",
            Self::BadFrameRect => "frame outside the canvas",
            Self::BadFrameData => "frame pixel data could not be decoded",
        };
        f.write_str(text)
    }
}

impl std::error::Error for ApngError {}

struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
}

impl Chunk<'_> {
    fn is(&self, name: &[u8; 4]) -> bool {
        &self.kind == name
    }
}

fn be32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?))
}

fn be16(bytes: &[u8]) -> Option<u32> {
    Some(u32::from(u16::from_be_bytes(
        bytes.get(..2)?.try_into().ok()?,
    )))
}

/// Splits the file into chunks. Fails on a bad signature or a chunk that runs past the end of the
/// file (a missing `IEND` is tolerated). Chunk CRCs are not checked, like in C++.
fn split_chunks(data: &[u8]) -> Result<Vec<Chunk<'_>>, ApngError> {
    if data.get(..8) != Some(&PNG_SIGNATURE[..]) {
        return Err(ApngError::NotPng);
    }

    let mut chunks = Vec::new();
    let mut offset = 8usize;
    while offset.saturating_add(12) <= data.len() {
        let rest = data.get(offset..).ok_or(ApngError::NotPng)?;
        let length = be32(rest).ok_or(ApngError::NotPng)? as usize;
        if length
            .checked_add(12)
            .is_none_or(|total| total > rest.len())
        {
            return Err(ApngError::NotPng);
        }
        let kind: [u8; 4] = rest
            .get(4..8)
            .and_then(|k| k.try_into().ok())
            .ok_or(ApngError::NotPng)?;
        let payload = rest.get(8..8 + length).ok_or(ApngError::NotPng)?;
        // Validate the chunk CRC (CRC32 of kind + payload)
        let crc_bytes = rest
            .get(8 + length..8 + length + 4)
            .ok_or(ApngError::NotPng)?;
        let expected_crc = u32::from_be_bytes(crc_bytes.try_into().map_err(|_| ApngError::NotPng)?);
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&kind);
        hasher.update(payload);
        if hasher.finalize() != expected_crc {
            return Err(ApngError::NotPng);
        }
        let is_end = &kind == b"IEND";
        chunks.push(Chunk {
            kind,
            data: payload,
        });
        offset += length + 12;
        if is_end {
            break;
        }
    }

    if chunks.is_empty() {
        Err(ApngError::NotPng)
    } else {
        Ok(chunks)
    }
}

/// Whether `data` is a PNG that carries an animation-control chunk (`acTL`) before its first
/// `IDAT`.
pub fn is_apng(data: &[u8]) -> bool {
    if data.get(..8) != Some(&PNG_SIGNATURE[..]) {
        return false;
    }

    let mut offset = 8usize;
    while offset.saturating_add(12) <= data.len() {
        let Some(rest) = data.get(offset..) else {
            return false;
        };
        let Some(length) = be32(rest).map(|l| l as usize) else {
            return false;
        };
        if length
            .checked_add(12)
            .is_none_or(|total| total > rest.len())
        {
            return false;
        }
        match rest.get(4..8) {
            Some(b"acTL") => return true,
            // acTL has to come before the first IDAT
            Some(b"IDAT" | b"IEND") | None => return false,
            Some(_) => {}
        }
        offset += length + 12;
    }
    false
}

#[derive(Default)]
struct FrameData {
    // fcTL
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    delay_num: u32,
    delay_den: u32,
    dispose: u8,
    blend: u8,
    /// Concatenated `IDAT` / `fdAT` payloads.
    compressed: Vec<u8>,
}

fn append_chunk(out: &mut Vec<u8>, kind: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(kind);
    hasher.update(payload);
    out.extend_from_slice(&hasher.finalize().to_be_bytes());
}

/// Rebuilds one frame as a stand-alone PNG.
fn repackage(ihdr: &[u8], shared: &[&Chunk<'_>], frame: &FrameData) -> Vec<u8> {
    let mut png = Vec::with_capacity(frame.compressed.len() + 128);
    png.extend_from_slice(&PNG_SIGNATURE);

    let mut header = [0u8; 13];
    for (dst, src) in header.iter_mut().zip(ihdr) {
        *dst = *src;
    }
    header[0..4].copy_from_slice(&frame.width.to_be_bytes());
    header[4..8].copy_from_slice(&frame.height.to_be_bytes());
    append_chunk(&mut png, b"IHDR", &header);

    for chunk in shared {
        append_chunk(&mut png, &chunk.kind, chunk.data);
    }
    append_chunk(&mut png, b"IDAT", &frame.compressed);
    append_chunk(&mut png, b"IEND", &[]);
    png
}

/// Decodes a repackaged frame to straight (non-premultiplied) RGBA8.
fn decode_part(png_data: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(png_data));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_limits(png::Limits { bytes: 1 << 30 });
    let mut reader = decoder.read_info().ok()?;

    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.width != width || info.height != height || info.bit_depth != png::BitDepth::Eight {
        return None;
    }

    let pixels = (width as usize).checked_mul(height as usize)?;
    let mut rgba = Vec::with_capacity(pixels.checked_mul(4)?);
    let src = buf.get(..info.buffer_size())?;
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(src.get(..pixels * 4)?),
        png::ColorType::Rgb => {
            for px in src.get(..pixels * 3)?.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for px in src.get(..pixels * 2)?.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in src.get(..pixels)? {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        // `EXPAND` turns palettes into RGB(A), so this cannot happen
        png::ColorType::Indexed => return None,
    }
    Some(rgba)
}

/// `round(x / 255)` for `x` up to 255 * 255, as Qt's `qt_div_255`.
fn div255(x: u32) -> u32 {
    let x = x + 0x80;
    (x + (x >> 8)) >> 8
}

pub(crate) fn premultiply(px: &mut [u8]) {
    if let [r, g, b, a] = px {
        let alpha = u32::from(*a);
        if alpha != 255 {
            *r = div255(u32::from(*r) * alpha) as u8;
            *g = div255(u32::from(*g) * alpha) as u8;
            *b = div255(u32::from(*b) * alpha) as u8;
        }
    }
}

/// Source-over for premultiplied pixels: `dst = src + dst * (255 - src_a) / 255`.
fn blend_over(dst: &mut [u8], src: &[u8]) {
    let inv = 255 - u32::from(src[3]);
    for (d, s) in dst.iter_mut().zip(src) {
        *d = (u32::from(*s) + div255(u32::from(*d) * inv)).min(255) as u8;
    }
}

/// The frame duration in milliseconds, with the same rules as for GIFs (browsers treat <= 10 ms
/// as 100 ms).
fn frame_duration_ms(num: u32, den: u32) -> u32 {
    let mut duration = if den == 0 {
        num.saturating_mul(10)
    } else {
        ((u64::from(num) * 1000) / u64::from(den)).min(u64::from(u32::MAX)) as u32
    };
    if duration <= 10 {
        duration = 100;
    }
    duration.max(20)
}

/// Decodes an APNG without needing a Qt image plugin or `png`'s own animation support.
///
/// Fails if `data` isn't a readable APNG with at least one frame, or if the animation would need
/// more than `max_bytes` of RAM for its frames (see [`DEFAULT_MAX_BYTES`]).
pub fn decode_apng(data: &[u8], max_bytes: u64) -> Result<ApngAnimation, ApngError> {
    let chunks = split_chunks(data)?;

    let mut ihdr: Option<&[u8]> = None;
    // PLTE and tRNS have to be in front of every frame's IDAT
    let mut shared: Vec<&Chunk<'_>> = Vec::new();
    let mut frames: Vec<FrameData> = Vec::new();
    let mut seen_idat = false;
    // Whether the frame being filled takes the IDAT chunks (the default image is only part of the
    // animation if an fcTL precedes it)
    let mut current_takes_idat = false;

    for chunk in &chunks {
        if chunk.is(b"IHDR") {
            if chunk.data.len() != 13 {
                return Err(ApngError::BadHeader);
            }
            ihdr = Some(chunk.data);
        } else if chunk.is(b"PLTE") || chunk.is(b"tRNS") {
            if !seen_idat {
                shared.push(chunk);
            }
        } else if chunk.is(b"fcTL") {
            if chunk.data.len() != 26 || frames.len() >= MAX_FRAMES {
                return Err(ApngError::BadFrameChunk);
            }
            let d = chunk.data;
            let field = |at: usize| d.get(at..).and_then(be32).ok_or(ApngError::BadFrameChunk);
            let field16 = |at: usize| d.get(at..).and_then(be16).ok_or(ApngError::BadFrameChunk);
            frames.push(FrameData {
                width: field(4)?,
                height: field(8)?,
                x: field(12)?,
                y: field(16)?,
                delay_num: field16(20)?,
                delay_den: field16(22)?,
                dispose: d.get(24).copied().unwrap_or(0),
                blend: d.get(25).copied().unwrap_or(0),
                compressed: Vec::new(),
            });
            current_takes_idat = !seen_idat;
        } else if chunk.is(b"IDAT") {
            seen_idat = true;
            if current_takes_idat && let Some(frame) = frames.last_mut() {
                frame.compressed.extend_from_slice(chunk.data);
            }
        } else if chunk.is(b"fdAT") {
            let d = chunk.data;
            if d.len() < 4 {
                return Err(ApngError::BadFrameChunk);
            }
            // The first four bytes are the sequence number, which fcTL and fdAT share. Like the
            // C++ decoder, don't validate it: chunks are taken in file order.
            let payload = d.get(4..).ok_or(ApngError::BadFrameChunk)?;
            if let Some(frame) = frames.last_mut() {
                frame.compressed.extend_from_slice(payload);
            }
        }
    }

    let ihdr = ihdr.ok_or(ApngError::BadHeader)?;
    let canvas_width = be32(ihdr).ok_or(ApngError::BadHeader)?;
    let canvas_height = ihdr.get(4..).and_then(be32).ok_or(ApngError::BadHeader)?;
    if canvas_width == 0
        || canvas_height == 0
        || canvas_width > MAX_CANVAS_DIMENSION
        || canvas_height > MAX_CANVAS_DIMENSION
    {
        return Err(ApngError::BadCanvasSize);
    }

    // Frames without any data (a broken file) are dropped
    frames.retain(|f| !f.compressed.is_empty());
    if frames.is_empty() {
        return Err(ApngError::NoFrames);
    }

    let canvas_bytes = u64::from(canvas_width) * u64::from(canvas_height) * 4;
    if canvas_bytes.saturating_mul(frames.len() as u64) > max_bytes {
        return Err(ApngError::TooLarge);
    }

    let stride = canvas_width as usize * 4;
    let mut canvas = vec![0u8; canvas_bytes as usize];
    let mut animation = ApngAnimation {
        width: canvas_width,
        height: canvas_height,
        frames: Vec::with_capacity(frames.len()),
    };

    // What the canvas looked like before the previous frame was drawn
    let mut before_previous: Option<Vec<u8>> = None;
    // Rect and effective dispose op of the previous frame
    let mut previous: Option<(u32, u32, u32, u32, u8)> = None;

    for frame in &frames {
        if frame.width == 0
            || frame.height == 0
            || u64::from(frame.x) + u64::from(frame.width) > u64::from(canvas_width)
            || u64::from(frame.y) + u64::from(frame.height) > u64::from(canvas_height)
        {
            return Err(ApngError::BadFrameRect);
        }

        // Dispose of the previous frame
        if let Some((px, py, pw, ph, dispose)) = previous {
            for row in py..py + ph {
                let start = row as usize * stride + px as usize * 4;
                let end = start + pw as usize * 4;
                let Some(dst) = canvas.get_mut(start..end) else {
                    continue;
                };
                if dispose == DISPOSE_BACKGROUND {
                    dst.fill(0);
                } else if dispose == DISPOSE_PREVIOUS
                    && let Some(src) = before_previous.as_deref().and_then(|b| b.get(start..end))
                {
                    dst.copy_from_slice(src);
                }
            }
        }

        let part_png = repackage(ihdr, &shared, frame);
        let mut part =
            decode_part(&part_png, frame.width, frame.height).ok_or(ApngError::BadFrameData)?;
        for px in part.as_chunks_mut::<4>().0 {
            premultiply(px);
        }

        // The very first frame can't "go back": treat it as background
        let mut dispose = frame.dispose;
        if previous.is_none() && dispose == DISPOSE_PREVIOUS {
            dispose = DISPOSE_BACKGROUND;
        }

        before_previous = (dispose == DISPOSE_PREVIOUS).then(|| canvas.clone());

        let part_stride = frame.width as usize * 4;
        for (row, src) in part.chunks_exact(part_stride).enumerate() {
            let start = (frame.y as usize + row) * stride + frame.x as usize * 4;
            let Some(dst) = canvas.get_mut(start..start + part_stride) else {
                continue;
            };
            if frame.blend == BLEND_OVER {
                for (d, s) in dst
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(src.as_chunks::<4>().0)
                {
                    blend_over(d, s);
                }
            } else {
                dst.copy_from_slice(src);
            }
        }

        animation.frames.push(ApngFrame {
            rgba_premultiplied: canvas.clone(),
            duration_ms: frame_duration_ms(frame.delay_num, frame.delay_den),
        });

        // Remember the effective dispose op for the next iteration
        previous = Some((frame.x, frame.y, frame.width, frame.height, dispose));
    }

    Ok(animation)
}
