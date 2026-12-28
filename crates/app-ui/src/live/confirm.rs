// SPDX-License-Identifier: MIT
//! A question with two buttons in a modal window of its own, as the C++ `QMessageBox`. The
//! system's message box, which `Window::prompt` shows on Windows, plays a sound.

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Rgba, SharedString, Stateful,
    TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, div, px, size,
};
use tokio::sync::oneshot;

use super::ChatWindow;
use crate::{channel_view::color, fonts::DEFAULT_FAMILY, theme::Theme};

/// The window's size at scale 1, its title bar and borders included.
const WIDTH: f32 = 396.0;
const HEIGHT: f32 = 155.0;

struct Confirm {
    question: SharedString,
    /// One or two.
    buttons: Vec<SharedString>,
    /// The button Enter takes.
    at: usize,
    answer: Option<oneshot::Sender<usize>>,
    focus: FocusHandle,
    scale: f32,
    font: SharedString,
    background: Rgba,
    button_background: Rgba,
    border: Rgba,
    text: Rgba,
}

impl Confirm {
    /// Sends the button chosen, if one was, and closes the window.
    fn close(&mut self, chosen: Option<usize>, window: &mut Window) {
        if let (Some(chosen), Some(answer)) = (chosen, self.answer.take()) {
            // fails only if nobody waits any more
            let _ = answer.send(chosen);
        }
        window.remove_window();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        match key {
            "enter" | "space" => self.close(Some(self.at), window),
            "escape" => self.close(None, window),
            "tab" | "left" | "right" => {
                self.at = (self.at + 1) % self.buttons.len();
                cx.notify();
            }
            // a button's first letter
            _ => {
                let starts = |label: &SharedString| label.to_lowercase().starts_with(key);
                if key.len() == 1
                    && let Some(chosen) = self.buttons.iter().position(starts)
                {
                    self.close(Some(chosen), window);
                }
            }
        }
        cx.stop_propagation();
    }

    fn button(&self, index: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let border = if index == self.at {
            self.text
        } else {
            self.border
        };
        div()
            .id(("confirm-button", index))
            .min_w(px(76.0 * self.scale))
            .px(px(10.0 * self.scale))
            .py(px(3.0 * self.scale))
            .flex()
            .justify_center()
            .bg(self.button_background)
            .border_1()
            .border_color(border)
            .rounded(px(3.0))
            .cursor_pointer()
            .child(self.buttons[index].clone())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, _| {
                this.close(Some(index), window);
            }))
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = div()
            .flex_none()
            .size(px(40.0 * self.scale))
            .rounded_full()
            .bg(gpui::rgb(0x0000_78d4))
            .text_color(gpui::white())
            .text_size(px(26.0 * self.scale))
            .flex()
            .items_center()
            .justify_center()
            .child("?");
        div()
            .size_full()
            .p(px(14.0 * self.scale))
            .flex()
            .flex_col()
            .justify_between()
            .bg(self.background)
            .text_color(self.text)
            .font_family(self.font.clone())
            .text_size(px(13.0 * self.scale))
            .line_height(px(17.0 * self.scale))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.0 * self.scale))
                    .child(mark)
                    .child(div().flex_1().min_w_0().child(self.question.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.0 * self.scale))
                    .children((0..self.buttons.len()).map(|index| self.button(index, cx))),
            )
    }
}

impl ChatWindow {
    /// Asks over `owner`, which takes no input meanwhile. The answer is the place of the
    /// button chosen; closing the window or pressing Escape gives none.
    pub(super) fn ask(
        &self,
        title: &str,
        question: &str,
        buttons: [&str; 2],
        owner: &Window,
        cx: &mut App,
    ) -> oneshot::Receiver<usize> {
        self.message_box(title, question, &buttons, owner, cx)
    }

    /// Says something over `owner`, with a button to close it.
    pub(super) fn tell(&self, title: &str, text: &str, owner: &Window, cx: &mut App) {
        // nothing depends on when it is closed
        drop(self.message_box(title, text, &["OK"], owner, cx));
    }

    fn message_box(
        &self,
        title: &str,
        question: &str,
        buttons: &[&str],
        owner: &Window,
        cx: &mut App,
    ) -> oneshot::Receiver<usize> {
        let (answer, answered) = oneshot::channel();
        let scale = self.appearance.scale;
        // room for the lines beyond the two that fit
        let more = u16::try_from(question.lines().count().saturating_sub(2)).unwrap_or(0);
        let height = HEIGHT + 17.0 * f32::from(more.min(20));
        let bounds = Bounds::centered_at(
            owner.bounds().center(),
            size(px(WIDTH * scale), px(height * scale)),
        );
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.to_owned().into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            display_id: owner.display(cx).map(|display| display.id()),
            // modal, owned by the active window and without a taskbar button
            kind: WindowKind::Dialog,
            is_resizable: false,
            is_minimizable: false,
            app_id: Some("com.chatterino.chatterino".to_owned()),
            ..Default::default()
        };
        let question = SharedString::from(question.to_owned());
        let buttons = buttons
            .iter()
            .map(|&label| SharedString::from(label.to_owned()))
            .collect();
        let font = self.appearance.fonts.family.clone();
        let background = self.color("splits.background");
        let button_background = self.color("splits.header.background");
        let border = self.color("splits.messageSeperator");
        let text = self.color("messages.textColors.regular");
        let opened = cx.open_window(options, move |window, cx| {
            let focus = cx.focus_handle();
            window.focus(&focus, cx);
            cx.new(|_| Confirm {
                question,
                buttons,
                at: 0,
                answer: Some(answer),
                focus,
                scale,
                font,
                background,
                button_background,
                border,
                text,
            })
        });
        cx.spawn(async move |_| {
            // the answer then never comes, which callers take as a refusal
            if let Err(error) = opened.await {
                tracing::error!(%error, "could not open a question");
            }
        })
        .detach();
        answered
    }
}

/// The question asked before the chat window opens, when its saved place is on no connected
/// display. Unlike [`ChatWindow::ask`] it has no owner window to centre on: like the C++
/// message box (`WindowManager.cpp`), which asks it before `window.show()`, it appears
/// centred by the system, in the built-in dark look of the other start-up dialogs. The
/// caller must have set `QuitMode::Explicit`, so that closing it without an answer does not
/// quit an application that has no window left.
pub(super) fn ask_startup(
    title: &str,
    question: &str,
    buttons: [&str; 2],
    cx: &mut App,
) -> oneshot::Receiver<usize> {
    let (answer, answered) = oneshot::channel();
    let theme = Theme::built_in("Dark");
    let scale = 1.0;
    let bounds = Bounds::centered(None, size(px(WIDTH * scale), px(HEIGHT * scale)), cx);
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(title.to_owned().into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        is_resizable: false,
        is_minimizable: false,
        app_id: Some("com.chatterino.chatterino".to_owned()),
        ..Default::default()
    };
    let question = SharedString::from(question.to_owned());
    let buttons = buttons
        .iter()
        .map(|&label| SharedString::from(label.to_owned()))
        .collect();
    let font = DEFAULT_FAMILY.into();
    let background = color(theme.color("splits.background"));
    let button_background = color(theme.color("splits.header.background"));
    let border = color(theme.color("splits.messageSeperator"));
    let text = color(theme.color("messages.textColors.regular"));
    let opened = cx.open_window(options, move |window, cx| {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.new(|_| Confirm {
            question,
            buttons,
            at: 0,
            answer: Some(answer),
            focus,
            scale,
            font,
            background,
            button_background,
            border,
            text,
        })
    });
    cx.spawn(async move |_| {
        // the answer then never comes, which callers take as a refusal
        if let Err(error) = opened.await {
            tracing::error!(%error, "could not open a question");
        }
    })
    .detach();
    answered
}
