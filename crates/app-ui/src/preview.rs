// SPDX-License-Identifier: MIT
//! A window with a [`ChannelView`] full of sample messages, for checking it by eye.

use std::sync::Arc;

use chat_images::{DecodeOptions, Image, ImagePtr, ImageSet, decode_image};
use chat_model::{
    color::MessageColor, element::MessageElement, element_flags::MessageElementFlags as Flags,
    emote::Emote, font_style::FontStyle, message::Message,
};
use gpui::prelude::*;
use gpui::{App, Bounds, WindowBounds, WindowOptions, px, size};

use crate::{channel_view::ChannelView, images::ImageSetSource, theme::Theme};

/// Bundled pictures standing in for emotes until they are loaded from the site.
const PICTURES: [(&str, &[u8]); 3] = [
    (
        "pajlada",
        include_bytes!("../../../resources/avatars/pajlada.png"),
    ),
    (
        "fourtf",
        include_bytes!("../../../resources/avatars/fourtf.png"),
    ),
    (
        "cyclone",
        include_bytes!("../../../resources/avatars/cyclone.png"),
    ),
];

/// Height of a sample emote.
const EMOTE_HEIGHT: f64 = 28.0;

fn emotes() -> Vec<Arc<Emote<ImageSet>>> {
    PICTURES
        .iter()
        .filter_map(|(name, data)| {
            let decoded = decode_image(data, DecodeOptions::default()).ok()?;
            let bitmap = decoded.frames.into_iter().next()?.bitmap;
            let scale = EMOTE_HEIGHT / f64::from(bitmap.height().max(1));
            let image = Image::from_bitmap(bitmap, scale);
            Some(Arc::new(Emote::new(*name, ImageSet::from_image(image))))
        })
        .collect()
}

/// Opens the preview window and returns when the application quits.
pub fn run_channel_view() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(500.), px(700.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| {
            cx.new(|cx| {
                let mut view = ChannelView::<ImagePtr, ImageSet>::new(
                    1000,
                    Theme::built_in("Dark"),
                    Box::new(ImageSetSource),
                );
                let emotes = emotes();
                for i in 0..500 {
                    let mut message = Message::new();
                    let text = if i % 5 == 0 {
                        format!("#{i} a longer message that has to wrap onto a second line when the window is narrow")
                    } else {
                        format!("#{i} he doesn't know")
                    };
                    message.elements.push(MessageElement::text(
                        &text,
                        Flags::TEXT,
                        MessageColor::Text,
                        FontStyle::ChatMedium,
                    ));
                    if i % 7 == 0 {
                        message.elements.push(MessageElement::link_text(
                            "destiny.gg",
                            "destiny.gg",
                            "https://www.destiny.gg",
                            Flags::TEXT,
                            MessageColor::Link,
                            FontStyle::ChatMedium,
                        ));
                    }
                    if !emotes.is_empty() {
                        message.elements.push(MessageElement::emote(
                            emotes[i % emotes.len()].clone(),
                            Flags::EMOTE,
                            MessageColor::Text,
                        ));
                    }
                    view.push(Arc::new(message), cx);
                }
                view
            })
        })
        .detach();
        cx.activate(true);
    });
}
