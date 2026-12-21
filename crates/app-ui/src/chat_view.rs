// SPDX-License-Identifier: MIT
//! WP-004 spike: a virtualised chat view shaped by `cosmic-text`, with selection and animated
//! emote placeholders. Throwaway code: the real view is WP-203.

use std::collections::HashMap;

use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache};
use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, Sense, TextureHandle, pos2, vec2};

const ROW: f32 = 22.0;
const EMOTE: f32 = 18.0;
const EMOTE_STEP: f32 = EMOTE + 3.0;
/// Space between the text and the first emote.
const EMOTE_GAP: f32 = 6.0;
/// Sample names for the placeholders, repeated along a row.
const NAMES: [&str; 4] = ["PepeLaugh", "OverRustle", "DANKMEMES", "Klappa"];

// A selection position is a byte offset into the text. Past its end, each emote counts as one
// more position.

/// The position under `x`, measured in points from the left edge of the row.
fn position(line: &Line, x: f32, scale: f32, len: usize, emotes: usize) -> usize {
    if x > line.width {
        let n = ((x - line.width - EMOTE_GAP) / EMOTE_STEP).round().max(0.0) as usize;
        len + n.min(emotes)
    } else {
        line.buffer
            .hit(x * scale, ROW * scale / 2.0)
            .map_or(0, |c| c.index)
    }
}

/// The copied form of positions `from..to`. As in C++, an emote copies as its name and a space.
fn copied(text: &str, from: usize, to: usize) -> String {
    let len = text.len();
    let mut out = text
        .get(from.min(len)..to.min(len))
        .unwrap_or("")
        .to_owned();
    let emotes = from.saturating_sub(len)..to.saturating_sub(len);
    if !emotes.is_empty() && from < len {
        out.push(' ');
    }
    for e in emotes {
        out.push_str(NAMES[e % NAMES.len()]);
        out.push(' ');
    }
    out
}

struct Line {
    buffer: Buffer,
    texture: TextureHandle,
    width: f32,
}

/// Messages, their cached textures and the current selection.
pub(crate) struct ChatView {
    fonts: FontSystem,
    swash: SwashCache,
    messages: Vec<String>,
    cache: HashMap<usize, Line>,
    scale: f32,
    /// (message, byte offset) of where the drag started and where it is now.
    selection: Option<((usize, usize), (usize, usize))>,
    pub(crate) emotes: usize,
}

impl ChatView {
    pub(crate) fn new() -> Self {
        let samples = [
            "PepeLaugh he doesn't know",
            "mixed scripts: héllo 日本語 한국어 العربية",
            "colour emoji: 😂 👍🏽 👨‍👩‍👧 🇸🇪",
        ];
        Self {
            fonts: FontSystem::new(),
            swash: SwashCache::new(),
            messages: (0..500)
                .map(|i| format!("user{}: {} #{i}", i % 37, samples[i % samples.len()]))
                .collect(),
            cache: HashMap::new(),
            scale: 1.0,
            selection: None,
            emotes: 10,
        }
    }

    pub(crate) fn push(&mut self, message: String) {
        self.messages.push(message);
    }

    fn rasterize(&mut self, ctx: &egui::Context, index: usize) -> Line {
        let s = self.scale;
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(14.0 * s, ROW * s));
        buffer.set_size(&mut self.fonts, None, Some(ROW * s));
        let text = self.messages.get(index).map_or("", String::as_str);
        buffer.set_text(
            &mut self.fonts,
            text,
            &Attrs::new(),
            Shaping::Advanced,
            None,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = buffer.layout_runs().map(|r| r.line_w).fold(1.0, f32::max);
        let size = [width.ceil() as usize + 2, (ROW * s).ceil() as usize];
        let mut image = ColorImage::filled(size, Color32::TRANSPARENT);
        let ink = Color::rgb(0xdd, 0xdd, 0xdd);
        buffer.draw(&mut self.fonts, &mut self.swash, ink, |x, y, w, h, c| {
            for py in y..y + h as i32 {
                for px in x..x + w as i32 {
                    let (Ok(px), Ok(py)) = (usize::try_from(px), usize::try_from(py)) else {
                        continue;
                    };
                    if px < size[0] && py < size[1] && c.a() > 0 {
                        image.pixels[py * size[0] + px] =
                            Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), c.a());
                    }
                }
            }
        });
        let texture = ctx.load_texture("line", image, egui::TextureOptions::LINEAR);
        Line {
            buffer,
            texture,
            width: size[0] as f32 / s,
        }
    }

    /// The selected text, one message per line.
    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection?;
        let (start, end) = (a.min(b), a.max(b));
        let lines: Vec<String> = (start.0..=end.0)
            .filter_map(|i| {
                let text = self.messages.get(i)?;
                let from = if i == start.0 { start.1 } else { 0 };
                let to = if i == end.0 {
                    end.1
                } else {
                    text.len() + self.emotes
                };
                Some(copied(text, from, to))
            })
            .collect();
        (start != end).then(|| lines.join("\n"))
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        let scale = ui.ctx().pixels_per_point();
        if (scale - self.scale).abs() > f32::EPSILON {
            self.scale = scale;
            self.cache.clear();
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        let total = self.messages.len();
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .stick_to_bottom(true)
            .scroll_source(
                egui::scroll_area::ScrollSource::SCROLL_BAR
                    | egui::scroll_area::ScrollSource::MOUSE_WHEEL,
            )
            .show_rows(ui, ROW, total, |ui, rows| {
                let area = vec2(ui.available_width(), ROW * rows.len() as f32);
                let (rect, response) = ui.allocate_exact_size(area, Sense::click_and_drag());
                // Keep only what is on screen, so memory stays bounded.
                self.cache.retain(|i, _| rows.contains(i));
                for i in rows.clone() {
                    if !self.cache.contains_key(&i) {
                        let line = self.rasterize(ui.ctx(), i);
                        self.cache.insert(i, line);
                    }
                }
                let top = |i: usize| rect.top() + (i - rows.start) as f32 * ROW;
                if let Some(pointer) = response.interact_pointer_pos() {
                    let row = ((pointer.y - rect.top()) / ROW).max(0.0) as usize;
                    let i = (rows.start + row).min(rows.end.saturating_sub(1));
                    let at_point = |i: usize, x: f32| {
                        let line = self.cache.get(&i)?;
                        let len = self.messages.get(i)?.len();
                        let x = x - rect.left();
                        Some((i, position(line, x, scale, len, self.emotes)))
                    };
                    if let Some(at) = at_point(i, pointer.x) {
                        if response.drag_started() || response.clicked() {
                            // `drag_started` fires after the pointer moved: use the press origin.
                            let anchor =
                                ui.input(|input| input.pointer.press_origin())
                                    .and_then(|origin| {
                                        let row = ((origin.y - rect.top()) / ROW).max(0.0) as usize;
                                        let j = (rows.start + row).min(rows.end.saturating_sub(1));
                                        at_point(j, origin.x)
                                    });
                            self.selection = Some((anchor.unwrap_or(at), at));
                        } else if let Some((_, head)) = &mut self.selection {
                            *head = at;
                        }
                        response.request_focus();
                    }
                }
                let time = ui.input(|input| input.time);
                let painter = ui.painter();
                for i in rows.clone() {
                    let Some(line) = self.cache.get(&i) else {
                        continue;
                    };
                    let origin = pos2(rect.left(), top(i));
                    if let Some((a, b)) = self.selection {
                        let (start, end) = (a.min(b), a.max(b));
                        if (start.0..=end.0).contains(&i) {
                            let len = self.messages.get(i).map_or(0, String::len);
                            let from = if i == start.0 { start.1 } else { 0 };
                            let to = if i == end.0 { end.1 } else { len + self.emotes };
                            for run in line.buffer.layout_runs() {
                                // One rectangle per glyph, so right-to-left runs highlight too.
                                for g in run.glyphs {
                                    if g.start >= from && g.end <= to {
                                        let min = origin + vec2(g.x / scale, 0.0);
                                        painter.rect_filled(
                                            Rect::from_min_size(min, vec2(g.w / scale, ROW)),
                                            0.0,
                                            Color32::from_rgb(40, 70, 120),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    let size = vec2(line.width, ROW);
                    painter.image(
                        line.texture.id(),
                        Rect::from_min_size(origin, size),
                        uv,
                        Color32::WHITE,
                    );
                    for e in 0..self.emotes {
                        let x = line.width + EMOTE_GAP + e as f32 * EMOTE_STEP;
                        let len = self.messages.get(i).map_or(0, String::len);
                        let selected = self.selection.is_some_and(|(a, b)| {
                            let here = (i, len + e);
                            a.min(b) <= here && here < a.max(b)
                        });
                        if selected {
                            painter.rect_filled(
                                Rect::from_min_size(origin + vec2(x, 0.0), vec2(EMOTE_STEP, ROW)),
                                0.0,
                                Color32::from_rgb(40, 70, 120),
                            );
                        }
                        let phase = ((time * 2.0 + e as f64 * 0.13).fract()) as f32;
                        let centre = origin + vec2(x + EMOTE / 2.0, ROW / 2.0);
                        painter.circle_filled(
                            centre,
                            EMOTE / 4.0 * (1.0 + phase),
                            egui::ecolor::Hsva::new(phase, 0.7, 0.9, 1.0),
                        );
                    }
                }
                if response.has_focus()
                    && ui.input(|input| input.events.contains(&egui::Event::Copy))
                    && let Some(text) = self.selected_text()
                {
                    ui.ctx().copy_text(text);
                }
                if self.emotes > 0 {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(16));
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::copied;

    #[test]
    fn emotes_copy_as_names() {
        assert_eq!(copied("a: hi", 0, 7), "a: hi PepeLaugh OverRustle ");
        assert_eq!(copied("a: hi", 6, 7), "OverRustle ");
        assert_eq!(copied("a: hi", 3, 5), "hi");
    }
}
