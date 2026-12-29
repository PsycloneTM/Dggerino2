// SPDX-License-Identifier: MIT
//! The tooltip of a split's header: the stream's picture, game, uptime and viewers. Port of
//! `formatTooltip` and `formatOfflineTooltip` in `widgets/splits/SplitHeader.cpp`.

use std::{sync::Arc, time::Instant};

use dgg::stream::DggStreamInfo;
use gpui::prelude::*;
use gpui::{Context, Image, ObjectFit, SharedString, Window, div, img, px, rgb};

use super::embeds::{THUMBNAIL_MAX_AGE, image_format};

/// The height of the picture for each size of "Show thumbnails of streams".
const SIZE_STEP: f32 = 80.0;

/// The header's picture of the stream.
#[derive(Default)]
pub(super) struct HeaderThumbnail {
    url: String,
    /// `None` until it has arrived, and if it could not be fetched.
    image: Option<Arc<Image>>,
    asked: Option<Instant>,
}

impl HeaderThumbnail {
    /// Whether `url` has to be fetched now: it is new, or the picture is old.
    pub(super) fn wants(&mut self, url: &str) -> bool {
        if url.is_empty() {
            *self = Self::default();
            return false;
        }
        if url != self.url {
            *self = Self::default();
            url.clone_into(&mut self.url);
        } else if self
            .asked
            .is_some_and(|asked| asked.elapsed() < THUMBNAIL_MAX_AGE)
        {
            return false;
        }
        self.asked = Some(Instant::now());
        true
    }

    /// Takes a fetched picture, if it is the one asked for here.
    pub(super) fn arrived(&mut self, url: &str, data: Option<&[u8]>) {
        if url == self.url {
            self.image = data.and_then(|data| {
                let format = image_format(data)?;
                Some(Arc::new(Image::from_bytes(format, data.to_vec())))
            });
        }
    }

    /// The chat thread was replaced: what it was asked for won't arrive.
    pub(super) fn reconnected(&mut self) {
        self.asked = None;
    }

    pub(super) fn image(&self) -> Option<Arc<Image>> {
        self.image.clone()
    }
}

/// What is told about a stream, on any platform.
#[derive(Debug, Clone, Default)]
pub(super) struct StreamFacts {
    pub is_live: bool,
    /// What the header has in brackets, such as `live`.
    pub state: String,
    pub is_rerun: bool,
    pub title: String,
    pub game: String,
    pub uptime: String,
    pub viewers: u64,
}

impl From<&DggStreamInfo> for StreamFacts {
    fn from(stream: &DggStreamInfo) -> Self {
        Self {
            is_live: stream.is_live,
            state: "live".to_owned(),
            is_rerun: false,
            title: stream.title.clone(),
            game: stream.game.clone(),
            uptime: stream.uptime(),
            viewers: stream.viewers,
        }
    }
}

/// What the tooltip shows, taken when the pointer comes to rest.
pub(super) struct StreamTip {
    pub stream: StreamFacts,
    /// The number of the size setting, 0 for no picture.
    pub size: u64,
    /// The height of the picture, unless it is that of the size setting.
    pub height: Option<f32>,
    pub picture: Option<Arc<Image>>,
    /// Streamer mode hides the uptime and the viewers.
    pub hide_counts: bool,
}

impl Render for StreamTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let tip = div()
            .flex()
            .flex_col()
            .items_center()
            .max_w(px(480.0))
            // `TooltipWidget` is black whatever the theme
            .px(px(10.0))
            .py(px(5.0))
            .bg(rgb(0x00_00_00))
            .text_color(rgb(0xff_ff_ff))
            .text_size(px(12.0))
            .line_height(px(16.0));
        let stream = &self.stream;
        let title = SharedString::from(stream.title.clone());
        if !stream.is_live {
            return tip
                .child("Offline")
                .child(div().min_h(px(16.0)).child(title));
        }
        let height = self.height;
        let height = height.unwrap_or(self.size.min(4) as f32 * SIZE_STEP);
        let picture = (self.size > 0).then(|| match self.picture.clone() {
            // cropped to 16:9, as the website shows it
            Some(picture) => img(picture)
                .w(px(height * 16.0 / 9.0))
                .h(px(height))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div().child("Couldn't fetch thumbnail").into_any_element(),
        });
        let counts = if self.hide_counts {
            div().text_color(rgb(0x80_88_92)).child("<Streamer Mode>")
        } else {
            div().child(format!(
                "{} for {} with {} viewers",
                if stream.is_rerun {
                    "Vod-casting"
                } else {
                    "Live"
                },
                stream.uptime,
                chat_util::helpers::grouped(stream.viewers)
            ))
        };
        tip.when(!title.is_empty(), |tip| {
            tip.child(div().pb_2().child(title))
        })
        .children(picture)
        .when(!stream.game.is_empty(), |tip| {
            tip.child(stream.game.clone())
        })
        .child(counts)
    }
}
