// SPDX-License-Identifier: MIT
//! A window with a [`ChannelView`] full of sample messages, for checking it by eye.

use std::sync::Arc;

use chat_model::{
    color::MessageColor, element::MessageElement, element_flags::MessageElementFlags as Flags,
    font_style::FontStyle, message::Message,
};
use gpui::prelude::*;
use gpui::{App, Bounds, WindowBounds, WindowOptions, px, size};

use crate::{
    channel_view::{ChannelView, NoImages},
    theme::Theme,
};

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
                let mut view = ChannelView::<(), ()>::new(
                    1000,
                    Theme::built_in("Dark"),
                    Box::new(NoImages),
                );
                for i in 0..500 {
                    let mut message = Message::new();
                    let text = if i % 5 == 0 {
                        format!("#{i} a longer message that has to wrap onto a second line when the window is narrow")
                    } else {
                        format!("#{i} PepeLaugh he doesn't know")
                    };
                    message.elements.push(MessageElement::text(
                        &text,
                        Flags::TEXT,
                        MessageColor::Text,
                        FontStyle::ChatMedium,
                    ));
                    view.push(Arc::new(message), cx);
                }
                view
            })
        })
        .detach();
        cx.activate(true);
    });
}
