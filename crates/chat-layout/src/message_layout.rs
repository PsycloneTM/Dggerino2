// SPDX-License-Identifier: MIT
//! The cached layout of one message (port of `MessageLayout`, without the pixel buffer).

use crate::build::{BuildContext, add_to_container};
use crate::container::{LayoutConfig, LayoutParams, MessageLayoutContainer};
use crate::geometry::Point;
use crate::measure::TextMeasurer;
use crate::paint::Paint;
use crate::source::{ElementSettings, ImageSource};
use bitflags::bitflags;
use chat_model::color::Rgba;
use chat_model::element_flags::MessageElementFlags;
use chat_model::flags::MessageFlags;
use chat_model::message::{Message, MessagePlatform};
use std::sync::Arc;

bitflags! {
    /// `MessageLayoutFlag`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct MessageLayoutFlags: u8 {
        /// The renderer's cached drawing is stale.
        const REQUIRES_BUFFER_UPDATE = 1 << 1;
        /// Lay out again on the next call.
        const REQUIRES_LAYOUT = 1 << 2;
        /// Use the alternate background.
        const ALTERNATE_BACKGROUND = 1 << 3;
        /// Lines were cut off.
        const COLLAPSED = 1 << 4;
        /// The user expanded the message.
        const EXPANDED = 1 << 5;
        /// Don't draw the highlight colour.
        const IGNORE_HIGHLIGHTS = 1 << 6;
    }
}

/// Which messages the settings (and streamer mode) hide.
#[derive(Debug, Clone, Copy, Default)]
pub struct HideSettings {
    /// Deleted and timed-out messages.
    pub moderated: bool,
    /// Moderation action lines.
    pub moderation_actions: bool,
    /// AutoMod blocked-term messages.
    pub blocked_term_automod: bool,
    /// Similar messages.
    pub similar: bool,
    /// Restricted users.
    pub restricted: bool,
}

/// The arguments of [`MessageLayout::layout`].
pub struct LayoutContext<'a, Img, Set> {
    /// The kinds of element the view shows.
    pub flags: MessageElementFlags,
    /// Width in pixels.
    pub width: i32,
    /// UI scale.
    pub scale: f32,
    /// Image scale.
    pub image_scale: f32,
    /// Bumped by the application to force a relayout (settings, fonts, loaded images).
    pub generation: u64,
    /// The platform of the selected channel.
    pub selected_platform: Option<MessagePlatform>,
    /// Forces emotes to this height.
    pub fixed_emote_height: Option<f32>,
    /// Container settings.
    pub config: LayoutConfig,
    /// Element settings.
    pub settings: &'a ElementSettings,
    /// Hidden messages.
    pub hide: HideSettings,
    /// Font metrics.
    pub measurer: &'a dyn TextMeasurer,
    /// Images.
    pub images: &'a dyn ImageSource<Img, Set>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CacheKey {
    width: i32,
    generation: u64,
    flags: MessageElementFlags,
    scale: f32,
    image_scale: f32,
    /// A message can be deleted after it was laid out, and deleted ones may be hidden.
    disabled: bool,
}

/// A message and its layout.
pub struct MessageLayout<Img, Set> {
    message: Arc<Message<Img, Set>>,
    /// Layout flags.
    pub flags: MessageLayoutFlags,
    container: Option<MessageLayoutContainer<Paint<Img>>>,
    key: Option<CacheKey>,
}

impl<Img: Clone, Set> MessageLayout<Img, Set> {
    /// A message that has not been laid out yet.
    pub fn new(message: Arc<Message<Img, Set>>) -> Self {
        Self {
            message,
            flags: MessageLayoutFlags::empty(),
            container: None,
            key: None,
        }
    }

    /// The message.
    pub fn message(&self) -> &Arc<Message<Img, Set>> {
        &self.message
    }

    /// The layout, once [`Self::layout`] has run.
    pub fn container(&self) -> Option<&MessageLayoutContainer<Paint<Img>>> {
        self.container.as_ref()
    }

    /// Height in whole pixels.
    pub fn height(&self) -> i32 {
        self.container.as_ref().map_or(0, |c| c.height() as i32)
    }

    /// Width in whole pixels.
    pub fn width(&self) -> i32 {
        self.container.as_ref().map_or(0, |c| c.width() as i32)
    }

    /// Shows all of a collapsed message from the next [`Self::layout`] on.
    pub fn expand(&mut self) {
        self.flags
            .insert(MessageLayoutFlags::EXPANDED | MessageLayoutFlags::REQUIRES_LAYOUT);
    }

    /// Lays out if anything changed; returns whether it did.
    pub fn layout(&mut self, ctx: &LayoutContext<'_, Img, Set>) -> bool {
        let key = CacheKey {
            width: ctx.width,
            generation: ctx.generation,
            flags: ctx.flags,
            scale: ctx.scale,
            image_scale: ctx.image_scale,
            disabled: self.message.flags.get().contains(MessageFlags::DISABLED),
        };
        let forced = self.flags.contains(MessageLayoutFlags::REQUIRES_LAYOUT);
        if !forced && self.key == Some(key) {
            return false;
        }
        self.flags.remove(MessageLayoutFlags::REQUIRES_LAYOUT);
        self.flags
            .insert(MessageLayoutFlags::REQUIRES_BUFFER_UPDATE);
        self.key = Some(key);
        self.actually_layout(ctx);
        true
    }

    fn actually_layout(&mut self, ctx: &LayoutContext<'_, Img, Set>) {
        let message_flags = self.message.flags.get();
        let mut layout_flags = message_flags;
        if self.flags.contains(MessageLayoutFlags::EXPANDED)
            || (ctx.flags.intersects(MessageElementFlags::MODERATOR_TOOLS)
                && !message_flags.contains(MessageFlags::DISABLED))
        {
            layout_flags.remove(MessageFlags::COLLAPSED);
        }

        let hidden = [
            (ctx.hide.moderated, MessageFlags::DISABLED),
            (
                ctx.hide.blocked_term_automod,
                MessageFlags::AUTO_MOD_BLOCKED_TERM,
            ),
            (ctx.hide.restricted, MessageFlags::RESTRICTED_MESSAGE),
            (ctx.hide.moderation_actions, MessageFlags::MODERATION_ACTION),
            (ctx.hide.similar, MessageFlags::SIMILAR),
        ]
        .iter()
        .any(|&(hide, flag)| hide && message_flags.contains(flag));
        let hide_replies = !ctx.flags.intersects(MessageElementFlags::REPLIED_MESSAGE);

        let mut container = MessageLayoutContainer::new(
            LayoutParams {
                width: f64::from(ctx.width),
                scale: ctx.scale,
                image_scale: ctx.image_scale,
                flags: layout_flags,
                config: ctx.config,
            },
            ctx.measurer,
        );
        let build = BuildContext {
            flags: ctx.flags,
            fixed_emote_height: ctx.fixed_emote_height,
            message_platform: self.message.platform,
            selected_platform: ctx.selected_platform,
            settings: ctx.settings,
            measurer: ctx.measurer,
            images: ctx.images,
        };
        if !hidden {
            for (index, element) in self.message.elements.iter().enumerate() {
                if hide_replies
                    && element
                        .flags
                        .intersects(MessageElementFlags::REPLIED_MESSAGE)
                {
                    continue;
                }
                add_to_container(element, index, &mut container, &build);
            }
        }
        container.end_layout(|| Paint::Ellipsis);

        self.flags
            .set(MessageLayoutFlags::COLLAPSED, container.is_collapsed());
        self.container = Some(container);
    }

    /// The selection range of the word holding element `index`, hovered at `p`.
    pub fn word_bounds(&self, index: usize, p: Point, m: &dyn TextMeasurer) -> (usize, usize) {
        let Some(container) = &self.container else {
            return (0, 0);
        };
        let Some(element) = container.elements().get(index) else {
            return (0, 0);
        };
        if element.word_id != -1 {
            return container.word_bounds(index);
        }
        let start = container
            .selection_index(p, m)
            .saturating_sub(element.mouse_over_index(p, container.scale(), m));
        let length = element
            .selection_index_count()
            .saturating_sub(usize::from(element.trailing_space));
        (start, start + length)
    }

    /// The background colour; `highlight` is the message's colour blended over it.
    pub fn background_color(&self, regular: Rgba, alternate: Option<Rgba>) -> Rgba {
        let base = match alternate {
            Some(color)
                if self
                    .flags
                    .contains(MessageLayoutFlags::ALTERNATE_BACKGROUND) =>
            {
                color
            }
            _ => regular,
        };
        let message_flags = self.message.flags.get();
        if message_flags.contains(MessageFlags::HIGHLIGHTED)
            && !self.flags.contains(MessageLayoutFlags::IGNORE_HIGHLIGHTS)
        {
            self.message
                .highlight_color
                .map_or(base, |apply| blend(base, apply))
        } else if message_flags.contains(MessageFlags::DEBUG) {
            Rgba::new(0x4A, 0x27, 0x3D, 0xFF)
        } else {
            base
        }
    }
}

fn blend(base: Rgba, apply: Rgba) -> Rgba {
    let alpha = f64::from(apply.a) / 255.0;
    let mix = |b: u8, a: u8| (f64::from(b) * (1.0 - alpha) + f64::from(a) * alpha).round() as u8;
    Rgba::new(
        mix(base.r, apply.r),
        mix(base.g, apply.g),
        mix(base.b, apply.b),
        0xFF,
    )
}
