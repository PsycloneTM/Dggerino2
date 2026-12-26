// SPDX-License-Identifier: MIT
//! The data side of `messages/SpriteSheet.hpp`: what `DggEmoteCss` evaluates a stylesheet to.
//!
//! The image-slicing functions (`sliceSpriteSheet()`, `applySpritePose()`, ...) belong to
//! `chat-images` (WP-105); `DggEmoteStyle` embeds [`SpriteSheetSpec`], so the plain data lives here.

use std::fmt::Write as _;

/// A size in whole pixels (`QSize`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Size {
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Size {
    /// A size.
    #[must_use]
    pub const fn new(w: i32, h: i32) -> Self {
        Self { w, h }
    }

    /// `QSize::isEmpty()`: no area to speak of (a width or height of 0 or less).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
}

/// A point in whole pixels (`QPoint`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Point {
    /// Horizontal position.
    pub x: i32,
    /// Vertical position.
    pub y: i32,
}

impl Point {
    /// A point.
    #[must_use]
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// Margins in whole pixels (`QMargins`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Margins {
    /// Left margin.
    pub left: i32,
    /// Top margin.
    pub top: i32,
    /// Right margin.
    pub right: i32,
    /// Bottom margin.
    pub bottom: i32,
}

/// A rectangle (`QRectF`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RectF {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

/// A size in fractional pixels (`QSizeF`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SizeF {
    /// Width.
    pub w: f64,
    /// Height.
    pub h: f64,
}

impl SizeF {
    /// `QSizeF::isEmpty()`.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }
}

/// A point in fractional pixels (`QPointF`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PointF {
    /// Horizontal position.
    pub x: f64,
    /// Vertical position.
    pub y: f64,
}

/// Which colour function a [`SpriteColorFilter`] is (the same numbering as `FilterKind`).
pub type SpriteFilterKind = crate::values::FilterKind;

/// One function of a CSS `filter` chain.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteColorFilter {
    /// Which function.
    pub kind: SpriteFilterKind,
    /// The CSS argument: a factor (1 = unchanged for brightness, contrast, saturate and
    /// opacity; 0 = unchanged for grayscale, sepia and invert) or, for hue-rotate, degrees.
    pub amount: f64,
    /// Only for `DropShadow`: x in px.
    pub shadow_x: f64,
    /// Only for `DropShadow`: y in px.
    pub shadow_y: f64,
    /// Only for `DropShadow`: the "box-shadow" blur in px (sigma is half of it).
    pub shadow_blur: f64,
    /// Only for `DropShadow`: r, g, b in 0..255 and alpha in 0..1.
    pub shadow_rgba: [f64; 4],
}

impl Default for SpriteColorFilter {
    fn default() -> Self {
        Self {
            kind: SpriteFilterKind::Brightness,
            amount: 1.0,
            shadow_x: 0.0,
            shadow_y: 0.0,
            shadow_blur: 0.0,
            shadow_rgba: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// How one frame is drawn on top of what the sheet shows (what a CSS animation of `transform`,
/// `opacity`, `filter` and `clip-path` makes of the emote at one moment).
#[derive(Debug, Clone, PartialEq)]
pub struct SpritePose {
    /// CSS `matrix(a, b, c, d, e, f)` in frame pixels with the transform origin folded in.
    pub matrix: [f64; 6],
    /// Opacity, 0..1.
    pub opacity: f64,
    /// The colour filters of this moment.
    pub filters: Vec<SpriteColorFilter>,
    /// `clip-path: polygon()` in frame pixels. Empty if there is none.
    pub clip: Vec<(f64, f64)>,
}

impl Default for SpritePose {
    fn default() -> Self {
        Self {
            matrix: IDENTITY,
            opacity: 1.0,
            filters: Vec::new(),
            clip: Vec::new(),
        }
    }
}

impl SpritePose {
    /// Nothing but (maybe) filters: no transform, opacity or clip.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.matrix == IDENTITY && self.opacity == 1.0 && self.clip.is_empty()
    }
}

/// One `box-shadow` of an overlay.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteShadow {
    /// `inset`
    pub inset: bool,
    /// Offset x.
    pub x: f64,
    /// Offset y.
    pub y: f64,
    /// Blur radius.
    pub blur: f64,
    /// Spread radius.
    pub spread: f64,
    /// r, g, b in 0..255, alpha in 0..1.
    pub rgba: [f64; 4],
}

impl Default for SpriteShadow {
    fn default() -> Self {
        Self {
            inset: false,
            x: 0.0,
            y: 0.0,
            blur: 0.0,
            spread: 0.0,
            rgba: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// What the CSS `::before` or `::after` of an emote looks like at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteOverlay {
    /// A negative `z-index`: drawn under the emote's picture instead of over it.
    pub behind: bool,
    /// Empty if the box only has shadows.
    pub text: String,
    /// Font size in px.
    pub font_px: f64,
    /// A CSS `font-family` list; empty for the default font.
    pub font_family: String,
    /// r, g, b in 0..255, alpha in 0..1.
    pub color: [f64; 4],
    /// Letter spacing in px.
    pub letter_spacing_px: f64,
    /// 0 is `normal`.
    pub line_height_px: f64,
    /// Distance from the left edge of the emote's box; `None` is `auto`.
    pub left: Option<f64>,
    /// Distance from the top edge.
    pub top: Option<f64>,
    /// Distance from the right edge.
    pub right: Option<f64>,
    /// Distance from the bottom edge.
    pub bottom: Option<f64>,
    /// The size of the box.
    pub width: Option<f64>,
    /// The size of the box.
    pub height: Option<f64>,
    /// CSS `matrix()` of the box's transform, *without* the transform origin.
    pub matrix: [f64; 6],
    /// Transform origin x.
    pub origin_x: f64,
    /// Whether `origin_x` is a percentage.
    pub origin_x_percent: bool,
    /// Transform origin y.
    pub origin_y: f64,
    /// Whether `origin_y` is a percentage.
    pub origin_y_percent: bool,
    /// Opacity, 0..1.
    pub opacity: f64,
    /// The box's shadows.
    pub shadows: Vec<SpriteShadow>,
    /// The box's CSS `filter` (without `drop-shadow()`).
    pub filters: Vec<SpriteColorFilter>,
}

impl Default for SpriteOverlay {
    fn default() -> Self {
        Self {
            behind: false,
            text: String::new(),
            font_px: 16.0,
            font_family: String::new(),
            color: [255.0, 255.0, 255.0, 1.0],
            letter_spacing_px: 0.0,
            line_height_px: 0.0,
            left: None,
            top: None,
            right: None,
            bottom: None,
            width: None,
            height: None,
            matrix: IDENTITY,
            origin_x: 50.0,
            origin_x_percent: true,
            origin_y: 50.0,
            origin_y_percent: true,
            opacity: 1.0,
            shadows: Vec::new(),
            filters: Vec::new(),
        }
    }
}

/// One CSS background layer of an emote's box.
#[derive(Debug, Clone, PartialEq)]
pub struct SpriteImageLayer {
    /// In the emote's box; may reach outside it (the part outside is cut off).
    pub box_: RectF,
    /// `background-size`. Empty: the image at its natural size.
    pub image_size: SizeF,
    /// `background-position`, from the box's top-left.
    pub image_pos: PointF,
    /// Repeat horizontally.
    pub tile_x: bool,
    /// Repeat vertically.
    pub tile_y: bool,
    /// Opacity, 0..1.
    pub opacity: f64,
    /// Colour filters.
    pub filters: Vec<SpriteColorFilter>,
}

impl Default for SpriteImageLayer {
    fn default() -> Self {
        Self {
            box_: RectF::default(),
            image_size: SizeF::default(),
            image_pos: PointF::default(),
            tile_x: false,
            tile_y: false,
            opacity: 1.0,
            filters: Vec::new(),
        }
    }
}

/// `mask-image: radial-gradient(black A%, transparent B%)` on the emote.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteRadialMask {
    /// Opaque up to this percentage of the radius.
    pub inner_pct: f64,
    /// Clear from this percentage of the radius.
    pub outer_pct: f64,
}

impl Default for SpriteRadialMask {
    fn default() -> Self {
        Self {
            inner_pct: 0.0,
            outer_pct: 100.0,
        }
    }
}

/// Which parts of a (sprite) sheet are shown, in which order and for how long.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpriteSheetSpec {
    /// The size of one frame in image pixels.
    pub frame_size: Size,
    /// The top-left corner of each frame in the sheet, in play order.
    pub offsets: Vec<Point>,
    /// How long each frame is shown (ms), one per entry of `offsets`.
    pub durations_ms: Vec<i32>,
    /// The sheet repeats endlessly horizontally.
    pub tile_x: bool,
    /// The sheet repeats endlessly vertically.
    pub tile_y: bool,
    /// Applied to every frame, in order.
    pub filters: Vec<SpriteColorFilter>,
    /// How often the frames are played. 0 means forever.
    pub loop_count: i32,
    /// Where the frame the animation ends on is. Only used if `loop_count` is above 0.
    pub rest_offset: Point,
    /// One pose per entry of `offsets`, or none.
    pub poses: Vec<SpritePose>,
    /// What the animation rests on after `loop_count` plays.
    pub rest_pose: SpritePose,
    /// Things drawn on top of each frame: one list per entry of `offsets`, or none at all.
    pub overlays: Vec<Vec<SpriteOverlay>>,
    /// What is drawn on top of the frame the animation rests on.
    pub rest_overlays: Vec<SpriteOverlay>,
    /// Room on every side of the frame for a `drop-shadow()` glow.
    pub glow_margin: i32,
    /// A canvas that is bigger than the emote. Empty: the canvas is the frame.
    pub canvas_size: Size,
    /// Where the (posed) frame sits on the canvas.
    pub canvas_image_pos: Point,
    /// The emote is mirrored as a whole.
    pub canvas_mirror: bool,
    /// The canvas is cut out of the sheet instead of being laid around a frame.
    pub canvas_from_sheet: bool,
    /// The emote's box is drawn from several copies of the image.
    pub image_layers: Vec<SpriteImageLayer>,
    /// A radial mask over the emote.
    pub mask: Option<SpriteRadialMask>,
    /// The picture slides inside the emote's box, so a shifted pose is cut off at its edge. No
    /// room is made around the frame for it.
    pub clip_to_frame: bool,
    /// Keeps specs apart that are otherwise equal (animations that play once restart per image).
    pub instance_id: u64,
}

impl SpriteSheetSpec {
    /// Whether the emote has image layers.
    #[must_use]
    pub fn has_image_layers(&self) -> bool {
        !self.image_layers.is_empty()
    }

    /// Whether anything is drawn on top of the frames.
    #[must_use]
    pub fn has_overlays(&self) -> bool {
        !self.rest_overlays.is_empty() || self.overlays.iter().any(|frame| !frame.is_empty())
    }

    /// Plays a limited number of times and then stops.
    #[must_use]
    pub fn plays_once(&self) -> bool {
        self.loop_count > 0 && self.offsets.len() > 1
    }

    /// Whether there are poses.
    #[must_use]
    pub fn has_poses(&self) -> bool {
        !self.poses.is_empty()
    }

    /// More than one frame.
    #[must_use]
    pub fn animated(&self) -> bool {
        self.offsets.len() > 1
    }

    /// Whether the spec can be sliced.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.frame_size.w > 0
            && self.frame_size.h > 0
            && !self.offsets.is_empty()
            && self.durations_ms.len() == self.offsets.len()
            && (self.poses.is_empty() || self.poses.len() == self.offsets.len())
            && (self.overlays.is_empty() || self.overlays.len() == self.offsets.len())
    }

    /// How far the canvas reaches beyond the frame on each side.
    #[must_use]
    pub fn canvas_margins(&self) -> Margins {
        if self.canvas_size.is_empty() {
            let g = self.glow_margin;
            return Margins {
                left: g,
                top: g,
                right: g,
                bottom: g,
            };
        }
        Margins {
            left: self.canvas_image_pos.x.max(0),
            top: self.canvas_image_pos.y.max(0),
            right: (self.canvas_size.w - self.canvas_image_pos.x - self.frame_size.w).max(0),
            bottom: (self.canvas_size.h - self.canvas_image_pos.y - self.frame_size.h).max(0),
        }
    }

    /// A short string that is equal for equal specs, and only for those. It is a 128 bit hash
    /// (two FNV-1a runs) of the same blob the C++ hashes with SHA-1: the keys are only compared
    /// with each other, so no hash crate is needed.
    #[must_use]
    pub fn cache_key(&self) -> String {
        let mut blob = String::new();
        let b = &mut blob;
        let _ = write!(b, "{}x{}|", self.frame_size.w, self.frame_size.h);
        for o in &self.offsets {
            let _ = write!(b, "{},{};", o.x, o.y);
        }
        b.push('|');
        for d in &self.durations_ms {
            let _ = write!(b, "{d};");
        }
        b.push('|');
        if self.tile_x || self.tile_y {
            b.push_str(if self.tile_x { "tx" } else { "" });
            b.push_str(if self.tile_y { "ty" } else { "" });
            b.push('|');
        }
        if self.glow_margin > 0 {
            let _ = write!(b, "g{}|", self.glow_margin);
        }
        for f in &self.filters {
            let _ = write!(b, "{}:{}", f.kind as i32, g(f.amount, 10));
            shadow_key(b, f, 10);
            b.push(';');
        }

        if !self.poses.is_empty() {
            b.push_str("|P");
            for pose in &self.poses {
                add_pose(b, pose);
            }
            b.push('r');
            add_pose(b, &self.rest_pose);
        }

        if self.has_overlays() || !self.canvas_size.is_empty() {
            b.push_str("|O");
            for list in &self.overlays {
                for overlay in list {
                    add_overlay(b, overlay);
                }
                b.push('/');
            }
            b.push('r');
            for overlay in &self.rest_overlays {
                add_overlay(b, overlay);
            }
            let _ = write!(
                b,
                "c{},{},{},{}{}{}",
                self.canvas_size.w,
                self.canvas_size.h,
                self.canvas_image_pos.x,
                self.canvas_image_pos.y,
                if self.canvas_mirror { 'm' } else { 'u' },
                if self.canvas_from_sheet { 's' } else { 'f' },
            );
        }

        if self.loop_count > 0 || self.instance_id != 0 {
            let _ = write!(
                b,
                "|{},{},{},{}",
                self.loop_count, self.rest_offset.x, self.rest_offset.y, self.instance_id
            );
        }

        if !self.image_layers.is_empty() || self.mask.is_some() {
            b.push_str("|L");
            for layer in &self.image_layers {
                for v in [
                    layer.box_.x,
                    layer.box_.y,
                    layer.box_.w,
                    layer.box_.h,
                    layer.image_size.w,
                    layer.image_size.h,
                    layer.image_pos.x,
                    layer.image_pos.y,
                    layer.opacity,
                ] {
                    num(b, v);
                }
                b.push(if layer.tile_x { 'x' } else { '-' });
                b.push(if layer.tile_y { 'y' } else { '-' });
                for f in &layer.filters {
                    let _ = write!(b, "{}:", f.kind as i32);
                    num(b, f.amount);
                    shadow_key(b, f, 8);
                }
                b.push(';');
            }
            if let Some(mask) = &self.mask {
                b.push('m');
                num(b, mask.inner_pct);
                num(b, mask.outer_pct);
            }
        }

        hash_hex(blob.as_bytes())
    }
}

/// `QByteArray::number(v, 'g', precision)`, near enough: `precision` significant digits, no
/// trailing zeros.
fn g(v: f64, precision: usize) -> String {
    if !v.is_finite() {
        return format!("{v}");
    }
    let rounded = format!("{:.*e}", precision.saturating_sub(1), v)
        .parse::<f64>()
        .unwrap_or(v);
    format!("{rounded}")
}

fn num(out: &mut String, v: f64) {
    out.push_str(&g(v, 8));
    out.push(',');
}

fn num_or_none(out: &mut String, v: Option<f64>) {
    match v {
        Some(v) => num(out, v),
        None => out.push_str("n,"),
    }
}

fn shadow_key(out: &mut String, f: &SpriteColorFilter, prec: usize) {
    if f.kind != SpriteFilterKind::DropShadow {
        return;
    }
    out.push('s');
    for v in [
        f.shadow_x,
        f.shadow_y,
        f.shadow_blur,
        f.shadow_rgba[0],
        f.shadow_rgba[1],
        f.shadow_rgba[2],
        f.shadow_rgba[3],
    ] {
        out.push_str(&g(v, prec));
        out.push('_');
    }
}

fn add_pose(b: &mut String, pose: &SpritePose) {
    for v in pose.matrix {
        num(b, v);
    }
    num_tail(b, pose.opacity);
    b.push('f');
    for f in &pose.filters {
        let _ = write!(b, "{}:{}", f.kind as i32, g(f.amount, 8));
        shadow_key(b, f, 8);
        b.push(',');
    }
    b.push('c');
    for (x, y) in &pose.clip {
        num(b, *x);
        num(b, *y);
    }
    b.push(';');
}

/// The opacity of a pose is written without the trailing comma, as in the C++ key.
fn num_tail(out: &mut String, v: f64) {
    out.push_str(&g(v, 8));
}

fn add_overlay(b: &mut String, o: &SpriteOverlay) {
    if o.behind {
        b.push('z');
    }
    b.push_str(&o.text);
    b.push('\x1f');
    b.push_str(&o.font_family);
    b.push('\x1f');
    num(b, o.font_px);
    for v in o.color {
        num(b, v);
    }
    num(b, o.letter_spacing_px);
    num(b, o.line_height_px);
    for v in [o.left, o.top, o.right, o.bottom, o.width, o.height] {
        num_or_none(b, v);
    }
    for v in o.matrix {
        num(b, v);
    }
    num(b, o.origin_x);
    num(b, if o.origin_x_percent { 1.0 } else { 0.0 });
    num(b, o.origin_y);
    num(b, if o.origin_y_percent { 1.0 } else { 0.0 });
    num(b, o.opacity);
    for s in &o.shadows {
        b.push(if s.inset { 'i' } else { 'o' });
        num(b, s.x);
        num(b, s.y);
        num(b, s.blur);
        num(b, s.spread);
        for v in s.rgba {
            num(b, v);
        }
    }
    for f in &o.filters {
        b.push('f');
        num(b, f.kind as i32 as f64);
        num(b, f.amount);
        if f.kind == SpriteFilterKind::DropShadow {
            num(b, f.shadow_x);
            num(b, f.shadow_y);
            num(b, f.shadow_blur);
            for v in f.shadow_rgba {
                num(b, v);
            }
        }
    }
    b.push(';');
}

fn hash_hex(bytes: &[u8]) -> String {
    let mut a: u64 = 0xcbf2_9ce4_8422_2325;
    let mut c: u64 = 0x8422_2325_cbf2_9ce4;
    for &byte in bytes {
        a = (a ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        c = (c ^ u64::from(byte))
            .wrapping_mul(0x0000_0100_0000_01b3)
            .rotate_left(5);
    }
    format!("{a:016x}{c:016x}")
}

/// How far the `drop-shadow()` functions of these filters reach out of the frame, in px.
#[must_use]
pub fn drop_shadow_reach(filters: &[SpriteColorFilter]) -> i32 {
    let mut reach = 0.0f64;
    for f in filters {
        if f.kind == SpriteFilterKind::DropShadow && f.shadow_rgba[3] > 0.01 {
            reach = reach.max(f.shadow_blur * 1.5 + f.shadow_x.abs().max(f.shadow_y.abs()));
        }
    }
    if reach.is_nan() || reach <= 0.0 {
        return 0;
    }
    #[allow(clippy::cast_possible_truncation)]
    {
        (reach.ceil().min(1024.0)) as i32
    }
}

/// How many pixels `pose` puts a `frame` sized picture outside of its box, on the worst side.
pub(crate) fn pose_reach(pose: &SpritePose, frame: Size) -> i32 {
    if pose.opacity <= 0.0 {
        return 0;
    }
    let [a, b, c, d, e, f] = pose.matrix;
    let (w, h) = (f64::from(frame.w), f64::from(frame.h));
    let mut reach: f64 = 0.0;
    for (x, y) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
        let (px, py) = (a * x + c * y + e, b * x + d * y + f);
        reach = reach.max(-px).max(px - w).max(-py).max(py - h);
    }
    // ignore rounding noise; `as` saturates
    (reach - 0.01).ceil().max(0.0) as i32
}

/// How many pixels an overlay reaches outside of a `frame` sized box, on the worst side. The size
/// of its text is an estimate (no font is loaded here).
pub(crate) fn overlay_reach(o: &SpriteOverlay, frame: Size) -> i32 {
    if o.opacity <= 0.0 {
        return 0;
    }
    let (box_w, box_h) = (f64::from(frame.w), f64::from(frame.h));
    let line_h = if o.line_height_px > 0.0 {
        o.line_height_px
    } else {
        o.font_px * 1.3
    };
    // an emoji is about a quarter wider than the font size
    let glyphs = o.text.chars().count() as f64;
    let w = o.width.unwrap_or(glyphs * o.font_px * 1.25);
    let h = o
        .height
        .unwrap_or(if o.text.is_empty() { 0.0 } else { line_h });
    let x = o
        .left
        .unwrap_or_else(|| o.right.map_or(0.0, |right| box_w - right - w));
    let y = o
        .top
        .unwrap_or_else(|| o.bottom.map_or(0.0, |bottom| box_h - bottom - h));
    let origin_x = x + if o.origin_x_percent {
        o.origin_x * w / 100.0
    } else {
        o.origin_x
    };
    let origin_y = y + if o.origin_y_percent {
        o.origin_y * h / 100.0
    } else {
        o.origin_y
    };
    let shadow = o.shadows.iter().filter(|s| !s.inset).fold(0.0f64, |m, s| {
        m.max(s.blur + s.spread + s.x.abs().max(s.y.abs()))
    });
    let [a, b, c, d, e, f] = o.matrix;
    let mut reach: f64 = 0.0;
    for (cx, cy) in [(x, y), (x + w, y), (x, y + h), (x + w, y + h)] {
        let (dx, dy) = (cx - origin_x, cy - origin_y);
        let px = a * dx + c * dy + e + origin_x;
        let py = b * dx + d * dy + f + origin_y;
        reach = reach.max(-px).max(px - box_w).max(-py).max(py - box_h);
    }
    if reach > 0.0 {
        reach += shadow;
    }
    (reach - 0.01).ceil().max(0.0) as i32
}
