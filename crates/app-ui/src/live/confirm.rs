// SPDX-License-Identifier: MIT
//! A question with two buttons in a modal window of its own, as the C++ `QMessageBox`. The
//! system's message box, which `Window::prompt` shows on Windows, plays a sound.

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, Rgba, SharedString, Stateful,
    TextRun, TitlebarOptions, Window, WindowBounds, WindowKind, WindowOptions, div,
    linear_color_stop, linear_gradient, px, rgb, size,
};
use tokio::sync::oneshot;

use super::ChatWindow;
use crate::{channel_view::color, fonts::DEFAULT_FAMILY, theme::Theme};

/// The window's size at scale 1, its title bar and borders included: the smallest the C++
/// box is, and the widest it is let grow before a line wraps.
const WIDTH: f32 = 354.0;
const MAX_WIDTH: f32 = 514.0;
const HEIGHT: f32 = 139.0;
/// The width beside the text: margins, borders, the mark and the gap after it.
const BESIDE_TEXT: f32 = 106.0;
const TEXT_SIZE: f32 = 12.0;
const LINE_HEIGHT: f32 = 17.0;
/// The window's width at scale 1 for a question of `lines`, each as wide as it would be in one
/// piece, and how many lines it then takes.
fn fitted(lines: &[f32]) -> (f32, usize) {
    let longest = lines.iter().copied().fold(0.0, f32::max);
    let width = (longest.ceil() + BESIDE_TEXT).clamp(WIDTH, MAX_WIDTH);
    let room = width - BESIDE_TEXT;
    let count = lines
        .iter()
        .map(|line| (line / room).ceil().max(1.0) as usize)
        .sum();
    (width, count)
}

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
    /// The buttons of the C++ dark look, not the theme's.
    dark: bool,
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
        let chosen = index == self.at;
        let label = self.buttons[index].clone();
        // Qt underlines the letter that presses "&Yes" and "&No"
        let text = if label.as_ref() == "Yes" || label.as_ref() == "No" {
            let (first, rest) = label.split_at(1);
            div()
                .flex()
                .child(div().underline().child(first.to_owned()))
                .child(rest.to_owned())
        } else {
            div().child(label)
        };
        let button = div()
            .id(("confirm-button", index))
            .min_w(px(80.0 * self.scale))
            .h(px(24.0 * self.scale))
            .px(px(10.0 * self.scale))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .rounded(px(2.0))
            .cursor_pointer()
            .child(text)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, _| {
                this.close(Some(index), window);
            }));
        if !self.dark {
            let border = if chosen { self.text } else { self.border };
            return button.bg(self.button_background).border_color(border);
        }
        // as measured on the C++ box
        let (top, bottom, border) = if chosen {
            (0x66_6b_73, 0x57_5b_63, 0x004f_9fe8)
        } else {
            (0x60_60_60, 0x50_50_50, 0x68_68_68)
        };
        button
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(top), 0.0),
                linear_color_stop(rgb(bottom), 1.0),
            ))
            .border_color(rgb(border))
    }
}

impl Render for Confirm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mark = div()
            .flex_none()
            .size(px(48.0 * self.scale))
            .rounded_full()
            .bg(linear_gradient(
                135.0,
                linear_color_stop(rgb(0x1b_9d_e2), 0.0),
                linear_color_stop(rgb(0x00_73_d0), 1.0),
            ))
            .text_color(gpui::white())
            .text_size(px(34.0 * self.scale))
            .line_height(px(48.0 * self.scale))
            .flex()
            .justify_center()
            .child("?");
        let background = if self.dark {
            rgb(0x0016_1616)
        } else {
            self.background
        };
        div()
            .size_full()
            .px(px(11.0 * self.scale))
            .py(px(11.0 * self.scale))
            .flex()
            .flex_col()
            .justify_between()
            .bg(background)
            .text_color(self.text)
            .font_family(self.font.clone())
            .text_size(px(TEXT_SIZE * self.scale))
            .line_height(px(LINE_HEIGHT * self.scale))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(19.0 * self.scale))
                    .child(mark)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pt(px(3.0 * self.scale))
                            .child(self.question.clone()),
                    ),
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
        let font = self.appearance.fonts.family.clone();
        let widths: Vec<f32> = question
            .lines()
            .map(|line| {
                let run = TextRun {
                    len: line.len(),
                    font: gpui::font(font.clone()),
                    color: gpui::black(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let shaped = owner.text_system().shape_line(
                    line.to_owned().into(),
                    px(TEXT_SIZE),
                    &[run],
                    None,
                );
                f32::from(shaped.width())
            })
            .collect();
        let (width, lines) = fitted(&widths);
        // room for the lines beyond the two that fit
        let more = u16::try_from(lines.saturating_sub(2)).unwrap_or(0);
        let height = HEIGHT + LINE_HEIGHT * f32::from(more.min(20));
        let bounds = Bounds::centered_at(
            owner.bounds().center(),
            size(px(width * scale), px(height * scale)),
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
        let dark = !self.appearance.theme.is_light();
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
                dark,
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
    let bounds = Bounds::centered(None, size(px(MAX_WIDTH * scale), px(HEIGHT * scale)), cx);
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
            dark: true,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_grows_with_its_question_and_then_wraps() {
        assert_eq!(fitted(&[200.0]), (WIDTH, 1));
        assert_eq!(fitted(&[300.0]), (300.0 + BESIDE_TEXT, 1));
        assert_eq!(fitted(&[900.0, 10.0]), (MAX_WIDTH, 4));
    }
}
