// SPDX-License-Identifier: MIT
//! The message list: lays out only what is visible and paints it.
//!
//! Ported from `src/widgets/helper/ChannelView.cpp`. So far text, static images and scrolling.

use std::{collections::VecDeque, sync::Arc};

use chat_layout::{
    ElementSettings, ElementShape, ImageSource, LayoutConfig, LayoutContext, MessageLayout, Paint,
    message_layout::HideSettings,
};
use chat_model::{color::Rgba, element_flags::MessageElementFlags as Flags, message::Message};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Pixels, ScrollEvent, SharedString, TextAlign, TextRun, Window, canvas,
    div, fill, point, px, size,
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
        }
    }

    /// Appends a message. A view scrolled up stays on the same messages.
    pub fn push(&mut self, message: Arc<Message<Img, Set>>, cx: &mut Context<Self>) {
        let full = self.layouts.len() == self.limit;
        if full {
            self.layouts.pop_front();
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
            // Emoji stay text and badges are off until their image sources exist.
            flags: Flags::TIMESTAMP
                | Flags::USERNAME
                | Flags::TEXT
                | Flags::EMOTE_IMAGE
                | Flags::EMOJI_TEXT
                | Flags::ALWAYS_SHOW,
            width: (f32::from(self.bounds.size.width) - SCROLLBAR_WIDTH).max(0.0) as i32,
            scale,
            image_scale: scale,
            generation: 0,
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

    fn paint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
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
        while index < self.layouts.len() && y < height {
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
    }

    fn paint_message(
        &mut self,
        index: usize,
        origin: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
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

        let colors = self.theme.message_colors();
        for element in container.elements() {
            let at = origin + point(px(element.rect.x as f32), px(element.rect.y as f32));
            if let Paint::Image(image) = &element.paint {
                let Some(data) = image
                    .current_bitmap()
                    .and_then(|bitmap| self.rendered.get(bitmap))
                else {
                    continue;
                };
                let area = Bounds::new(
                    at,
                    size(
                        px(element.rect.width as f32),
                        px(element.rect.height as f32),
                    ),
                );
                if let Err(error) =
                    window.paint_image(area, area, Default::default(), data, 0, false)
                {
                    tracing::warn!(%error, "could not paint an image");
                }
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
    }
}

impl<Img: Clone + PaintImage + 'static, Set: 'static> Render for ChannelView<Img, Set> {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let chat = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    view.update(cx, |this, cx| this.paint(bounds, window, cx));
                });
            },
        )
        .size_full();
        div()
            .id("channel-view")
            .size_full()
            .on_scroll(cx.listener(Self::wheel))
            .child(chat)
    }
}

#[cfg(test)]
mod tests {
    use super::scrolled;

    #[test]
    fn wheel_distance_crosses_messages_of_different_heights() {
        let height = |i: usize| [10.0, 40.0, 20.0][i];
        assert!((scrolled(0.5, 25.0, 3, height) - 1.5).abs() < 1e-9);
        assert!((scrolled(1.5, -25.0, 3, height) - 0.5).abs() < 1e-9);
        assert!(scrolled(0.5, -100.0, 3, height).abs() < 1e-9);
        assert!((scrolled(2.0, 100.0, 3, height) - 3.0).abs() < 1e-9);
    }
}
