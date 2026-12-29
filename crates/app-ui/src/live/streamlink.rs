// SPDX-License-Identifier: MIT
//! Opening streams in Streamlink: the window that asks for a quality and the one that shows what
//! went wrong. Ports of `openStreamlinkForChannelOrUrl`, `QualityPopup.cpp` and
//! `StreamLinkErrorPopup.cpp`. Owner: WP-410.

use app_core::settings::SettingsStore;
use chat_util::link_parser;
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, FontWeight, Window, div, px, rgb};
use platform::streamlink::{self, Failure, Settings};
use tokio::sync::oneshot;

use super::{ChatWindow, PopupKind};

const NOT_FOUND: &str = "Dggerino - streamlink not found";

/// What the two windows are about.
#[derive(Default)]
pub(super) struct StreamlinkDialogs {
    /// The stream whose quality is asked for, and the qualities it has.
    offered: Option<(String, Vec<String>)>,
    /// The place of the picked quality.
    picked: usize,
    /// The stream that didn't open, and what Streamlink printed.
    failed: Option<(String, String)>,
}

impl ChatWindow {
    /// The `/external/streamlink` settings, read now so that edits to the file count.
    fn streamlink_settings(&self) -> Settings {
        let store = self
            .settings_file
            .as_ref()
            .and_then(|file| SettingsStore::load(file).ok());
        let value = |name: &str| {
            let path = format!("/external/streamlink/{name}");
            store.as_ref().and_then(|store| store.value(&path))
        };
        let text = |name: &str| {
            let value = value(name);
            value.and_then(|value| value.as_str().map(str::to_owned))
        };
        let custom = value("useCustomPath").and_then(|value| value.as_bool());
        Settings {
            custom_directory: (custom == Some(true))
                .then(|| text("customPath").unwrap_or_default()),
            quality: text("quality").unwrap_or_default(),
            options: text("options").unwrap_or_default(),
        }
    }

    /// Opens a Twitch channel or an address in Streamlink, asking for the quality if the settings
    /// say so.
    pub(super) fn open_streamlink(&mut self, channel_or_url: &str, cx: &mut Context<Self>) {
        let url = if link_parser::parse(channel_or_url).is_some() {
            channel_or_url.to_owned()
        } else {
            format!("twitch.tv/{channel_or_url}")
        };
        let text = format!("Opening {channel_or_url} in Streamlink ...");
        match self.active_twitch() {
            Some(chat) => chat.channel().add_system_message(&text),
            None => self.notice(&text, cx),
        }
        let settings = self.streamlink_settings();
        if !settings.asks_for_quality() {
            self.watch_streamlink(&url, cx, |url, failed| {
                streamlink::open(&settings, url, failed);
            });
            return;
        }
        let (tell, answer) = oneshot::channel();
        streamlink::qualities(&settings, &url, move |answer| {
            // fails only once the window is gone
            let _ = tell.send(answer);
        });
        cx.spawn(async move |this, cx| {
            // an error means that no thread could be started
            let Ok(answer) = answer.await else {
                return;
            };
            // fails only while shutting down
            let _ = this.update(cx, |this: &mut Self, cx| match answer {
                Ok(qualities) => this.ask_quality(url, qualities, cx),
                Err(failure) => this.streamlink_failed(url, failure, cx),
            });
        })
        .detach();
    }

    /// Runs `open` on `url` and tells the user if that fails.
    fn watch_streamlink(
        &self,
        url: &str,
        cx: &mut Context<Self>,
        open: impl FnOnce(&str, Box<dyn FnOnce(Failure) + Send>),
    ) {
        let (failed, failure) = oneshot::channel();
        open(
            url,
            Box::new(move |failure| {
                // fails only once the window is gone
                let _ = failed.send(failure);
            }),
        );
        let url = url.to_owned();
        cx.spawn(async move |this, cx| {
            // an error means that Streamlink ended well
            if let Ok(failure) = failure.await {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.streamlink_failed(url, failure, cx);
                });
            }
        })
        .detach();
    }

    pub(super) fn ask_quality(
        &mut self,
        url: String,
        qualities: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        self.streamlink.offered = Some((url, qualities));
        self.streamlink.picked = 0;
        self.close_popup(PopupKind::StreamQuality, cx);
        self.open_popup(PopupKind::StreamQuality, cx);
    }

    pub(super) fn streamlink_failed(
        &mut self,
        url: String,
        failure: Failure,
        cx: &mut Context<Self>,
    ) {
        match failure {
            Failure::NotStarted => {
                let text = if self.streamlink_settings().custom_directory.is_some() {
                    "Unable to find Streamlink executable\nMake sure your custom path is pointing \
                     to the DIRECTORY where the streamlink executable is located"
                } else {
                    "Unable to find Streamlink executable.\nIf you have Streamlink installed, you \
                     might need to enable the custom path option"
                };
                self.in_main(cx, move |this, window, cx| {
                    this.tell(NOT_FOUND, text, window, cx);
                });
            }
            Failure::Output(output) => {
                self.streamlink.failed = Some((url, output));
                self.close_popup(PopupKind::StreamlinkError, cx);
                self.open_popup(PopupKind::StreamlinkError, cx);
            }
        }
    }

    /// Opens the stream with the picked quality.
    pub(super) fn confirm_quality(&mut self, cx: &mut Context<Self>) {
        let Some((url, qualities)) = self.streamlink.offered.take() else {
            return;
        };
        if let Some(quality) = qualities.get(self.streamlink.picked) {
            let settings = self.streamlink_settings();
            self.watch_streamlink(&url, cx, |url, failed| {
                streamlink::open_with(&settings, url, quality, failed);
            });
        }
    }

    fn streamlink_frame() -> Div {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(11.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
    }

    pub(super) fn quality_body(&self, cx: &mut Context<Self>) -> Div {
        let offered = self.streamlink.offered.as_ref();
        let qualities = offered.map_or(&[][..], |(_, qualities)| qualities);
        let picked = qualities.get(self.streamlink.picked).cloned();
        let choices = qualities.iter().cloned().zip(0..).collect();
        let pick = |this: &mut Self, index: usize, cx: &mut Context<Self>| {
            this.streamlink.picked = index;
            cx.notify();
        };
        let name = "stream-quality";
        let picker = self.dropdown_box(name, picked.unwrap_or_default(), choices, pick, cx);
        let ok = self
            .settings_button("quality-ok", "OK", true)
            .border_1()
            .border_color(rgb(0x2a_82_da))
            .on_click(
                cx.listener(|this, _: &ClickEvent, window: &mut Window, cx| {
                    this.confirm_quality(cx);
                    window.remove_window();
                }),
            );
        let cancel = self
            .settings_button("quality-cancel", "Cancel", true)
            .on_click(|_, window, _| window.remove_window());
        Self::streamlink_frame()
            .child(picker)
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(ok)
                    .child(cancel),
            )
    }

    pub(super) fn streamlink_error_body(&self) -> Div {
        let failed = self.streamlink.failed.as_ref();
        let (url, output) = failed.map_or(("", ""), |(url, output)| (url, output));
        let lines = output.lines().map(|line| {
            // an empty line is a line too
            let line = if line.is_empty() { " " } else { line };
            div().flex_none().child(line.to_owned())
        });
        Self::streamlink_frame()
            .child(div().font_weight(FontWeight::BOLD).child(format!(
                "Streamlink encountered an error while opening {url}"
            )))
            .child(
                div()
                    .id("streamlink-output")
                    .flex_1()
                    .min_h_0()
                    .p(px(4.0))
                    .overflow_scroll()
                    .whitespace_nowrap()
                    .bg(rgb(0x33_33_33))
                    .border_1()
                    .border_color(rgb(0x27_27_27))
                    .flex()
                    .flex_col()
                    .children(lines),
            )
            .child(
                div().flex().justify_end().child(
                    self.settings_button("streamlink-ok", "OK", true)
                        .on_click(|_, window, _| window.remove_window()),
                ),
            )
    }
}
