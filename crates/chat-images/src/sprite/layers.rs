// SPDX-License-Identifier: MIT
//! Image layers and the radial mask (C++ `composeImageLayers`): the emote's box drawn from several
//! copies of one image.

use emote_css::{RectF, SpriteImageLayer, SpriteSheetSpec};

use super::{Raster, dim, draw_affine, filter_raster};
use crate::bitmap::Bitmap;

/// The largest box (in pixels) a single layer is drawn into; the size comes from a stylesheet.
const MAX_LAYER_PIXELS: usize = 16 << 20;

/// The layer on its own: its box, with the image repeated in it. `source` is premultiplied.
fn render_layer(source: &Raster, layer: &SpriteImageLayer, drawn: (f64, f64)) -> Option<Raster> {
    let box_w = (layer.box_.w.round() as i64).max(1);
    let box_h = (layer.box_.h.round() as i64).max(1);
    if usize::try_from(box_w)
        .ok()?
        .checked_mul(usize::try_from(box_h).ok()?)?
        > MAX_LAYER_PIXELS
    {
        tracing::warn!(
            box_w,
            box_h,
            "sprite sheet: image layer is too big and is left out"
        );
        return None;
    }
    let (box_w, box_h) = (box_w as usize, box_h as usize);
    let (w, h) = drawn;

    // The tile as a picture of its own, at whole pixels (what the C++ brush path does).
    let tile_w = (w.round() as i64).clamp(1, 1 << 14) as usize;
    let tile_h = (h.round() as i64).clamp(1, 1 << 14) as usize;
    let tile = if (tile_w, tile_h) == (source.w, source.h) {
        source.clone()
    } else {
        let bitmap = Bitmap::new(source.w as u32, source.h as u32, source.data.clone())?;
        let scaled = bitmap.scaled(tile_w as u32, tile_h as u32)?;
        Raster {
            w: tile_w,
            h: tile_h,
            data: scaled.data().to_vec(),
        }
    };

    // first copy that touches the box, going left / up from the position when the image repeats
    let mut start_x = layer.image_pos.x;
    let mut start_y = layer.image_pos.y;
    if layer.tile_x {
        start_x -= (start_x / w).ceil() * w;
        if start_x > 0.0 {
            start_x -= w;
        }
    }
    if layer.tile_y {
        start_y -= (start_y / h).ceil() * h;
        if start_y > 0.0 {
            start_y -= h;
        }
    }
    if !start_x.is_finite() || !start_y.is_finite() {
        return None;
    }

    let mut out = Raster::transparent(box_w, box_h);
    if layer.tile_x || layer.tile_y {
        // repeated by index, so a tiny picture over a big box costs one pass over the box
        let (sx, sy) = (start_x.round() as i64, start_y.round() as i64);
        for y in 0..box_h {
            let ty = y as i64 - sy;
            let ty = if layer.tile_y {
                ty.rem_euclid(tile_h as i64)
            } else if (0..tile_h as i64).contains(&ty) {
                ty
            } else {
                continue;
            };
            for x in 0..box_w {
                let tx = x as i64 - sx;
                let tx = if layer.tile_x {
                    tx.rem_euclid(tile_w as i64)
                } else if (0..tile_w as i64).contains(&tx) {
                    tx
                } else {
                    continue;
                };
                out.set(x, y, tile.px(tx as usize, ty as usize));
            }
        }
    } else {
        // one copy, at its exact (fractional) place and size
        let matrix = [
            w / tile.w as f64,
            0.0,
            0.0,
            h / tile.h as f64,
            start_x,
            start_y,
        ];
        draw_affine(&mut out, &tile, matrix, 1.0);
    }
    Some(out)
}

/// Draws `image` (one frame of the emote's image, straight pixels) into every layer of
/// `spec.image_layers`, in order, and applies `spec.mask`. The result is `spec.frame_size` big,
/// straight pixels.
pub(super) fn compose_image_layers(image: &Raster, spec: &SpriteSheetSpec) -> Raster {
    let (w, h) = (dim(spec.frame_size.w), dim(spec.frame_size.h));
    let mut canvas = Raster::transparent(w, h);
    if image.w == 0 || image.h == 0 || w == 0 || h == 0 {
        return canvas;
    }
    let source = image.clone().premultiplied();
    let canvas_rect = RectF {
        x: 0.0,
        y: 0.0,
        w: w as f64,
        h: h as f64,
    };

    for layer in &spec.image_layers {
        // what the layer's box shows of the emote's box
        let vis_w = (layer.box_.x + layer.box_.w).min(canvas_rect.w) - layer.box_.x.max(0.0);
        let vis_h = (layer.box_.y + layer.box_.h).min(canvas_rect.h) - layer.box_.y.max(0.0);
        if vis_w < 0.5 || vis_h < 0.5 {
            continue;
        }
        let drawn = if layer.image_size.is_empty() {
            (source.w as f64, source.h as f64)
        } else {
            (layer.image_size.w, layer.image_size.h)
        };
        if drawn.0 < 0.5 || drawn.1 < 0.5 || !drawn.0.is_finite() || !drawn.1.is_finite() {
            continue;
        }
        let Some(mut rendered) = render_layer(&source, layer, drawn) else {
            continue;
        };
        if !layer.filters.is_empty() {
            rendered = filter_raster(&rendered.straightened(), &layer.filters).premultiplied();
        }
        // clipped to the emote's box by the canvas; the opacity is the layer's
        draw_affine(
            &mut canvas,
            &rendered,
            [1.0, 0.0, 0.0, 1.0, layer.box_.x, layer.box_.y],
            layer.opacity,
        );
    }

    let mut out = canvas.straightened();
    if let Some(mask) = spec.mask {
        // radial-gradient(...): an ellipse around the middle that reaches the farthest corner,
        // i.e. the closest-side ellipse times sqrt(2)
        let (wf, hf) = (w as f64, h as f64);
        let rx = wf / 2.0 * std::f64::consts::SQRT_2;
        let ry = hf / 2.0 * std::f64::consts::SQRT_2;
        let a = mask.inner_pct / 100.0;
        let b = (a + 1e-6).max(mask.outer_pct / 100.0);
        for y in 0..h {
            let dy = (y as f64 + 0.5 - hf / 2.0) / ry;
            for x in 0..w {
                let dx = (x as f64 + 0.5 - wf / 2.0) / rx;
                let d = (dx * dx + dy * dy).sqrt();
                let k = if d <= a {
                    1.0
                } else if d >= b {
                    0.0
                } else {
                    (b - d) / (b - a)
                };
                let at = (y * w + x) * 4 + 3;
                out.data[at] = (f64::from(out.data[at]) * k).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Draws `image` into every layer of `spec.image_layers` and applies the mask (C++
/// `composeImageLayers`). The result is `spec.frame_size` big. `None` if that size is not
/// valid.
#[must_use]
pub fn compose_image_layers_bitmap(image: &Bitmap, spec: &SpriteSheetSpec) -> Option<Bitmap> {
    compose_image_layers(&Raster::from_bitmap(image), spec).into_bitmap()
}
