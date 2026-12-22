// SPDX-License-Identifier: MIT
//! The message list: lays out only what is visible and paints it.
//!
//! Ported from `src/widgets/helper/ChannelView.cpp`. So far text, images (animated too), scrolling,
//! selection with copying, clicking web links, and tooltips on emotes and badges.

use std::{
    collections::VecDeque,
    sync::Arc,
    time::{Duration, Instant},
};

use chat_layout::{
    ElementSettings, ElementShape, ImageSource, LayoutConfig, LayoutContext, MessageLayout, Paint,
    Point as LayoutPoint, message_layout::HideSettings,
};
use chat_model::{
    color::Rgba,
    common::CopyMode,
    element_flags::MessageElementFlags as Flags,
    flags::MessageFlags,
    font_style::FontStyle,
    message::Message,
    selection::{Selection, SelectionItem},
};
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClipboardItem, Context, DispatchPhase, FocusHandle, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, ScrollEvent, SharedString, TextAlign,
    TextRun, Window, canvas, div, fill, point, px, size,
};

use crate::{
    fonts::{FontSettings, GpuiMeasurer},
    images::{PaintImage, RenderCache},
    scrollbar::Scrollbar,
    theme::Theme,
};

const SCROLLBAR_WIDTH: f32 = 16.0;
const THUMB_WIDTH: f32 = 4.0;
/// Pixels per wheel line.
const WHEEL_LINE: f32 = 20.0;

/// How long painting took since the last [`ChannelView::take_paint_stats`].
#[derive(Debug, Clone, Copy, Default)]
pub struct PaintStats {
    /// Frames painted.
    pub frames: u32,
    /// The time spent on all of them.
    pub total: Duration,
    /// The slowest one.
    pub slowest: Duration,
}

/// The text of a tooltip given as the small HTML subset of the emote manifests.
fn tooltip_lines(tooltip: &str) -> Vec<String> {
    tooltip
        .replace("<br>", "\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        // Last, so that an escaped entity stays text.
        .replace("&amp;", "&")
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Paints `image` into `rect`, the room it takes in the layout. Its margins reach beyond that.
fn paint_picture<Img: PaintImage>(
    image: &Img,
    rect: Bounds<Pixels>,
    rendered: &mut RenderCache,
    window: &mut Window,
) {
    let Some(data) = image
        .current_bitmap()
        .and_then(|bitmap| rendered.get(bitmap))
    else {
        return;
    };
    // The margins are scaled as the image is.
    let margins = image.margins();
    let (width, height) = image.layout_size();
    let rect_width = f64::from(f32::from(rect.size.width));
    let rect_height = f64::from(f32::from(rect.size.height));
    let kx = if width > 0.0 { rect_width / width } else { 1.0 };
    let ky = if height > 0.0 {
        rect_height / height
    } else {
        1.0
    };
    let corner = point(
        px((margins.left * kx) as f32),
        px((margins.top * ky) as f32),
    );
    let area = Bounds::new(
        rect.origin - corner,
        size(
            px((rect_width + (margins.left + margins.right) * kx) as f32),
            px((rect_height + (margins.top + margins.bottom) * ky) as f32),
        ),
    );
    if let Err(error) = window.paint_image(area, area, Default::default(), data, 0, false) {
        tracing::warn!(%error, "could not paint an image");
    }
}

/// An image source for a view that draws no images yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoImages;

impl<Img, Set> ImageSource<Img, Set> for NoImages {
    fn pick(&self, _set: &Set, _scale: f32) -> Option<Img> {
        None
    }

    fn size(&self, _image: &Img) -> (f64, f64) {
        (0.0, 0.0)
    }
}

/// A scrolling list of messages.
pub struct ChannelView<Img, Set> {
    layouts: VecDeque<MessageLayout<Img, Set>>,
    limit: usize,
    scrollbar: Scrollbar<()>,
    images: Box<dyn ImageSource<Img, Set>>,
    theme: Theme,
    fonts: FontSettings,
    settings: ElementSettings,
    bounds: Bounds<Pixels>,
    rendered: RenderCache,
    /// The kinds of element shown.
    flags: Flags,
    /// The painted messages: index and top edge, relative to the view.
    rows: Vec<(usize, f64)>,
    selection: Selection,
    /// The left button went down in the view and is still held.
    selecting: bool,
    /// The link under the pointer when the button went down: message and element.
    pressed_link: Option<(usize, usize)>,
    over_link: bool,
    /// Raised to lay every message out again.
    generation: u64,
    /// An animated image was on screen at the last paint.
    animating: bool,
    /// The pointer, while it is over the view.
    pointer: Option<gpui::Point<Pixels>>,
    /// The emote or badge the tooltip was last painted for: message and element.
    hovered: Option<(usize, usize)>,
    stats: PaintStats,
    focus: Option<FocusHandle>,
}

/// Chat is untrusted, so a click opens only web addresses.
fn is_web_url(url: &str) -> bool {
    let url = url.to_ascii_lowercase();
    url.starts_with("https://") || url.starts_with("http://")
}

fn color(c: Rgba) -> gpui::Rgba {
    gpui::rgba(u32::from_be_bytes([c.r, c.g, c.b, c.a]))
}

/// The position `pixels` below `position` (above, if negative), in messages.
fn scrolled(
    mut position: f64,
    mut pixels: f64,
    len: usize,
    mut height: impl FnMut(usize) -> f64,
) -> f64 {
    let end = len as f64;
    while pixels > 0.0 && position < end {
        let index = position.floor();
        let h = height(index as usize).max(0.0);
        let room = (index + 1.0 - position) * h;
        if pixels < room {
            return position + pixels / h;
        }
        pixels -= room;
        position = index + 1.0;
    }
    while pixels < 0.0 && position > 0.0 {
        let index = position.ceil() - 1.0;
        let h = height(index as usize).max(0.0);
        let room = (position - index) * h;
        if -pixels < room {
            return position + pixels / h;
        }
        pixels += room;
        position = index;
    }
    position.clamp(0.0, end)
}

impl<Img: Clone + PaintImage + 'static, Set: 'static> ChannelView<Img, Set> {
    /// An empty view keeping at most `limit` messages.
    pub fn new(limit: usize, theme: Theme, images: Box<dyn ImageSource<Img, Set>>) -> Self {
        Self {
            layouts: VecDeque::new(),
            limit: limit.max(1),
            scrollbar: Scrollbar::new(limit),
            images,
            theme,
            fonts: FontSettings::default(),
            settings: ElementSettings::default(),
            bounds: Bounds::default(),
            rendered: RenderCache::default(),
            // Emoji stay text and badges are off until their image sources exist.
            flags: Flags::TIMESTAMP
                | Flags::USERNAME
                | Flags::TEXT
                | Flags::EMOTE_IMAGE
                | Flags::EMOJI_TEXT
                | Flags::ALWAYS_SHOW,
            rows: Vec::new(),
            selection: Selection::default(),
            selecting: false,
            pressed_link: None,
            over_link: false,
            generation: 0,
            animating: false,
            pointer: None,
            hovered: None,
            stats: PaintStats::default(),
            focus: None,
        }
    }

    /// Chooses the kinds of element shown.
    pub fn set_flags(&mut self, flags: Flags) {
        self.flags = flags;
    }

    /// Lays the messages out again, after an image arrived with its real size.
    pub fn relayout(&mut self, cx: &mut Context<Self>) {
        self.generation += 1;
        cx.notify();
    }

    /// Whether an animated image was on screen at the last paint.
    pub fn is_animating(&self) -> bool {
        self.animating
    }

    /// The paint times since the last call.
    pub fn take_paint_stats(&mut self) -> PaintStats {
        std::mem::take(&mut self.stats)
    }

    /// Puts `replacement` where `previous` is, if the view still holds it.
    pub fn replace(
        &mut self,
        previous: &Arc<Message<Img, Set>>,
        replacement: Arc<Message<Img, Set>>,
        cx: &mut Context<Self>,
    ) {
        let found = self
            .layouts
            .iter()
            .position(|layout| Arc::ptr_eq(layout.message(), previous));
        let Some(index) = found else {
            return;
        };
        if let Some(layout) = self.layouts.get_mut(index) {
            *layout = MessageLayout::new(replacement);
        }
        // Character positions in the old text mean nothing in the new one.
        let selected =
            self.selection.selection_min.message_index..=self.selection.selection_max.message_index;
        if selected.contains(&index) {
            self.selection = Selection::default();
            self.selecting = false;
        }
        cx.notify();
    }

    /// Appends a message. A view scrolled up stays on the same messages.
    pub fn push(&mut self, message: Arc<Message<Img, Set>>, cx: &mut Context<Self>) {
        let full = self.layouts.len() == self.limit;
        if full {
            self.layouts.pop_front();
            // Everything that refers to a message by index moves up with it.
            self.selection.shift_message_index(1);
            self.rows.retain_mut(|(index, _)| {
                let kept = *index > 0;
                *index = index.saturating_sub(1);
                kept
            });
            self.pressed_link = self
                .pressed_link
                .and_then(|(index, element)| Some((index.checked_sub(1)?, element)));
        }
        self.layouts.push_back(MessageLayout::new(message));
        if full {
            self.scrollbar.offset_maximum(1.0);
            self.scrollbar.offset_minimum(1.0);
            self.scrollbar.reset_bounds();
        } else {
            self.scrollbar.set_maximum(self.layouts.len() as f64);
        }
        cx.notify();
    }

    /// Lays out message `index` if needed and returns its height.
    fn layout(&mut self, index: usize, window: &Window) -> f64 {
        let scale = 1.0;
        let measurer = GpuiMeasurer::new(window.text_system().clone(), self.fonts.clone());
        let context = LayoutContext {
            flags: self.flags,
            width: (f32::from(self.bounds.size.width) - SCROLLBAR_WIDTH).max(0.0) as i32,
            scale,
            image_scale: scale,
            generation: self.generation,
            selected_platform: None,
            fixed_emote_height: None,
            config: LayoutConfig {
                max_collapsed_lines: 0,
                remove_spaces_between_emotes: false,
            },
            settings: &self.settings,
            hide: HideSettings::default(),
            measurer: &measurer,
            images: self.images.as_ref(),
        };
        let Some(layout) = self.layouts.get_mut(index) else {
            return 0.0;
        };
        layout.layout(&context);
        f64::from(layout.height())
    }

    /// How many messages, counted from the newest, fill the view.
    fn page_size(&mut self, window: &Window) -> f64 {
        let mut left = f64::from(f32::from(self.bounds.size.height));
        let mut page = 0.0;
        for index in (0..self.layouts.len()).rev() {
            let height = self.layout(index, window);
            if height > left {
                return page + left / height;
            }
            left -= height;
            page += 1.0;
        }
        page
    }

    fn wheel(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let delta = f64::from(f32::from(event.delta.pixel_delta(px(WHEEL_LINE)).y));
        let len = self.layouts.len();
        let target = scrolled(self.scrollbar.desired_value(), -delta, len, |i| {
            self.layout(i, window)
        });
        self.scrollbar.set_desired_value(target, false);
        cx.notify();
    }

    fn measurer(&self, window: &Window) -> GpuiMeasurer {
        GpuiMeasurer::new(window.text_system().clone(), self.fonts.clone())
    }

    /// `position` relative to the view.
    fn local(&self, position: gpui::Point<Pixels>) -> LayoutPoint {
        LayoutPoint {
            x: f64::from(f32::from(position.x - self.bounds.origin.x)),
            y: f64::from(f32::from(position.y - self.bounds.origin.y)),
        }
    }

    /// The selection position nearest to `position`, which may be outside the view.
    fn selection_item(
        &self,
        position: gpui::Point<Pixels>,
        window: &Window,
    ) -> Option<SelectionItem> {
        let p = self.local(position);
        let &(first, top) = self.rows.first()?;
        if p.y < top {
            return Some(SelectionItem::new(first, 0));
        }
        let &(index, top) = self.rows.iter().rev().find(|(_, top)| p.y >= *top)?;
        let layout = self.layouts.get(index)?;
        let container = layout.container()?;
        let y = p.y - top;
        let char_index = if y >= f64::from(layout.height()) {
            container.last_character_index()
        } else {
            container.selection_index(LayoutPoint { x: p.x, y }, &self.measurer(window))
        };
        Some(SelectionItem::new(index, char_index))
    }

    /// The web link under `position`: message and element.
    fn link_at(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        if !self.bounds.contains(&position) {
            return None;
        }
        let p = self.local(position);
        let &(index, top) = self.rows.iter().rev().find(|(_, top)| p.y >= *top)?;
        let container = self.layouts.get(index)?.container()?;
        let element = container.element_index_at(LayoutPoint {
            x: p.x,
            y: p.y - top,
        })?;
        let link = &container.elements().get(element)?.link;
        (link.is_url() && is_web_url(&link.value)).then_some((index, element))
    }

    /// The emote or badge with a tooltip under `position`: message and element.
    fn emote_at(&self, position: gpui::Point<Pixels>) -> Option<(usize, usize)> {
        if !self.bounds.contains(&position) {
            return None;
        }
        let p = self.local(position);
        let &(index, top) = self.rows.iter().rev().find(|(_, top)| p.y >= *top)?;
        let layout = self.layouts.get(index)?;
        let container = layout.container()?;
        let element = container.element_index_at(LayoutPoint {
            x: p.x,
            y: p.y - top,
        })?;
        let hit = container.elements().get(element)?;
        let source = layout.message().elements.get(hit.source?)?;
        (matches!(hit.paint, Paint::Image(_)) && !source.tooltip.is_empty())
            .then_some((index, element))
    }

    /// The hovered emote, enlarged, with its description.
    fn paint_tooltip(&mut self, window: &mut Window, cx: &mut App) {
        self.hovered = self
            .pointer
            .filter(|_| !self.selecting)
            .and_then(|position| self.emote_at(position));
        let Some((index, element)) = self.hovered else {
            return;
        };
        let Some(&(_, top)) = self.rows.iter().find(|(row, _)| *row == index) else {
            return;
        };
        let Some(layout) = self.layouts.get(index) else {
            return;
        };
        let Some(container) = layout.container() else {
            return;
        };
        let Some(hit) = container.elements().get(element) else {
            return;
        };
        let Paint::Image(image) = &hit.paint else {
            return;
        };
        let Some(source) = hit.source.and_then(|i| layout.message().elements.get(i)) else {
            return;
        };

        let (font, font_size) = self.fonts.resolve(FontStyle::ChatMedium, container.scale());
        let text_color = color(Rgba::new(0xEE, 0xEE, 0xEE, 0xFF));
        let lines: Vec<_> = tooltip_lines(&source.tooltip)
            .into_iter()
            .map(|line| {
                let run = TextRun {
                    len: line.len(),
                    font: font.clone(),
                    color: text_color.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                window
                    .text_system()
                    .shape_line(line.into(), px(font_size), &[run], None)
            })
            .collect();

        let padding = px(6.0);
        let line_height = px(font_size * 1.4);
        // Twice the size in the chat.
        let picture = size(
            px(hit.rect.width as f32 * 2.0),
            px(hit.rect.height as f32 * 2.0),
        );
        let inner = lines
            .iter()
            .fold(picture.width, |widest, line| widest.max(line.width()));
        let text_height = line_height * lines.len() as f32;
        let box_size = size(
            inner + padding * 2.0,
            picture.height + text_height + padding * 2.0,
        );

        // Above the emote if there is room, else below it, and inside the view sideways.
        let emote_top = self.bounds.origin.y + px((top + hit.rect.y) as f32);
        let above = emote_top - box_size.height;
        let y = if above >= self.bounds.top() {
            above
        } else {
            emote_top + px(hit.rect.height as f32)
        };
        let x = (self.bounds.origin.x + px(hit.rect.x as f32))
            .min(self.bounds.right() - box_size.width)
            .max(self.bounds.left());
        let origin = point(x, y);
        window.paint_quad(fill(
            Bounds::new(origin, box_size),
            color(Rgba::new(0x10, 0x10, 0x10, 0xF2)),
        ));

        self.animating |= image.animated();
        let at = origin + point((box_size.width - picture.width) * 0.5, padding);
        paint_picture(image, Bounds::new(at, picture), &mut self.rendered, window);

        let mut line_top = origin.y + padding + picture.height;
        for line in lines {
            let at = point(origin.x + (box_size.width - line.width()) * 0.5, line_top);
            if let Err(error) = line.paint(at, line_height, TextAlign::Left, None, window, cx) {
                tracing::warn!(%error, "could not paint text");
            }
            line_top += line_height;
        }
    }

    fn url(&self, (index, element): (usize, usize)) -> Option<String> {
        let container = self.layouts.get(index)?.container()?;
        Some(container.elements().get(element)?.link.value.clone())
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(focus) = &self.focus {
            window.focus(focus, cx);
        }
        // The scrollbar's strip is not part of the text.
        if event.position.x >= self.bounds.right() - px(SCROLLBAR_WIDTH) {
            return;
        }
        let Some(item) = self.selection_item(event.position, window) else {
            return;
        };
        self.selection = Selection::new(item, item);
        self.selecting = true;
        self.pressed_link = self.link_at(event.position);
        cx.notify();
    }

    fn mouse_moved(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        self.pointer = Some(event.position).filter(|p| self.bounds.contains(p));
        let hovered = self.pointer.and_then(|position| self.emote_at(position));
        if hovered != self.hovered {
            cx.notify();
        }
        if self.selecting && event.dragging() {
            if let Some(item) = self.selection_item(event.position, window) {
                self.selection = Selection::new(self.selection.start, item);
                cx.notify();
            }
            return;
        }
        // Also covers a release that never reached the window.
        self.selecting = false;
        let over_link = self.link_at(event.position).is_some();
        if over_link != self.over_link {
            self.over_link = over_link;
            cx.notify();
        }
    }

    /// A press and release on one link, without selecting anything, opens it.
    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left || !self.selecting {
            return;
        }
        self.selecting = false;
        let Some(pressed) = self.pressed_link.take() else {
            return;
        };
        if self.selection.is_empty()
            && self.link_at(event.position) == Some(pressed)
            && let Some(url) = self.url(pressed)
        {
            cx.open_url(&url);
        }
    }

    fn selected_text(&mut self, window: &Window) -> String {
        let (min, max) = (self.selection.selection_min, self.selection.selection_max);
        let mut out = String::new();
        for index in min.message_index..=max.message_index {
            // The selection may reach messages that are not on screen.
            self.layout(index, window);
            let Some(container) = self.layouts.get(index).and_then(MessageLayout::container) else {
                break;
            };
            let from = if index == min.message_index {
                min.char_index
            } else {
                0
            };
            let to = if index == max.message_index {
                max.char_index
            } else {
                container.last_character_index()
            };
            container.add_selection_text(&mut out, from, to, CopyMode::Everything);
            if index != max.message_index {
                out.push('\n');
            }
        }
        out
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.key == "c" && keystroke.modifiers.secondary(cx) && !self.selection.is_empty() {
            let text = self.selected_text(window);
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// The pointer left the view, maybe out of the window.
    fn hover_changed(&mut self, inside: &bool, _: &mut Window, cx: &mut Context<Self>) {
        if !*inside {
            self.pointer = None;
            cx.notify();
        }
    }

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let started = Instant::now();
        self.bounds = bounds;
        let follow = self.scrollbar.is_at_bottom();
        let page = self.page_size(window);
        self.scrollbar.set_page_size(page);
        if follow {
            self.scrollbar.scroll_to_bottom(false);
        }

        let regular = self.theme.color("messages.backgrounds.regular");
        window.paint_quad(fill(bounds, color(regular)));

        let position = self.scrollbar.relative_current_value();
        let mut index = position.floor() as usize;
        let mut y = -(self.layout(index, window) * position.fract());
        let height = f64::from(f32::from(bounds.size.height));
        self.rows.clear();
        self.animating = false;
        while index < self.layouts.len() && y < height {
            self.rows.push((index, y));
            let row = self.layout(index, window);
            let origin = bounds.origin + point(px(0.0), px(y as f32));
            self.paint_message(index, origin, window, cx);
            y += row;
            index += 1;
        }

        let track = f32::from(bounds.size.height) as i32;
        let (top, thumb) = self.scrollbar.thumb(track);
        let at = bounds.origin + point(bounds.size.width - px(THUMB_WIDTH), px(top as f32));
        window.paint_quad(fill(
            Bounds::new(at, size(px(THUMB_WIDTH), px(thumb as f32))),
            color(self.theme.color("scrollbars.thumb")),
        ));

        self.paint_tooltip(window, cx);
        self.rendered.sweep(window);

        let took = started.elapsed();
        self.stats.frames += 1;
        self.stats.total += took;
        self.stats.slowest = self.stats.slowest.max(took);
    }

    fn paint_message(
        &mut self,
        index: usize,
        origin: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let measurer = self.measurer(window);
        let Some(layout) = self.layouts.get(index) else {
            return;
        };
        let Some(container) = layout.container() else {
            return;
        };
        let regular = self.theme.color("messages.backgrounds.regular");
        let background = layout.background_color(regular, None);
        if background != regular {
            let area = size(self.bounds.size.width, px(layout.height() as f32));
            window.paint_quad(fill(Bounds::new(origin, area), color(background)));
        }

        if !self.selection.is_empty() {
            let selected = color(self.theme.color("messages.selection"));
            for rect in container.selection_rects(index, &self.selection, &measurer) {
                let at = origin + point(px(rect.x as f32), px(rect.y as f32));
                let area = size(px(rect.width as f32), px(rect.height as f32));
                window.paint_quad(fill(Bounds::new(at, area), selected));
            }
        }

        let colors = self.theme.message_colors();
        for element in container.elements() {
            let at = origin + point(px(element.rect.x as f32), px(element.rect.y as f32));
            if let Paint::Image(image) = &element.paint {
                self.animating |= image.animated();
                let area = size(
                    px(element.rect.width as f32),
                    px(element.rect.height as f32),
                );
                paint_picture(image, Bounds::new(at, area), &mut self.rendered, window);
                continue;
            }
            let (text, style, text_color) = match (&element.paint, element.shape) {
                (Paint::Text { style, color }, _) => {
                    (element.text.as_str(), *style, color.resolve(&colors))
                }
                (Paint::Ellipsis, ElementShape::Text(style)) => {
                    ("...", style, Rgba::new(0x00, 0xD8, 0x0A, 0xFF))
                }
                _ => continue,
            };
            // `shape_line` takes a single line.
            let text = SharedString::from(text.replace('\n', " "));
            let (font, font_size) = self.fonts.resolve(style, container.scale());
            let run = TextRun {
                len: text.len(),
                font,
                color: color(text_color).into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window
                .text_system()
                .shape_line(text, px(font_size), &[run], None);
            let line_height = px(element.rect.height as f32);
            if let Err(error) = line.paint(at, line_height, TextAlign::Left, None, window, cx) {
                tracing::warn!(%error, "could not paint text");
            }
        }

        // Deleted and timed-out messages are dimmed.
        if layout.message().flags.contains(MessageFlags::DISABLED) {
            let area = size(self.bounds.size.width, px(layout.height() as f32));
            let dim = color(self.theme.color("messages.disabled"));
            window.paint_quad(fill(Bounds::new(origin, area), dim));
        }
    }
}

impl<Img: Clone + PaintImage + 'static, Set: 'static> Render for ChannelView<Img, Set> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focus = self.focus.get_or_insert_with(|| cx.focus_handle()).clone();
        let view = cx.entity();
        let chat = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    view.update(cx, |this, cx| this.paint(bounds, window, cx));
                });
                // Window-wide, so that a drag keeps going outside the view.
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        moved.update(cx, |this, cx| this.mouse_moved(event, window, cx));
                    }
                });
                let released = view.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        released.update(cx, |this, cx| this.mouse_up(event, cx));
                    }
                });
            },
        )
        .size_full();
        div()
            .id("channel-view")
            .size_full()
            .when(self.over_link, |view| view.cursor_pointer())
            .track_focus(&focus)
            .on_hover(cx.listener(Self::hover_changed))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_scroll(cx.listener(Self::wheel))
            .child(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::{is_web_url, scrolled, tooltip_lines};

    #[test]
    fn only_web_addresses_open() {
        assert!(is_web_url("https://www.destiny.gg"));
        assert!(is_web_url("HTTP://example.com"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
    }

    #[test]
    fn tooltip_markup_becomes_lines() {
        assert_eq!(
            tooltip_lines("A&amp;lt;<br>By: &lt;x&gt;"),
            ["A&lt;", "By: <x>"]
        );
    }

    #[test]
    fn wheel_distance_crosses_messages_of_different_heights() {
        let height = |i: usize| [10.0, 40.0, 20.0][i];
        assert!((scrolled(0.5, 25.0, 3, height) - 1.5).abs() < 1e-9);
        assert!((scrolled(1.5, -25.0, 3, height) - 0.5).abs() < 1e-9);
        assert!(scrolled(0.5, -100.0, 3, height).abs() < 1e-9);
        assert!((scrolled(2.0, 100.0, 3, height) - 3.0).abs() < 1e-9);
    }
}
