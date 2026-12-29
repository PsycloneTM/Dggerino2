// SPDX-License-Identifier: MIT
//! Names in the paints of 7TV (`src/providers/seventv/paints/`). GPUI draws text in one colour,
//! so the name is drawn into a picture first, which is kept as long as it is in use.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chat_images::Bitmap;
use chat_model::color::Rgba;
use emote_providers::seventv::paints::{Paint, PaintKind, PaintShadow, PaintStop};
use gpui::{
    App, Bounds, Font, Pixels, ShapedLine, SharedString, TextAlign, TextRun, Window, point, px,
    size,
};

use crate::{channel_view::color, images::RenderCache, overlay_text};

/// Pictures of names that weren't painted for this long are dropped.
const UNUSED_LIFETIME: Duration = Duration::from_secs(30);
/// How many there may be before the unused ones are looked for.
const KEPT: usize = 256;

/// The settings of the shadows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Shadows {
    /// `/misc/displaySevenTVPaintShadows`.
    pub(crate) shown: bool,
    /// `/misc/largeSevenTVPaintShadows`.
    pub(crate) large: bool,
}

/// How to draw a name.
pub(crate) struct Name<'a> {
    pub(crate) text: &'a SharedString,
    pub(crate) font: &'a Font,
    pub(crate) font_size: f32,
    pub(crate) area: Bounds<Pixels>,
    /// The user's own colour.
    pub(crate) base: Rgba,
    /// The colour of a colon after the name.
    pub(crate) colon: Rgba,
    pub(crate) scale: f32,
}

/// What a name looks like.
pub(crate) struct Look<'a> {
    pub(crate) paint: &'a Paint,
    /// The picture of the paint, if it has one and it is loaded.
    pub(crate) picture: Option<Arc<Bitmap>>,
    pub(crate) shadows: Shadows,
}

#[derive(PartialEq, Eq, Hash)]
struct Key {
    name: String,
    family: SharedString,
    paint: String,
    /// The address of the frame, which the entry keeps alive.
    picture: usize,
    /// Weight, font size, width, height and how the picture is scaled.
    numbers: [u32; 5],
    base: Rgba,
    shadows: Shadows,
}

struct Drawn {
    picture: Option<Arc<Bitmap>>,
    bitmap: Arc<Bitmap>,
    used: Instant,
}

thread_local! {
    static DRAWN: RefCell<HashMap<Key, Drawn>> = RefCell::new(HashMap::new());
}

/// Paints the name. Returns false while the fonts aren't loaded yet.
pub(crate) fn paint(
    name: &Name<'_>,
    look: &Look<'_>,
    rendered: &mut RenderCache,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let (text, has_colon) = match name.text.strip_suffix(':') {
        Some(text) => (SharedString::from(text.to_owned()), true),
        None => (name.text.clone(), false),
    };
    let device = window.scale_factor();
    let line = shape(&text, name, name.base, window);
    let height = f32::from(name.area.size.height);
    let ascent = f32::from(line.ascent);
    let text_height = ascent + f32::from(line.descent);
    let top = (height - text_height) / 2.0;
    let weight = name.font.weight.0 as u16;
    let picture = look.picture.as_ref();
    let dimensions = [
        (f32::from(name.area.size.width) * device).ceil() as usize,
        (height * device).ceil() as usize,
    ];
    let key = Key {
        name: text.to_string(),
        family: name.font.family.clone(),
        paint: look.paint.id.clone(),
        picture: picture.map_or(0, |picture| Arc::as_ptr(picture) as usize),
        numbers: [
            weight.into(),
            (name.font_size * device).to_bits(),
            dimensions[0] as u32,
            dimensions[1] as u32,
            name.scale.to_bits(),
        ],
        base: name.base,
        shadows: look.shadows,
    };
    let bitmap = DRAWN.with_borrow_mut(|drawn| {
        if let Some(found) = drawn.get_mut(&key) {
            found.used = Instant::now();
            return Some(found.bitmap.clone());
        }
        let mask = overlay_text::mask(
            &text,
            (
                &name.font.family,
                weight,
                f64::from(name.font_size * device),
            ),
            (dimensions[0], dimensions[1]),
            (0.0, f64::from((top + ascent) * device).round()),
        )?;
        let area = Area {
            top: top * device,
            width: f32::from(line.width()) * device,
            height: text_height * device,
        };
        let mut layer = Layer::filled(&mask, dimensions, |x, y| {
            let picture = picture.map(|picture| &**picture);
            fill_color(&look.paint.kind, picture, name.base, &area, x, y)
        });
        if look.shadows.shown {
            for shadow in &look.paint.shadows {
                layer.add_shadow(shadow, look.shadows.large, name.scale, device);
            }
        }
        let bitmap = Arc::new(layer.into_bitmap()?);
        if drawn.len() >= KEPT {
            drawn.retain(|_, drawn| drawn.used.elapsed() < UNUSED_LIFETIME);
        }
        let entry = Drawn {
            picture: picture.cloned(),
            bitmap: bitmap.clone(),
            used: Instant::now(),
        };
        debug_assert_eq!(entry.picture.is_some(), key.picture != 0);
        drawn.insert(key, entry);
        Some(bitmap)
    });
    let Some(bitmap) = bitmap else {
        return false;
    };
    let snapped = |value: Pixels| px((f32::from(value) * device).round() / device);
    let at = point(snapped(name.area.origin.x), snapped(name.area.origin.y));
    let shown = size(
        px(bitmap.width() as f32 / device),
        px(bitmap.height() as f32 / device),
    );
    if let Some(data) = rendered.get(bitmap) {
        let area = Bounds::new(at, shown);
        if let Err(error) = window.paint_image(area, area, Default::default(), data, 0, false) {
            tracing::warn!(%error, "could not paint a name");
        }
    }
    if has_colon {
        let colon = shape(&":".into(), name, name.colon, window);
        let at = point(name.area.origin.x + line.width(), name.area.origin.y);
        let high = name.area.size.height;
        if let Err(error) = colon.paint(at, high, TextAlign::Left, None, window, cx) {
            tracing::warn!(%error, "could not paint text");
        }
    }
    true
}

fn shape(text: &SharedString, name: &Name<'_>, ink: Rgba, window: &Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: name.font.clone(),
        color: color(ink).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let system = window.text_system();
    system.shape_line(text.clone(), px(name.font_size), &[run], None)
}

/// Where the name is in the picture. It starts at the left.
struct Area {
    top: f32,
    width: f32,
    height: f32,
}

type Channels = [f32; 3];

fn channels(color: Rgba) -> Channels {
    [color.r, color.g, color.b].map(|channel| f32::from(channel) / 255.0)
}

/// `Paint::overlayColors`.
fn over(base: Channels, color: Rgba) -> Channels {
    let alpha = f32::from(color.a) / 255.0;
    let top = channels(color);
    std::array::from_fn(|i| base[i] + (top[i] - base[i]) * alpha)
}

/// The colour of a gradient at `at`, where 0 is its start and 1 its end.
fn gradient(stops: &[PaintStop], repeat: bool, base: Rgba, at: f64) -> Channels {
    let base = channels(base);
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else {
        return base;
    };
    let length = last.position - first.position;
    let at = if repeat && length > 0.0 {
        first.position + at.rem_euclid(1.0) * length
    } else {
        at
    };
    let next = stops.iter().position(|stop| stop.position > at);
    match next {
        Some(0) => over(base, first.color),
        None => over(base, last.color),
        Some(next) => {
            let (from, to) = (&stops[next - 1], &stops[next]);
            let mix = ((at - from.position) / (to.position - from.position)) as f32;
            let (from, to) = (over(base, from.color), over(base, to.color));
            std::array::from_fn(|i| from[i] + (to[i] - from[i]) * mix)
        }
    }
}

/// The colour of a paint in the middle of the pixel (`x`, `y`) (`Paint::asBrush`).
fn fill_color(
    kind: &PaintKind,
    picture: Option<&Bitmap>,
    base: Rgba,
    area: &Area,
    x: usize,
    y: usize,
) -> Channels {
    let (width, height) = (f64::from(area.width), f64::from(area.height));
    // from the middle of the name
    let left = x as f64 + 0.5;
    let top = y as f64 + 0.5 - f64::from(area.top);
    let (dx, dy) = (left - width / 2.0, top - height / 2.0);
    match kind {
        PaintKind::Linear {
            angle,
            repeat,
            stops,
        } => {
            let (sin, cos) = angle.to_radians().sin_cos();
            // The line ends beside the corners that it points to.
            let (right, down) = match (angle / 90.0) as i64 % 4 {
                1 => (1.0, 1.0),
                2 => (-1.0, 1.0),
                3 => (-1.0, -1.0),
                _ => (1.0, -1.0),
            };
            let half = right * width / 2.0 * sin - down * height / 2.0 * cos;
            let along = dx * sin - dy * cos;
            let mut at = if half == 0.0 {
                1.0
            } else {
                (along / half + 1.0) / 2.0
            };
            if *repeat && let (Some(first), Some(last)) = (stops.first(), stops.last()) {
                at = (at - first.position) / (last.position - first.position).max(1e-9);
            }
            gradient(stops, *repeat, base, at)
        }
        PaintKind::Radial { repeat, stops } => {
            let mut radius = width.max(height) / 2.0;
            if *repeat {
                radius *= stops.last().map_or(1.0, |stop| stop.position);
            }
            gradient(stops, *repeat, base, dx.hypot(dy) / radius.max(1e-9))
        }
        PaintKind::Image(_) => {
            let own = channels(base);
            let Some(picture) = picture.filter(|picture| !picture.is_empty()) else {
                return own;
            };
            let place = |at: f64, room: f64, pixels: u32| {
                let place = at.clamp(0.0, room) / room.max(1.0) * f64::from(pixels);
                (place as usize).min(pixels as usize - 1)
            };
            let column = place(left, width, picture.width());
            let row = place(top, height, picture.height());
            let start = (row * picture.width() as usize + column) * 4;
            let Some(pixel) = picture.data().get(start..start + 4) else {
                return own;
            };
            // the picture's colours are multiplied with their alpha already
            let rest = 1.0 - f32::from(pixel[3]) / 255.0;
            std::array::from_fn(|i| f32::from(pixel[i]) / 255.0 + own[i] * rest)
        }
    }
}

/// A picture whose colours are multiplied with their alpha.
struct Layer {
    width: usize,
    height: usize,
    pixels: Vec<[f32; 4]>,
}

impl Layer {
    fn filled(
        mask: &[u8],
        [width, height]: [usize; 2],
        fill: impl Fn(usize, usize) -> Channels,
    ) -> Self {
        let pixels = mask.iter().enumerate().map(|(index, covered)| {
            if *covered == 0 {
                return [0.0; 4];
            }
            let alpha = f32::from(*covered) / 255.0;
            let [r, g, b] = fill(index % width, index / width);
            [r * alpha, g * alpha, b * alpha, alpha]
        });
        Self {
            width,
            height,
            pixels: pixels.collect(),
        }
    }

    /// Puts the shadow of what is there behind it (`QPixmapDropShadowFilter`).
    fn add_shadow(&mut self, shadow: &PaintShadow, large: bool, scale: f32, device: f32) {
        if shadow.radius <= 0.0 {
            return;
        }
        let scale = f64::from(scale);
        // the extension of 7TV shows them about this large
        let factor = if large { 3.0 } else { 1.0 };
        let radius = shadow.radius * factor * scale / f64::from(device);
        let (right, down) = (shadow.offset.0 * scale, shadow.offset.1 * scale);
        let (right, down) = (right.round() as isize, down.round() as isize);
        let mut alphas = vec![0.0; self.pixels.len()];
        for y in 0..self.height {
            for x in 0..self.width {
                let from = (x.checked_add_signed(-right)).zip(y.checked_add_signed(-down));
                if let Some((x0, y0)) = from
                    && x0 < self.width
                    && y0 < self.height
                {
                    alphas[y * self.width + x] = self.pixels[y0 * self.width + x0][3];
                }
            }
        }
        blur(&mut alphas, self.width, radius);
        let ink = channels(shadow.color);
        let strength = f32::from(shadow.color.a) / 255.0;
        for (pixel, alpha) in self.pixels.iter_mut().zip(alphas) {
            let behind = alpha * strength * (1.0 - pixel[3]);
            for (channel, ink) in pixel.iter_mut().zip(ink) {
                *channel += ink * behind;
            }
            pixel[3] += behind;
        }
    }

    fn into_bitmap(self) -> Option<Bitmap> {
        let bytes = self.pixels.iter().flatten();
        let bytes = bytes.map(|channel| (channel * 255.0).round().clamp(0.0, 255.0) as u8);
        let (width, height) = (self.width.try_into().ok()?, self.height.try_into().ok()?);
        Bitmap::new(width, height, bytes.collect())
    }
}

/// The fast blur of Qt (`expblur`): every pixel fades out over `radius` in all four directions.
fn blur(values: &mut [f32], width: usize, radius: f64) {
    let length = values.len();
    if width == 0 || radius <= 0.0 {
        return;
    }
    // so much that after `radius` pixels two of 255 are left
    let keep = 1.0 - (2.0_f64 / 255.0).powf(1.0 / radius) as f32;
    let mut fade = |indices: &mut dyn Iterator<Item = usize>| {
        let mut last = 0.0;
        for index in indices {
            last += (values[index] - last) * keep;
            values[index] = last;
        }
    };
    let there_and_back = |start: usize, step: usize, count: usize| {
        let there = (0..count).map(move |index| start + index * step);
        there.clone().chain(there.rev().skip(1))
    };
    let height = length / width;
    for row in 0..height {
        fade(&mut there_and_back(row * width, 1, width));
    }
    for column in 0..width {
        fade(&mut there_and_back(column, width, height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Rgba = Rgba::new(255, 0, 0, 255);
    const BLUE: Rgba = Rgba::new(0, 0, 255, 255);
    const AREA: Area = Area {
        top: 0.0,
        width: 100.0,
        height: 20.0,
    };

    fn stops(colors: [(f64, Rgba); 2]) -> Vec<PaintStop> {
        let stops = colors.map(|(position, color)| PaintStop { position, color });
        stops.to_vec()
    }

    fn linear(angle: f64, repeat: bool, colors: [(f64, Rgba); 2]) -> PaintKind {
        let stops = stops(colors);
        PaintKind::Linear {
            angle,
            repeat,
            stops,
        }
    }

    fn at(kind: &PaintKind, x: usize, y: usize) -> [u8; 3] {
        let color = fill_color(kind, None, Rgba::new(0, 255, 0, 255), &AREA, x, y);
        color.map(|channel| (channel * 255.0).round() as u8)
    }

    #[test]
    fn a_line_goes_in_its_direction() {
        let colors = [(0.0, RED), (1.0, BLUE)];
        let right = linear(90.0, false, colors);
        assert_eq!(at(&right, 0, 0), [254, 0, 1]);
        assert_eq!(at(&right, 99, 19), [1, 0, 254]);
        assert_eq!(at(&right, 50, 0), at(&right, 50, 19));
        let left = linear(270.0, false, colors);
        assert_eq!(at(&left, 0, 0), [1, 0, 254]);
        // 0 is up
        let up = linear(0.0, false, colors);
        assert_eq!(at(&up, 3, 0), at(&up, 90, 0));
        assert!(at(&up, 0, 0)[2] > 240 && at(&up, 0, 19)[0] > 240);
        let corner = linear(135.0, false, colors);
        assert!(at(&corner, 0, 0)[0] > 250 && at(&corner, 99, 19)[2] > 250);
    }

    #[test]
    fn colors_repeat_and_let_the_own_color_through() {
        let repeated = linear(90.0, true, [(0.0, RED), (0.1, BLUE)]);
        assert_eq!(at(&repeated, 2, 0), at(&repeated, 12, 0));
        assert_ne!(at(&repeated, 2, 0), at(&repeated, 8, 0));
        let once = linear(90.0, false, [(0.0, RED), (0.1, BLUE)]);
        assert_eq!(at(&once, 50, 0), [0, 0, 255]);
        let clear = Rgba::new(255, 0, 0, 0);
        assert_eq!(
            at(&linear(90.0, false, [(0.0, clear), (1.0, clear)]), 5, 5),
            [0, 255, 0]
        );
        let round = PaintKind::Radial {
            repeat: false,
            stops: stops([(0.0, RED), (1.0, BLUE)]),
        };
        assert!(at(&round, 50, 10)[0] > 245 && at(&round, 0, 10)[2] > 245);
    }

    #[test]
    fn a_shadow_is_behind_and_beside() {
        let mut mask = vec![0; 20 * 20];
        mask[10 * 20 + 5] = 255;
        let mut layer = Layer::filled(&mask, [20, 20], |_, _| [1.0, 0.0, 0.0]);
        let shadow = PaintShadow {
            offset: (4.0, 0.0),
            radius: 1.0,
            color: BLUE,
        };
        layer.add_shadow(&shadow, false, 1.0, 1.0);
        assert_eq!(layer.pixels[10 * 20 + 5], [1.0, 0.0, 0.0, 1.0]);
        let shade = layer.pixels[10 * 20 + 9];
        assert!(shade[2] > 0.9 && shade[0] == 0.0);
        assert!(layer.pixels[19][3] < 0.01);
        let bitmap = layer.into_bitmap().unwrap();
        assert_eq!(bitmap.size(), (20, 20));
    }
}
