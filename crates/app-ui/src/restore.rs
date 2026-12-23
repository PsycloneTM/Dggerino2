// SPDX-License-Identifier: MIT
//! The question asked before the chat opens when `settings.json` can't be loaded and has
//! backups. Replaces `src/widgets/dialogs/RestoreBackupsDialog.*` and `backup::loadWithBackups`
//! (`src/util/Backup.cpp`). Owner: WP-308.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use app_core::SettingsStore;
use chat_util::format_time::format_time_secs;
use gpui::prelude::*;
use gpui::{
    App, Bounds, ClickEvent, Context, Div, SharedString, Stateful, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, px, size,
};

use crate::{appearance::Saved, channel_view::color, live::open_chat, theme::Theme};

/// What the window starts with.
#[derive(Debug)]
pub enum Start {
    /// The chat; `None` for the defaults, saving nothing.
    Chat(Option<Saved>),
    /// First the question about the backups.
    Recover(Recovery),
}

/// A settings file that couldn't be loaded.
#[derive(Debug)]
pub struct Recovery {
    /// `settings.json`.
    pub file: PathBuf,
    /// The directory of the custom themes.
    pub themes: PathBuf,
    /// Why loading failed.
    pub error: String,
    /// False if this run must not save.
    pub may_save: bool,
}

struct Backup {
    path: PathBuf,
    label: SharedString,
}

struct RestoreDialog {
    recovery: Recovery,
    /// The loadable backups, newest first.
    backups: Vec<Backup>,
    /// Whether some backups can't be loaded.
    damaged: bool,
    selected: usize,
    /// Ignore was clicked, and it is being asked whether that was meant.
    confirming: bool,
    /// What went wrong with the last choice.
    failure: Option<String>,
    /// The chat is opening.
    done: bool,
    theme: Theme,
}

/// `settings.json.bkp-1 (2026-12-22 18:30 - 2h 5m ago)`
fn label(path: &Path) -> String {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Ok(modified) = fs::metadata(path).and_then(|data| data.modified()) else {
        return name;
    };
    let Ok(timestamp) = jiff::Timestamp::try_from(modified) else {
        return name;
    };
    let date = timestamp
        .to_zoned(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d %H:%M")
        .to_string();
    let age = SystemTime::now()
        .duration_since(modified)
        .ok()
        .and_then(|age| i64::try_from(age.as_secs()).ok())
        .filter(|seconds| *seconds > 0);
    match age {
        Some(age) => format!("{name} ({date} - {} ago)", format_time_secs(age, 4)),
        None => format!("{name} ({date})"),
    }
}

/// Ends the application without touching a file, as the C++ does: going on would load and
/// overwrite settings.
fn abort() -> ! {
    std::process::exit(1)
}

/// Opens the dialog. The chat follows once something is chosen.
pub(crate) fn open(recovery: Recovery, cx: &mut App) {
    let all = SettingsStore::backups(&recovery.file);
    let damaged = all.iter().any(|(_, loadable)| !loadable);
    let backups = all
        .into_iter()
        .filter(|(_, loadable)| *loadable)
        .map(|(path, _)| Backup {
            label: label(&path).into(),
            path,
        })
        .collect();
    let dialog = RestoreDialog {
        recovery,
        backups,
        damaged,
        selected: 0,
        confirming: false,
        failure: None,
        done: false,
        theme: Theme::built_in("Dark"),
    };
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some("Dggerino - Restore Backup of Settings?".into()),
            ..Default::default()
        }),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(540.0), px(500.0)),
            cx,
        ))),
        is_resizable: false,
        app_id: Some("com.chatterino.chatterino".to_owned()),
        ..Default::default()
    };
    let opened = cx.open_window(options, move |window, cx| {
        window.on_window_should_close(cx, |_, _| abort());
        cx.new(|_| dialog)
    });
    cx.spawn(async move |cx| {
        // Without the question nothing may be overwritten.
        if let Err(error) = opened.await {
            tracing::error!(%error, "could not ask about the settings backups");
            cx.update(|cx| open_chat(None, None, cx));
        }
    })
    .detach();
}

impl RestoreDialog {
    /// Copies the selected backup over the file and opens the chat with it.
    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(backup) = self.backups.get(self.selected) else {
            return;
        };
        let file = &self.recovery.file;
        let loaded =
            SettingsStore::restore(file, &backup.path).and_then(|()| SettingsStore::load(file));
        match loaded {
            Ok(settings) => self.open(settings, self.recovery.may_save, window, cx),
            Err(error) => {
                // The button stays, to try again.
                self.failure = Some(format!("Failed to restore the file: {error}"));
                cx.notify();
            }
        }
    }

    /// Goes on with empty settings.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recovery.may_save
            && let Err(error) = SettingsStore::discard(&self.recovery.file)
        {
            self.failure = Some(format!("Failed to discard the file: {error}"));
            cx.notify();
            return;
        }
        let settings = SettingsStore::empty(&self.recovery.file);
        self.open(settings, self.recovery.may_save, window, cx);
    }

    fn open(
        &mut self,
        settings: SettingsStore,
        may_save: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A second click while the chat window is opening must not open another.
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        let saved = Saved::new(
            settings,
            self.recovery.file.clone(),
            self.recovery.themes.clone(),
            may_save,
        );
        open_chat(Some(saved), Some(window.window_handle()), cx);
    }

    fn color(&self, path: &str) -> gpui::Rgba {
        color(self.theme.color(path))
    }

    fn button(&self, id: &'static str, label: &'static str, enabled: bool) -> Stateful<Div> {
        let line = self.color("splits.messageSeperator");
        div()
            .id(id)
            .px(px(14.0))
            .py(px(3.0))
            .border_1()
            .border_color(line)
            .when(enabled, |button| {
                button.cursor_pointer().hover(move |style| style.bg(line))
            })
            .when(!enabled, |button| {
                button.text_color(self.color("messages.textColors.system"))
            })
            .child(label)
    }

    fn list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let line = self.color("splits.messageSeperator");
        let accent = self.color("accent");
        let rows: Vec<_> = self
            .backups
            .iter()
            .enumerate()
            .map(|(index, backup)| {
                div()
                    .id(("backup", index))
                    .px(px(6.0))
                    .py(px(1.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(line))
                    .when(index == self.selected, |row| row.bg(accent))
                    .child(backup.label.clone())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.selected = index;
                        cx.notify();
                    }))
            })
            .collect();
        div()
            .id("backups")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .border_1()
            .border_color(line)
            .children(rows)
    }

    fn buttons(&self, cx: &mut Context<Self>) -> Div {
        let row = div().flex().flex_none().justify_end().gap(px(8.0));
        if self.confirming {
            return row
                .child(self.button("discard", "Discard", true).on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.discard(window, cx)),
                ))
                .child(self.button("back", "Back", true).on_click(cx.listener(
                    |this, _: &ClickEvent, _, cx| {
                        this.confirming = false;
                        cx.notify();
                    },
                )));
        }
        let any = !self.backups.is_empty();
        row.child(
            self.button("restore", "Restore Backup", any)
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| this.restore(window, cx))),
        )
        .child(self.button("show", "Show", any).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                if let Some(backup) = this.backups.get(this.selected) {
                    cx.open_with_system(&backup.path);
                }
            },
        )))
        .child(self.button("ignore", "Ignore", true).on_click(cx.listener(
            |this, _: &ClickEvent, _, cx| {
                this.confirming = true;
                cx.notify();
            },
        )))
        .child(
            self.button("abort", "Abort", true)
                .on_click(|_, _, _| abort()),
        )
    }
}

impl Render for RestoreDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let question = if self.confirming {
            "Are you sure you want to discard the backup? Doing so will overwrite and discard \
             any previous settings."
        } else {
            "There are backups of this file. Do you want to restore the selected backup?"
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .bg(self.color("splits.background"))
            .text_color(self.color("messages.textColors.regular"))
            .text_size(px(14.0))
            .line_height(px(19.0))
            .child(format!(
                "Dggerino settings failed to load: {}",
                self.recovery.error
            ))
            .child("This file contains the main application settings such as accounts and hotkeys.")
            .child(question)
            .child(self.list(cx))
            .when(self.damaged, |body| {
                body.child("Some backups are damaged or otherwise unreadable.")
            })
            .children(self.failure.clone())
            .child(self.buttons(cx))
    }
}
