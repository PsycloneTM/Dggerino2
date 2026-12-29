// SPDX-License-Identifier: MIT
//! The window shown when a crash started this run. Port of
//! `src/widgets/dialogs/LastRunCrashDialog.cpp`. The C++ adds the exception code of Crashpad,
//! which this app doesn't have; the reports are of Rust panics.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, SharedString, Stateful, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, px, size,
};

use crate::{channel_view::color, theme::Theme};

const ISSUES: &str = "https://github.com/PsycloneTM/Dggerino2/issues/new";

/// One of these follows the name in the title, as in C++.
const MESSAGES: [&str; 13] = [
    "Oops...",
    "NotLikeThis",
    "NOOOOOO",
    "I'm sorry",
    "We're sorry",
    "My bad",
    "FailFish",
    "O_o",
    "Sorry :(",
    "I blame cosmic rays",
    "I blame TMI",
    "I blame Helix",
    "Oopsie woopsie",
];

fn title(seed: u128) -> String {
    let message = MESSAGES[(seed % MESSAGES.len() as u128) as usize];
    format!("Dggerino - {message}")
}

struct CrashDialog {
    /// The folder of the reports.
    reports: Option<PathBuf>,
    theme: Theme,
}

/// Opens the window, beside the chat.
pub(crate) fn open(cx: &mut App) {
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(SharedString::from(title(seed))),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(460.0), px(260.0)),
            cx,
        ))),
        is_resizable: false,
        app_id: Some("com.chatterino.chatterino".to_owned()),
        ..Default::default()
    };
    let dialog = CrashDialog {
        reports: crate::crash::directory().map(PathBuf::from),
        theme: Theme::built_in("Dark"),
    };
    let opened = cx.open_window(options, move |_, cx| cx.new(|_| dialog));
    cx.spawn(async move |_| {
        if let Err(error) = opened.await {
            tracing::warn!(%error, "could not tell that the last run crashed");
        }
    })
    .detach();
}

impl CrashDialog {
    fn button(&self, id: &'static str, label: &'static str) -> Stateful<Div> {
        let line = color(self.theme.color("splits.messageSeperator"));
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
}

impl Render for CrashDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reports = self.reports.clone();
        let buttons = div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .when_some(reports.clone(), |row, folder| {
                row.child(self.button("reports", "Open reports").on_click(cx.listener(
                    move |_, _: &ClickEvent, _, cx| {
                        cx.open_with_system(&folder);
                    },
                )))
            })
            .child(
                self.button("report", "Report the crash")
                    .on_click(|_, _, cx| cx.open_url(ISSUES)),
            )
            .child(
                self.button("ok", "Ok")
                    .on_click(|_, window, _| window.remove_window()),
            );
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .bg(color(self.theme.color("splits.background")))
            .text_color(color(self.theme.color("messages.textColors.regular")))
            .text_size(px(14.0))
            .line_height(px(19.0))
            .child(
                "Dggerino unexpectedly crashed and restarted. You can disable automatic \
                 restarts in the settings.",
            )
            .when_some(reports, |body, folder| {
                body.child(format!(
                    "A crash report has been saved to {}.",
                    folder.display()
                ))
            })
            .child(
                "Crash reports are only stored locally and never uploaded. Please report the \
                 crash so it can be prevented in the future.",
            )
            .child(div().flex_1())
            .child(buttons)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_seed_gives_a_title() {
        assert_eq!(title(0), "Dggerino - Oops...");
        assert_eq!(title(13), "Dggerino - Oops...");
        assert_eq!(title(12), "Dggerino - Oopsie woopsie");
    }

    #[gpui::test]
    fn the_window_opens(cx: &mut gpui::TestAppContext) {
        cx.update(open);
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
    }
}
