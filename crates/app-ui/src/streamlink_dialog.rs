// SPDX-License-Identifier: MIT
//! The windows of Streamlink: which quality to play (`src/widgets/dialogs/QualityPopup.cpp`)
//! and what went wrong (`src/widgets/dialogs/StreamLinkErrorPopup.cpp`).

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, SharedString, Stateful,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, size,
};
use platform::streamlink::{self, Failure, Settings};
use tokio::sync::oneshot;

use crate::{channel_view::color, theme::Theme};

/// Starts Streamlink on `url`, asking for the quality first if the settings say so.
pub(crate) fn start(settings: Settings, url: String, theme: Theme, cx: &mut App) {
    if !settings.asks_for_quality() {
        play(&settings, url, None, theme, cx);
        return;
    }
    let (done, qualities) = oneshot::channel();
    streamlink::qualities(&settings, &url, move |found| {
        // fails only once the application is gone
        let _ = done.send(found);
    });
    cx.spawn(async move |cx| {
        let Ok(found) = qualities.await else {
            return;
        };
        cx.update(|cx| match found {
            Ok(qualities) => ask(settings, url, qualities, theme, cx),
            Err(failure) => tell(&url, failure, theme, cx),
        });
    })
    .detach();
}

/// Runs Streamlink, and tells if it fails.
fn play(settings: &Settings, url: String, quality: Option<&str>, theme: Theme, cx: &mut App) {
    let (failed, failure) = oneshot::channel();
    streamlink::open(settings, &url, quality, move |why| {
        let _ = failed.send(why);
    });
    cx.spawn(async move |cx| {
        // an error means Streamlink ended well
        if let Ok(why) = failure.await {
            cx.update(|cx| tell(&url, why, theme, cx));
        }
    })
    .detach();
}

/// Opens a window of its own with `content`.
fn window<V: Render>(
    title: &'static str,
    width: f32,
    height: f32,
    cx: &mut App,
    content: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(title)),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(width), px(height)),
            cx,
        ))),
        app_id: Some("com.chatterino.chatterino".to_owned()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| cx.new(|cx| content(window, cx)));
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            tracing::warn!(%error, "could not open a Streamlink window");
        }
    })
    .detach();
}

fn ask(settings: Settings, url: String, qualities: Vec<String>, theme: Theme, cx: &mut App) {
    window(
        "Dggerino - select stream quality",
        320.0,
        340.0,
        cx,
        move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            QualityDialog {
                settings,
                url,
                qualities,
                selected: 0,
                theme,
                focus,
            }
        },
    );
}

fn tell(url: &str, failure: Failure, theme: Theme, cx: &mut App) {
    let (title, heading, text) = match failure {
        Failure::NotStarted(text) => ("Dggerino - streamlink not found", None, text),
        Failure::Output(text) => (
            "Dggerino - streamlink error",
            Some(format!(
                "Streamlink encountered an error while opening {url}"
            )),
            text,
        ),
    };
    window(title, 560.0, 320.0, cx, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        ErrorDialog {
            heading,
            text,
            theme,
            focus,
        }
    });
}

fn button(theme: &Theme, id: &'static str, label: &'static str) -> Stateful<Div> {
    let line = color(theme.color("splits.messageSeperator"));
    div()
        .id(id)
        .px(px(14.0))
        .py(px(3.0))
        .border_1()
        .border_color(line)
        .cursor_pointer()
        .hover(move |style| style.bg(line))
        .child(label)
}

fn body(theme: &Theme) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(px(10.0))
        .p(px(14.0))
        .bg(color(theme.color("splits.background")))
        .text_color(color(theme.color("messages.textColors.regular")))
        .text_size(px(14.0))
        .line_height(px(19.0))
}

struct QualityDialog {
    settings: Settings,
    url: String,
    /// Best first.
    qualities: Vec<String>,
    selected: usize,
    theme: Theme,
    focus: FocusHandle,
}

impl QualityDialog {
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(quality) = self.qualities.get(self.selected) {
            let theme = self.theme.clone();
            play(&self.settings, self.url.clone(), Some(quality), theme, cx);
        }
        window.remove_window();
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "enter" => self.accept(window, cx),
            "up" => {
                self.selected = self.selected.saturating_sub(1);
                cx.notify();
            }
            "down" => {
                self.selected = (self.selected + 1).min(self.qualities.len().saturating_sub(1));
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Render for QualityDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = color(self.theme.color("splits.messageSeperator"));
        let accent = color(self.theme.color("accent"));
        let rows: Vec<_> = self
            .qualities
            .iter()
            .enumerate()
            .map(|(index, quality)| {
                div()
                    .id(("quality", index))
                    .px(px(6.0))
                    .py(px(1.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(line))
                    .when(index == self.selected, |row| row.bg(accent))
                    .child(quality.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.selected = index;
                        cx.notify();
                    }))
            })
            .collect();
        body(&self.theme)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .id("qualities")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(line)
                    .children(rows),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0))
                    .child(button(&self.theme, "ok", "OK").on_click(
                        cx.listener(|this, _: &ClickEvent, window, cx| this.accept(window, cx)),
                    ))
                    .child(
                        button(&self.theme, "cancel", "Cancel")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}

struct ErrorDialog {
    heading: Option<String>,
    /// What Streamlink printed, or why it did not start.
    text: String,
    theme: Theme,
    focus: FocusHandle,
}

impl Render for ErrorDialog {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = color(self.theme.color("splits.messageSeperator"));
        body(&self.theme)
            .track_focus(&self.focus)
            .on_key_down(|event: &KeyDownEvent, window, _| {
                if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
                    window.remove_window();
                }
            })
            .children(self.heading.clone())
            .child(
                div()
                    .id("output")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .p(px(6.0))
                    .border_1()
                    .border_color(line)
                    .child(self.text.clone()),
            )
            .child(div().flex().justify_end().child(
                button(&self.theme, "ok", "OK").on_click(|_, window, _| window.remove_window()),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn the_quality_and_error_windows_open_and_close_on_escape(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let url = "https://twitch.tv/x".to_owned();
            let theme = Theme::built_in("Dark");
            ask(
                Settings::default(),
                url.clone(),
                vec!["720p".to_owned(), "audio".to_owned()],
                theme.clone(),
                cx,
            );
            tell(&url, Failure::Output("no streams".to_owned()), theme, cx);
        });
        cx.run_until_parked();
        let windows = cx.windows();
        assert_eq!(windows.len(), 2);
        for window in windows {
            cx.simulate_keystrokes(window, "escape");
        }
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 0);
    }
}
