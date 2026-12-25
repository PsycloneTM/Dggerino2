// SPDX-License-Identifier: MIT
//! Still and animated AVIF (C++ uses an optional Qt image-format plugin built on libavif).
//!
//! A small reader for the HEIF container (`meta` with `pitm`, `iinf`, `iloc`, `iprp`, `iref`)
//! finds the primary AV1 item and its alpha plane; for animations, `moov` gives the colour and
//! alpha tracks. `re_rav1d` decodes the AV1 data; the YUV planes
//! become straight RGBA8 here. The `image` crate's own AVIF decoder is not used because it
//! pulls in `mp4parse` (MPL-2.0), which `deny.toml` does not allow (ADR-010).
//!
//! Supported: 8, 10 and 12 bit; 4:0:0, 4:2:0, 4:2:2 and 4:4:4; limited and full range; the
//! matrices BT.601, BT.709, BT.2020 (non-constant), FCC, SMPTE 240M and identity (GBR); an
//! alpha plane (`auxl` item); `irot` and `imir`. Not supported (the image is unreadable or the
//! property is ignored, as noted): derived `grid` images, `clap` (cropping, ignored), edit
//! lists (ignored) and colour management. Film grain synthesis is the decoder's default (on).

use re_rav1d::dav1d::pixel::{MatrixCoefficients, YUVRange};
use re_rav1d::dav1d::{
    Decoder, Error as Dav1dError, Picture, PixelLayout, PlanarImageComponent, Settings,
};

use super::{
    DecodeError, DecodeOptions, DecodedImage, FrameSink, MAX_DIMENSION, MAX_UNCOUNTED_FRAMES,
    check_ram,
};
use crate::bitmap::limited_autoscale_size;

/// Whether `data` starts with an `ftyp` box that names an AVIF brand.
pub(super) fn is_avif(data: &[u8]) -> bool {
    let Some(ftyp) = boxes(data).find(|b| &b.kind == b"ftyp") else {
        return false;
    };
    let body = ftyp.body;
    if body.len() < 8 {
        return false;
    }
    // major brand, minor version, then compatible brands
    let brands = std::iter::once(&body[0..4])
        .chain(body[8..].as_chunks::<4>().0.iter().map(<[u8; 4]>::as_slice));
    brands.into_iter().any(|b| b == b"avif" || b == b"avis")
}

// ---------------------------------------------------------------------------------------------
// ISO base media file format boxes
// ---------------------------------------------------------------------------------------------

struct BoxRef<'a> {
    kind: [u8; 4],
    /// The box without its header.
    body: &'a [u8],
}

/// The boxes laid out one after the other in `data`. Stops at the first broken header.
fn boxes(data: &[u8]) -> impl Iterator<Item = BoxRef<'_>> {
    let mut rest = data;
    std::iter::from_fn(move || {
        if rest.len() < 8 {
            return None;
        }
        let size32 = u32::from_be_bytes(rest[0..4].try_into().ok()?);
        let kind: [u8; 4] = rest[4..8].try_into().ok()?;
        let (header, size) = match size32 {
            0 => (8usize, rest.len() as u64),
            1 => {
                let big = u64::from_be_bytes(rest.get(8..16)?.try_into().ok()?);
                (16usize, big)
            }
            n => (8usize, u64::from(n)),
        };
        let size = usize::try_from(size).ok()?;
        if size < header || size > rest.len() {
            return None;
        }
        let body = &rest[header..size];
        rest = &rest[size..];
        Some(BoxRef { kind, body })
    })
}

/// Big-endian reads that fail instead of panicking.
struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let out = self.data.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }

    fn uint(&mut self, bytes: usize) -> Option<u64> {
        let mut v = 0u64;
        for b in self.take(bytes)? {
            v = (v << 8) | u64::from(*b);
        }
        Some(v)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        self.uint(2).map(|v| v as u16)
    }

    fn u32(&mut self) -> Option<u32> {
        self.uint(4).map(|v| v as u32)
    }

    fn rest(&self) -> &'a [u8] {
        &self.data[self.pos.min(self.data.len())..]
    }

    /// The version and flags of a `FullBox`.
    fn full_box(&mut self) -> Option<(u8, u32)> {
        let v = self.u32()?;
        Some(((v >> 24) as u8, v & 0x00FF_FFFF))
    }
}

#[derive(Debug, Clone)]
enum Property {
    Ispe(u32, u32),
    Av1c(Vec<u8>),
    /// `colr` of type `nclx`: the matrix coefficients code.
    Nclx {
        matrix: u16,
    },
    AuxC(String),
    Irot(u8),
    Imir(u8),
    Other,
}

#[derive(Debug, Default)]
struct Item {
    id: u32,
    kind: [u8; 4],
    /// 1-based indices into `ipco`.
    props: Vec<usize>,
    /// `iloc` construction method: 0 is the file, 1 is `idat`.
    method: u8,
    /// (offset, length) in the file or in `idat`.
    extents: Vec<(u64, u64)>,
}

#[derive(Default)]
struct Heif<'a> {
    primary: Option<u32>,
    items: Vec<Item>,
    props: Vec<Property>,
    /// (reference type, from item, to items)
    refs: Vec<([u8; 4], u32, Vec<u32>)>,
    idat: &'a [u8],
}

impl<'a> Heif<'a> {
    fn parse(file: &'a [u8]) -> Option<Self> {
        let meta = boxes(file).find(|b| &b.kind == b"meta")?;
        let mut r = Reader::new(meta.body);
        r.full_box()?;
        let mut heif = Heif::default();
        for b in boxes(r.rest()) {
            match &b.kind {
                b"pitm" => heif.parse_pitm(b.body)?,
                b"iinf" => heif.parse_iinf(b.body)?,
                b"iloc" => heif.parse_iloc(b.body)?,
                b"iprp" => heif.parse_iprp(b.body)?,
                b"iref" => heif.parse_iref(b.body)?,
                b"idat" => heif.idat = b.body,
                _ => {}
            }
        }
        Some(heif)
    }

    /// `id` is either already present or was just pushed, so the returned reference always exists.
    #[allow(clippy::expect_used)] // provably-infallible: we just pushed the item
    fn item_mut(&mut self, id: u32) -> &mut Item {
        if let Some(i) = self.items.iter().position(|it| it.id == id) {
            return &mut self.items[i];
        }
        self.items.push(Item {
            id,
            ..Item::default()
        });
        self.items.last_mut().expect("just pushed")
    }

    fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|it| it.id == id)
    }

    fn parse_pitm(&mut self, body: &[u8]) -> Option<()> {
        let mut r = Reader::new(body);
        let (version, _) = r.full_box()?;
        self.primary = Some(if version == 0 {
            u32::from(r.u16()?)
        } else {
            r.u32()?
        });
        Some(())
    }

    fn parse_iinf(&mut self, body: &[u8]) -> Option<()> {
        let mut r = Reader::new(body);
        let (version, _) = r.full_box()?;
        if version == 0 {
            r.u16()?;
        } else {
            r.u32()?;
        }
        for b in boxes(r.rest()).filter(|b| &b.kind == b"infe") {
            let mut e = Reader::new(b.body);
            let (version, _) = e.full_box()?;
            if version < 2 {
                continue;
            }
            let id = if version == 2 {
                u32::from(e.u16()?)
            } else {
                e.u32()?
            };
            e.u16()?; // protection index
            let kind: [u8; 4] = e.take(4)?.try_into().ok()?;
            self.item_mut(id).kind = kind;
        }
        Some(())
    }

    fn parse_iloc(&mut self, body: &[u8]) -> Option<()> {
        let mut r = Reader::new(body);
        let (version, _) = r.full_box()?;
        let sizes = r.u8()?;
        let (offset_size, length_size) = (usize::from(sizes >> 4), usize::from(sizes & 15));
        let sizes = r.u8()?;
        let base_size = usize::from(sizes >> 4);
        let index_size = if version == 1 || version == 2 {
            usize::from(sizes & 15)
        } else {
            0
        };
        let count = if version < 2 {
            u32::from(r.u16()?)
        } else {
            r.u32()?
        };
        for _ in 0..count {
            let id = if version < 2 {
                u32::from(r.u16()?)
            } else {
                r.u32()?
            };
            let method = if version == 1 || version == 2 {
                (r.u16()? & 15) as u8
            } else {
                0
            };
            r.u16()?; // data reference index
            let base = r.uint(base_size)?;
            let extent_count = r.u16()?;
            let mut extents = Vec::new();
            for _ in 0..extent_count {
                if index_size > 0 {
                    r.uint(index_size)?;
                }
                let offset = r.uint(offset_size)?;
                let length = r.uint(length_size)?;
                extents.push((base.checked_add(offset)?, length));
            }
            let item = self.item_mut(id);
            item.method = method;
            item.extents = extents;
        }
        Some(())
    }

    fn parse_iprp(&mut self, body: &[u8]) -> Option<()> {
        for b in boxes(body) {
            match &b.kind {
                b"ipco" => {
                    for prop in boxes(b.body) {
                        self.props.push(parse_property(&prop)?);
                    }
                }
                b"ipma" => {
                    let mut r = Reader::new(b.body);
                    let (version, flags) = r.full_box()?;
                    let count = r.u32()?;
                    for _ in 0..count {
                        let id = if version < 1 {
                            u32::from(r.u16()?)
                        } else {
                            r.u32()?
                        };
                        let n = r.u8()?;
                        let mut props = Vec::new();
                        for _ in 0..n {
                            let index = if flags & 1 != 0 {
                                usize::from(r.u16()? & 0x7FFF)
                            } else {
                                usize::from(r.u8()? & 0x7F)
                            };
                            props.push(index);
                        }
                        self.item_mut(id).props = props;
                    }
                }
                _ => {}
            }
        }
        Some(())
    }

    fn parse_iref(&mut self, body: &[u8]) -> Option<()> {
        let mut r = Reader::new(body);
        let (version, _) = r.full_box()?;
        for b in boxes(r.rest()) {
            let mut e = Reader::new(b.body);
            let from = if version == 0 {
                u32::from(e.u16()?)
            } else {
                e.u32()?
            };
            let n = e.u16()?;
            let mut to = Vec::new();
            for _ in 0..n {
                to.push(if version == 0 {
                    u32::from(e.u16()?)
                } else {
                    e.u32()?
                });
            }
            self.refs.push((b.kind, from, to));
        }
        Some(())
    }

    fn props_of<'s>(&'s self, item: &'s Item) -> impl Iterator<Item = &'s Property> {
        item.props
            .iter()
            .filter_map(|&i| i.checked_sub(1).and_then(|i| self.props.get(i)))
    }

    /// The bytes of an item (all its extents, one after the other). `max_size` caps the
    /// aggregate output so a malformed container cannot blow up memory by referencing the same
    /// file data repeatedly.
    fn payload(&self, file: &[u8], item: &Item, max_size: usize) -> Option<Vec<u8>> {
        let source = match item.method {
            0 => file,
            1 => self.idat,
            _ => return None,
        };
        let mut out = Vec::new();
        for &(offset, length) in &item.extents {
            let start = usize::try_from(offset).ok()?;
            let end = start.checked_add(usize::try_from(length).ok()?)?;
            if end > source.len() {
                return None;
            }
            let remaining = max_size.checked_sub(out.len())?;
            let take = remaining.min(length as usize);
            out.extend_from_slice(source.get(start..start + take)?);
            if out.len() >= max_size {
                break;
            }
        }
        Some(out)
    }

    /// The alpha plane's item of `primary`: an `auxl` reference whose `auxC` says alpha.
    fn alpha_item(&self, primary: u32) -> Option<&Item> {
        self.refs
            .iter()
            .filter(|(kind, _, to)| kind == b"auxl" && to.contains(&primary))
            .filter_map(|(_, from, _)| self.item(*from))
            .find(|item| {
                self.props_of(item)
                    .any(|p| matches!(p, Property::AuxC(t) if t.to_lowercase().contains("alpha")))
            })
    }
}

fn parse_property(b: &BoxRef<'_>) -> Option<Property> {
    let mut r = Reader::new(b.body);
    Some(match &b.kind {
        b"ispe" => {
            r.full_box()?;
            Property::Ispe(r.u32()?, r.u32()?)
        }
        b"av1C" => {
            r.take(4)?;
            Property::Av1c(r.rest().to_vec())
        }
        b"colr" => {
            if r.take(4)? == b"nclx" {
                r.u16()?; // primaries
                r.u16()?; // transfer
                Property::Nclx { matrix: r.u16()? }
            } else {
                Property::Other
            }
        }
        b"auxC" => {
            r.full_box()?;
            let rest = r.rest();
            let end = rest.iter().position(|&c| c == 0).unwrap_or(rest.len());
            Property::AuxC(String::from_utf8_lossy(&rest[..end]).into_owned())
        }
        b"irot" => Property::Irot(r.u8()? & 3),
        b"imir" => Property::Imir(r.u8()? & 1),
        _ => Property::Other,
    })
}

// ---------------------------------------------------------------------------------------------
// AV1 and colour conversion
// ---------------------------------------------------------------------------------------------

fn new_decoder(max_pixels: u64) -> Result<Decoder, DecodeError> {
    let mut settings = Settings::new();
    settings.set_n_threads(1);
    settings.set_max_frame_delay(1);
    settings.set_frame_size_limit(u32::try_from(max_pixels).unwrap_or(u32::MAX));
    Decoder::with_settings(&settings).map_err(|_| DecodeError::Unreadable)
}

/// Sends one temporal unit and returns its picture.
fn decode_sample(decoder: &mut Decoder, data: Vec<u8>) -> Result<Picture, DecodeError> {
    match decoder.send_data(data, None, None, None) {
        Ok(()) | Err(Dav1dError::Again) => {}
        Err(_) => return Err(DecodeError::Unreadable),
    }
    // One frame was sent; it is out as soon as the pending data (if any) has been taken.
    for _ in 0..4 {
        match decoder.get_picture() {
            Ok(picture) => return Ok(picture),
            Err(Dav1dError::Again) => match decoder.send_pending_data() {
                Ok(()) | Err(Dav1dError::Again) => {}
                Err(_) => return Err(DecodeError::Unreadable),
            },
            Err(_) => return Err(DecodeError::Unreadable),
        }
    }
    Err(DecodeError::NoFrames)
}

fn decode_av1(data: &[u8], max_pixels: u64) -> Result<Picture, DecodeError> {
    decode_sample(&mut new_decoder(max_pixels)?, data.to_vec())
}

/// One sample of a plane (8 bit planes are bytes, deeper ones native-endian `u16`).
fn sample(plane: &[u8], stride: usize, wide: bool, x: usize, y: usize) -> f32 {
    if wide {
        let at = y * stride + x * 2;
        plane
            .get(at..at + 2)
            .map_or(0.0, |b| f32::from(u16::from_ne_bytes([b[0], b[1]])))
    } else {
        plane.get(y * stride + x).map_or(0.0, |&b| f32::from(b))
    }
}

/// A chroma sample at the fractional position (`fx`, `fy`), bilinear, edges clamped.
#[allow(clippy::too_many_arguments)]
fn chroma_sample(
    plane: &[u8],
    stride: usize,
    wide: bool,
    width: usize,
    height: usize,
    fx: f32,
    fy: f32,
) -> f32 {
    let fx = fx.clamp(0.0, (width - 1) as f32);
    let fy = fy.clamp(0.0, (height - 1) as f32);
    let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let top =
        sample(plane, stride, wide, x0, y0) * (1.0 - tx) + sample(plane, stride, wide, x1, y0) * tx;
    let bottom =
        sample(plane, stride, wide, x0, y1) * (1.0 - tx) + sample(plane, stride, wide, x1, y1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// (Kr, Kb) of the matrix, or `None` for the identity (GBR).
fn luma_coefficients(matrix: MatrixCoefficients, nclx: Option<u16>) -> Option<(f32, f32)> {
    let code = match matrix {
        MatrixCoefficients::Identity => 0,
        MatrixCoefficients::BT709 => 1,
        MatrixCoefficients::Unspecified | MatrixCoefficients::Reserved => nclx.unwrap_or(2),
        MatrixCoefficients::BT470M => 4,
        MatrixCoefficients::BT470BG => 5,
        MatrixCoefficients::ST170M => 6,
        MatrixCoefficients::ST240M => 7,
        MatrixCoefficients::BT2020NonConstantLuminance
        | MatrixCoefficients::BT2020ConstantLuminance => 9,
        _ => 6,
    };
    match code {
        0 => None,
        1 => Some((0.2126, 0.0722)),
        4 => Some((0.30, 0.11)),
        7 => Some((0.212, 0.087)),
        9 | 10 => Some((0.2627, 0.0593)),
        // 5, 6, unspecified (libavif assumes BT.601) and what is not supported
        _ => Some((0.299, 0.114)),
    }
}

struct Planes {
    width: usize,
    height: usize,
    /// RGBA, straight, row after row.
    rgba: Vec<u8>,
}

/// The picture's planes as normalised values: `y` in 0..1, `c` in -0.5..0.5.
struct Scale {
    y_offset: f32,
    y_range: f32,
    c_offset: f32,
    c_range: f32,
}

fn scale_of(picture: &Picture) -> Scale {
    let depth = picture.bits_per_component().map_or(8, |b| b.0).clamp(8, 12);
    let unit = (1u32 << (depth - 8)) as f32;
    let max = ((1u32 << depth) - 1) as f32;
    match picture.color_range() {
        YUVRange::Limited => Scale {
            y_offset: 16.0 * unit,
            y_range: 219.0 * unit,
            c_offset: 128.0 * unit,
            c_range: 224.0 * unit,
        },
        YUVRange::Full => Scale {
            y_offset: 0.0,
            y_range: max,
            c_offset: 128.0 * unit,
            c_range: max,
        },
    }
}

fn to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn picture_to_rgba(picture: &Picture, nclx: Option<u16>) -> Option<Planes> {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    if width == 0 || height == 0 {
        return None;
    }
    let layout = picture.pixel_layout();
    let wide = picture.bit_depth() > 8;
    let scale = scale_of(picture);
    let matrix = luma_coefficients(picture.matrix_coefficients(), nclx);

    let y_plane = picture.plane(PlanarImageComponent::Y);
    let y_stride = picture.stride(PlanarImageComponent::Y) as usize;
    let (u_plane, v_plane, c_stride, c_width, c_height) = if layout == PixelLayout::I400 {
        (None, None, 0, 0, 0)
    } else {
        let (cw, ch) = match layout {
            PixelLayout::I420 => (width.div_ceil(2), height.div_ceil(2)),
            PixelLayout::I422 => (width.div_ceil(2), height),
            _ => (width, height),
        };
        (
            Some(picture.plane(PlanarImageComponent::U)),
            Some(picture.plane(PlanarImageComponent::V)),
            picture.stride(PlanarImageComponent::U) as usize,
            cw,
            ch,
        )
    };

    let mut rgba = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let luma = (sample(&y_plane, y_stride, wide, x, y) - scale.y_offset) / scale.y_range;
            let out = &mut rgba[(y * width + x) * 4..(y * width + x) * 4 + 4];
            let (Some(u), Some(v)) = (&u_plane, &v_plane) else {
                let g = to_byte(luma);
                out.copy_from_slice(&[g, g, g, 255]);
                continue;
            };
            let (fx, fy) = match layout {
                PixelLayout::I420 => ((x as f32 + 0.5) / 2.0 - 0.5, (y as f32 + 0.5) / 2.0 - 0.5),
                PixelLayout::I422 => ((x as f32 + 0.5) / 2.0 - 0.5, y as f32),
                _ => (x as f32, y as f32),
            };
            let cb = (chroma_sample(u, c_stride, wide, c_width, c_height, fx, fy) - scale.c_offset)
                / scale.c_range;
            let cr = (chroma_sample(v, c_stride, wide, c_width, c_height, fx, fy) - scale.c_offset)
                / scale.c_range;
            let (r, g, b) = match matrix {
                // GBR: Y is green, U blue, V red, all full scale
                None => {
                    let unit = |c: f32| c + 0.5;
                    (unit(cr), luma, unit(cb))
                }
                Some((kr, kb)) => {
                    let kg = 1.0 - kr - kb;
                    let r = luma + 2.0 * (1.0 - kr) * cr;
                    let b = luma + 2.0 * (1.0 - kb) * cb;
                    let g = (luma - kr * r - kb * b) / kg;
                    (r, g, b)
                }
            };
            out.copy_from_slice(&[to_byte(r), to_byte(g), to_byte(b), 255]);
        }
    }
    Some(Planes {
        width,
        height,
        rgba,
    })
}

/// The luma plane of an alpha picture as 0..255 values.
fn alpha_values(picture: &Picture) -> Vec<u8> {
    let (width, height) = (picture.width() as usize, picture.height() as usize);
    let wide = picture.bit_depth() > 8;
    let scale = scale_of(picture);
    let plane = picture.plane(PlanarImageComponent::Y);
    let stride = picture.stride(PlanarImageComponent::Y) as usize;
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            out.push(to_byte(
                (sample(&plane, stride, wide, x, y) - scale.y_offset) / scale.y_range,
            ));
        }
    }
    out
}

/// Rotates `rgba` by `quarter_turns` times 90 degrees anti-clockwise.
fn rotate(rgba: Vec<u8>, w: usize, h: usize, quarter_turns: u8) -> (Vec<u8>, usize, usize) {
    match quarter_turns & 3 {
        0 => (rgba, w, h),
        2 => {
            let mut out = vec![0u8; rgba.len()];
            for y in 0..h {
                for x in 0..w {
                    let from = (y * w + x) * 4;
                    let to = ((h - 1 - y) * w + (w - 1 - x)) * 4;
                    out[to..to + 4].copy_from_slice(&rgba[from..from + 4]);
                }
            }
            (out, w, h)
        }
        n => {
            let mut out = vec![0u8; rgba.len()];
            for y in 0..h {
                for x in 0..w {
                    let from = (y * w + x) * 4;
                    // the new image is h wide and w tall
                    let (nx, ny) = if n == 1 {
                        (y, w - 1 - x)
                    } else {
                        (h - 1 - y, x)
                    };
                    let to = (ny * h + nx) * 4;
                    out[to..to + 4].copy_from_slice(&rgba[from..from + 4]);
                }
            }
            (out, h, w)
        }
    }
}

/// Mirrors `rgba`: axis 0 swaps left and right, axis 1 swaps top and bottom.
fn mirror(rgba: &mut [u8], w: usize, h: usize, axis: u8) {
    if axis == 0 {
        for row in rgba.chunks_exact_mut(w * 4) {
            for x in 0..w / 2 {
                for c in 0..4 {
                    row.swap(x * 4 + c, (w - 1 - x) * 4 + c);
                }
            }
        }
    } else {
        for y in 0..h / 2 {
            let (top, bottom) = rgba.split_at_mut((h - 1 - y) * w * 4);
            top[y * w * 4..(y + 1) * w * 4].swap_with_slice(&mut bottom[..w * 4]);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Image sequences (animated AVIF)
// ---------------------------------------------------------------------------------------------

/// One AV1 track of a `moov` box.
#[derive(Default)]
struct Track {
    id: u32,
    /// The tracks this one is auxiliary to (`tref`/`auxl`).
    aux_for: Vec<u32>,
    /// Whether the sample entry's `auxi` names something other than alpha.
    other_aux: bool,
    width: u32,
    height: u32,
    /// Properties of the `av01` sample entry (`av1C`, `colr`, `irot`, `imir`).
    props: Vec<Property>,
    /// (offset, length) of each sample in the file, at most [`MAX_UNCOUNTED_FRAMES`].
    samples: Vec<(u64, u32)>,
    /// Display time of each sample in milliseconds.
    durations_ms: Vec<u32>,
}

impl Track {
    fn config(&self) -> &[u8] {
        self.props
            .iter()
            .find_map(|p| match p {
                Property::Av1c(obus) => Some(obus.as_slice()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The bytes to send for sample `index`. The first one gets the `av1C` OBUs in front,
    /// because the sequence header may live there only.
    fn sample_data(&self, file: &[u8], index: usize) -> Option<Vec<u8>> {
        let &(offset, length) = self.samples.get(index)?;
        let start = usize::try_from(offset).ok()?;
        let end = start.checked_add(usize::try_from(length).ok()?)?;
        let sample = file.get(start..end)?;
        let mut data = if index == 0 {
            self.config().to_vec()
        } else {
            Vec::new()
        };
        data.extend_from_slice(sample);
        Some(data)
    }
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data).find(|b| &b.kind == kind).map(|b| b.body)
}

/// The AV1 tracks of the file. Tracks that can't be read are left out.
fn parse_tracks(file: &[u8]) -> Vec<Track> {
    let Some(moov) = child(file, b"moov") else {
        return Vec::new();
    };
    boxes(moov)
        .filter(|b| &b.kind == b"trak")
        .filter_map(|b| parse_track(b.body))
        .collect()
}

fn parse_track(trak: &[u8]) -> Option<Track> {
    let mut track = Track::default();

    let mut r = Reader::new(child(trak, b"tkhd")?);
    let (version, _) = r.full_box()?;
    r.take(if version == 1 { 16 } else { 8 })?; // creation and modification time
    track.id = r.u32()?;

    if let Some(auxl) = child(trak, b"tref").and_then(|tref| child(tref, b"auxl")) {
        track.aux_for = auxl
            .as_chunks::<4>()
            .0
            .iter()
            .map(|id| u32::from_be_bytes(*id))
            .collect();
    }

    let mdia = child(trak, b"mdia")?;
    let mut r = Reader::new(child(mdia, b"mdhd")?);
    let (version, _) = r.full_box()?;
    r.take(if version == 1 { 16 } else { 8 })?;
    let timescale = u64::from(r.u32()?);
    if timescale == 0 {
        return None;
    }

    let stbl = child(child(mdia, b"minf")?, b"stbl")?;

    let mut r = Reader::new(child(stbl, b"stsd")?);
    r.full_box()?;
    r.u32()?; // entry count
    let entry = child(r.rest(), b"av01")?;
    let mut r = Reader::new(entry);
    r.take(24)?;
    track.width = u32::from(r.u16()?);
    track.height = u32::from(r.u16()?);
    r.take(50)?; // the rest of the visual sample entry
    for b in boxes(r.rest()) {
        if &b.kind == b"auxi" {
            let name = String::from_utf8_lossy(b.body).to_lowercase();
            track.other_aux = !name.contains("alpha");
        } else {
            track.props.push(parse_property(&b)?);
        }
    }

    // sample sizes
    let mut r = Reader::new(child(stbl, b"stsz")?);
    r.full_box()?;
    let uniform = r.u32()?;
    let count = usize::try_from(r.u32()?).ok()?.min(MAX_UNCOUNTED_FRAMES);
    let mut sizes = Vec::with_capacity(count);
    for _ in 0..count {
        sizes.push(if uniform == 0 { r.u32()? } else { uniform });
    }

    // (first chunk, samples per chunk)
    let mut r = Reader::new(child(stbl, b"stsc")?);
    r.full_box()?;
    let mut runs = Vec::new();
    for _ in 0..r.u32()? {
        let run = (r.u32()?, r.u32()?);
        r.u32()?; // sample description index
        runs.push(run);
    }

    // chunk offsets, then the samples one after the other inside each chunk
    let (table, offset_size) = match child(stbl, b"stco") {
        Some(stco) => (stco, 4),
        None => (child(stbl, b"co64")?, 8),
    };
    let mut r = Reader::new(table);
    r.full_box()?;
    let chunk_count = r.u32()?;
    let mut next = sizes.iter();
    'chunks: for chunk in 1..=chunk_count {
        let mut offset = r.uint(offset_size)?;
        let per_chunk = runs
            .iter()
            .rev()
            .find(|(first, _)| *first <= chunk)
            .map_or(0, |run| run.1);
        for _ in 0..per_chunk {
            let Some(&size) = next.next() else {
                break 'chunks;
            };
            track.samples.push((offset, size));
            offset = offset.checked_add(u64::from(size))?;
        }
    }

    // durations
    let mut r = Reader::new(child(stbl, b"stts")?);
    r.full_box()?;
    for _ in 0..r.u32()? {
        let n = usize::try_from(r.u32()?).ok()?;
        let delta = u64::from(r.u32()?);
        let ms = u32::try_from(delta * 1000 / timescale).unwrap_or(u32::MAX);
        let room = MAX_UNCOUNTED_FRAMES - track.durations_ms.len();
        track
            .durations_ms
            .extend(std::iter::repeat_n(ms, n.min(room)));
    }

    Some(track)
}

/// Decodes the image sequence of an AVIF file. `None` if there is no animation to show (no
/// sequence, a single frame, or nothing decodable), so the caller shows the primary item.
fn decode_sequence(data: &[u8], options: DecodeOptions) -> Option<DecodedImage> {
    let tracks = parse_tracks(data);
    let colour = tracks
        .iter()
        .find(|t| t.aux_for.is_empty() && t.samples.len() >= 2)?;
    let alpha = tracks
        .iter()
        .find(|t| t.aux_for.contains(&colour.id) && !t.other_aux);

    let size = (colour.width, colour.height);
    if size.0 == 0 || size.1 == 0 || size.0 > MAX_DIMENSION || size.1 > MAX_DIMENSION {
        return None;
    }
    check_ram(size, 1, options.max_bytes).ok()?;
    let max_pixels = options.max_bytes / 4;

    let nclx = colour.props.iter().find_map(|p| match p {
        Property::Nclx { matrix } => Some(*matrix),
        _ => None,
    });

    // Each track is one AV1 stream: frames refer to earlier ones, so the decoders are kept.
    let mut colour_decoder = new_decoder(max_pixels).ok()?;
    let mut alpha_decoder = match alpha {
        Some(_) => Some(new_decoder(max_pixels).ok()?),
        None => None,
    };

    let mut native = None;
    let mut sink = FrameSink {
        rescale: None,
        max_bytes: options.max_bytes,
        decoded_bytes: 0,
        frames: Vec::new(),
    };
    // A broken frame ends the animation but keeps what was read.
    for index in 0..colour.samples.len() {
        let Some(sample) = colour.sample_data(data, index) else {
            break;
        };
        let Ok(picture) = decode_sample(&mut colour_decoder, sample) else {
            break;
        };
        let Some(mut planes) = picture_to_rgba(&picture, nclx) else {
            break;
        };
        if let (Some(track), Some(decoder)) = (alpha, alpha_decoder.as_mut()) {
            let Some(sample) = track.sample_data(data, index) else {
                break;
            };
            let Ok(picture) = decode_sample(decoder, sample) else {
                break;
            };
            if !apply_alpha(&mut planes, &picture) {
                break;
            }
        }
        let Some(image) = finish_frame(planes, &colour.props) else {
            break;
        };
        match native {
            None => {
                let dimensions = image.dimensions();
                let (target, needs_limit) = limited_autoscale_size(dimensions, options.auto_scale);
                sink.rescale = needs_limit.then_some(target);
                native = Some(dimensions);
            }
            Some(dimensions) if dimensions != image.dimensions() => break,
            Some(_) => {}
        }
        let duration = colour.durations_ms.get(index).copied().unwrap_or(0);
        if !sink.push(image, duration) {
            break;
        }
    }

    (sink.frames.len() >= 2).then_some(DecodedImage {
        native_size: native?,
        frames: sink.frames,
    })
}

/// Puts the luma of `alpha` into the alpha channel. `false` if the sizes differ.
fn apply_alpha(planes: &mut Planes, alpha: &Picture) -> bool {
    if (alpha.width() as usize, alpha.height() as usize) != (planes.width, planes.height) {
        return false;
    }
    for (px, a) in planes
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(alpha_values(alpha))
    {
        px[3] = a;
    }
    true
}

/// Applies `irot` and `imir`, in the order they are listed.
fn finish_frame(planes: Planes, props: &[Property]) -> Option<image::RgbaImage> {
    let Planes {
        mut width,
        mut height,
        mut rgba,
    } = planes;
    for prop in props {
        match prop {
            Property::Irot(turns) => (rgba, width, height) = rotate(rgba, width, height, *turns),
            Property::Imir(axis) => mirror(&mut rgba, width, height, *axis),
            _ => {}
        }
    }
    image::RgbaImage::from_raw(
        u32::try_from(width).ok()?,
        u32::try_from(height).ok()?,
        rgba,
    )
}

/// Decodes an AVIF file: its animation if it has one, else the primary item.
pub(super) fn decode_avif(
    data: &[u8],
    options: DecodeOptions,
) -> Result<DecodedImage, DecodeError> {
    if let Some(animation) = decode_sequence(data, options) {
        return Ok(animation);
    }
    let heif = Heif::parse(data).ok_or(DecodeError::Unreadable)?;
    let primary = heif
        .item(heif.primary.ok_or(DecodeError::Unreadable)?)
        .ok_or(DecodeError::Unreadable)?;
    if &primary.kind != b"av01" {
        // `grid` and other derived images
        tracing::debug!(kind = ?String::from_utf8_lossy(&primary.kind), "AVIF item type not supported");
        return Err(DecodeError::Unreadable);
    }

    let mut ispe = None;
    let mut config = Vec::new();
    let mut nclx = None;
    let mut transforms = Vec::new();
    for prop in heif.props_of(primary) {
        match prop {
            Property::Ispe(w, h) => ispe = Some((*w, *h)),
            Property::Av1c(obus) => config.clone_from(obus),
            Property::Nclx { matrix } => nclx = Some(*matrix),
            Property::Irot(n) => transforms.push(Property::Irot(*n)),
            Property::Imir(a) => transforms.push(Property::Imir(*a)),
            _ => {}
        }
    }
    let (w, h) = ispe.ok_or(DecodeError::Unreadable)?;
    if w == 0 || h == 0 || w > MAX_DIMENSION || h > MAX_DIMENSION {
        return Err(DecodeError::BadSize);
    }
    check_ram((w, h), 1, options.max_bytes)?;
    let max_pixels = options.max_bytes / 4;

    let max_payload = options.max_bytes as usize;
    let decode_item = |item: &Item, config: &[u8]| -> Result<Picture, DecodeError> {
        let payload = heif
            .payload(data, item, max_payload)
            .ok_or(DecodeError::Unreadable)?;
        match decode_av1(&payload, max_pixels) {
            Ok(picture) => Ok(picture),
            Err(_) if !config.is_empty() => {
                // the sequence header may live in `av1C` only
                let mut with_config = config.to_vec();
                with_config.extend_from_slice(&payload);
                decode_av1(&with_config, max_pixels)
            }
            Err(error) => Err(error),
        }
    };

    let picture = decode_item(primary, &config)?;
    let mut planes = picture_to_rgba(&picture, nclx).ok_or(DecodeError::BadSize)?;

    if let Some(alpha_item) = heif.alpha_item(primary.id) {
        let alpha_config = heif
            .props_of(alpha_item)
            .find_map(|p| match p {
                Property::Av1c(obus) => Some(obus.clone()),
                _ => None,
            })
            .unwrap_or_default();
        match decode_item(alpha_item, &alpha_config) {
            Ok(alpha) => {
                if !apply_alpha(&mut planes, &alpha) {
                    tracing::debug!("AVIF alpha plane has another size, ignored");
                }
            }
            Err(error) => tracing::debug!(%error, "AVIF alpha plane could not be decoded, ignored"),
        }
    }

    let image = finish_frame(planes, &transforms).ok_or(DecodeError::BadSize)?;
    let native = image.dimensions();
    let (target, needs_limit) = limited_autoscale_size(native, options.auto_scale);
    let mut sink = FrameSink {
        rescale: needs_limit.then_some(target),
        max_bytes: options.max_bytes,
        decoded_bytes: 0,
        frames: Vec::new(),
    };
    sink.push(image, 0);
    if sink.frames.is_empty() {
        return Err(DecodeError::NoFrames);
    }
    Ok(DecodedImage {
        native_size: native,
        frames: sink.frames,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        let path = format!("{}/tests/{}", env!("CARGO_MANIFEST_DIR"), name);
        std::fs::read(path).expect("read AVIF fixture")
    }

    fn options() -> DecodeOptions {
        DecodeOptions {
            auto_scale: None,
            max_bytes: super::super::MAX_BYTES_RAM,
        }
    }

    #[test]
    fn avif_decodes_rgb_still() {
        let data = fixture("rgb.avif");
        assert!(is_avif(&data));
        let decoded = decode_avif(&data, options()).expect("decode rgb avif");
        assert_eq!(decoded.native_size, (8, 8));
        assert_eq!(decoded.frames.len(), 1);
        let px = &decoded.frames[0].bitmap.data()[0..4];
        // Solid green (0, 255, 0), alpha 255 -> premultiplied unchanged.
        assert_eq!(px, [0, 255, 0, 255]);
    }

    #[test]
    fn avif_decodes_rgba_still_with_alpha() {
        let data = fixture("rgba_alpha.avif");
        assert!(is_avif(&data));
        let decoded = decode_avif(&data, options()).expect("decode rgba avif");
        assert_eq!(decoded.native_size, (8, 8));
        assert_eq!(decoded.frames.len(), 1);
        let px = &decoded.frames[0].bitmap.data()[0..4];
        // Solid red (255, 0, 0), alpha 128 -> premultiplied: (128, 0, 0, 128).
        // AVIF is lossy, so allow a small tolerance.
        for (got, want) in px.iter().zip([128, 0, 0, 128]) {
            assert!((*got as i32 - want).abs() <= 4, "channel {got} != {want}");
        }
    }

    #[test]
    fn avif_decodes_animation_with_alpha_and_durations() {
        // 8x8, three solid frames: red, half transparent green, blue.
        let data = fixture("animated.avif");
        assert!(is_avif(&data));
        let decoded = decode_avif(&data, options()).expect("decode animated avif");
        assert_eq!(decoded.native_size, (8, 8));
        let durations: Vec<u32> = decoded.frames.iter().map(|f| f.duration_ms).collect();
        assert_eq!(durations, [100, 200, 300]);
        let expected = [[255, 0, 0, 255], [0, 128, 0, 128], [0, 0, 255, 255]];
        for (frame, want) in decoded.frames.iter().zip(expected) {
            for (got, want) in frame.bitmap.data()[0..4].iter().zip(want) {
                assert!(
                    (i32::from(*got) - want).abs() <= 4,
                    "channel {got} != {want}"
                );
            }
        }
    }
}
