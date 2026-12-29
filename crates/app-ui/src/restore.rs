// SPDX-License-Identifier: MIT
//! The question asked before the chat opens when `settings.json` or `window-layout.json` can't be
//! loaded and has backups. Replaces `src/widgets/dialogs/RestoreBackupsDialog.*` and `backup::loadWithBackups`
//! (`src/util/Backup.cpp`). Owner: WP-308.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use app_core::{SettingsStore, window_layout::WindowLayout};
use chat_util::format_time::format_time_secs;
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, Context, Div, SharedString, Stateful,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, px, size,
};

use crate::{
    appearance::Saved,
    channel_view::color,
    live::{LAYOUT_FILE, open_chat},
    theme::Theme,
};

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

/// The damaged file, and what is needed to go on once it is dealt with.
enum Subject {
    /// `settings.json`, with the directory of the custom themes.
    Settings(PathBuf),
    /// `window-layout.json`, with the settings, which are loaded by then.
    Layout(Option<Box<Saved>>),
}

impl Subject {
    /// `FileData::fileKind`.
    fn kind(&self) -> &'static str {
        match self {
            Self::Settings(_) => "Settings",
            Self::Layout(_) => "Window layout",
        }
    }

    /// `FileData::fileDescription`.
    fn description(&self) -> &'static str {
        match self {
            Self::Settings(_) => {
                "This file contains the main application settings such as accounts and hotkeys."
            }
            Self::Layout(_) => {
                "This file contains the positions of open windows, their tabs and splits."
            }
        }
    }
}

struct Backup {
    path: PathBuf,
    label: SharedString,
}

struct RestoreDialog {
    subject: Subject,
    /// The file that couldn't be loaded.
    file: PathBuf,
    /// Why loading failed.
    error: String,
    /// False if this run must not save.
    may_save: bool,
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

/// Why to ask about the backups of the window layout `file`: it can't be loaded, or is missing,
/// and has some (`WindowManager::initialize` in `src/singletons/WindowManager.cpp`).
fn layout_error(file: &Path) -> Option<String> {
    let error = WindowLayout::load(file).err()?;
    if SettingsStore::backups(file).is_empty() {
        return None;
    }
    Some(if error.kind() == ErrorKind::NotFound {
        "the file is missing".to_owned()
    } else {
        error.to_string()
    })
}

/// The backups of the window layout `file`, newest first, each with whether it can be loaded.
fn layout_backups(file: &Path) -> Vec<(PathBuf, bool)> {
    SettingsStore::backups(file)
        .into_iter()
        .map(|(path, loadable)| {
            // any JSON object is loadable settings, but not a layout
            let loadable = loadable && WindowLayout::load(&path).is_ok();
            (path, loadable)
        })
        .collect()
}

/// Opens the dialog about the settings. The chat follows once something is chosen.
pub(crate) fn open(recovery: Recovery, cx: &mut App) {
    let backups = SettingsStore::backups(&recovery.file);
    let Recovery {
        file,
        themes,
        error,
        may_save,
    } = recovery;
    ask(
        Subject::Settings(themes),
        file,
        error,
        may_save,
        backups,
        None,
        cx,
    );
}

/// Opens the chat, after the question about the window layout if that is damaged. Then closes
/// `replaced`, as [`open_chat`] does.
pub(crate) fn open_with_layout(
    saved: Option<Saved>,
    replaced: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    // with `--channels` the layout is not used
    let file = saved
        .as_ref()
        .filter(|saved| saved.channels.is_empty())
        .map(|saved| saved.settings.file().with_file_name(LAYOUT_FILE));
    let damaged = file.and_then(|file| layout_error(&file).map(|error| (file, error)));
    let Some((file, error)) = damaged else {
        open_chat(saved, replaced, cx);
        return;
    };
    tracing::warn!(%error, "the window layout can't be loaded; asking about the backups");
    let may_save = saved.as_ref().is_some_and(|saved| saved.file.is_some());
    let backups = layout_backups(&file);
    let subject = Subject::Layout(saved.map(Box::new));
    ask(subject, file, error, may_save, backups, replaced, cx);
}

fn ask(
    subject: Subject,
    file: PathBuf,
    error: String,
    may_save: bool,
    all: Vec<(PathBuf, bool)>,
    replaced: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    let title = format!("Dggerino - Restore Backup of {}?", subject.kind());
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
        subject,
        file,
        error,
        may_save,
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
            title: Some(title.into()),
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
        match opened.await {
            Ok(_) => {
                if let Some(replaced) = replaced {
                    // Fails only if it is closed already.
                    let _ = replaced.update(cx, |_, window, _| window.remove_window());
                }
            }
            // Without the question nothing may be overwritten.
            Err(error) => {
                tracing::error!(%error, "could not ask about the backups");
                cx.update(|cx| open_chat(None, replaced, cx));
            }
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
        let file = &self.file;
        let loaded = SettingsStore::restore(file, &backup.path).and_then(|()| match self.subject {
            Subject::Settings(_) => SettingsStore::load(file).map(Some),
            Subject::Layout(_) => Ok(WindowLayout::load(file).map(|_| None)?),
        });
        match loaded {
            Ok(settings) => self.open(settings, window, cx),
            Err(error) => {
                // The button stays, to try again.
                self.failure = Some(format!("Failed to restore the file: {error}"));
                cx.notify();
            }
        }
    }

    /// Goes on with empty settings, or without a saved layout.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_save
            && let Err(error) = SettingsStore::discard(&self.file)
        {
            self.failure = Some(format!("Failed to discard the file: {error}"));
            cx.notify();
            return;
        }
        let settings = match self.subject {
            Subject::Settings(_) => Some(SettingsStore::empty(&self.file)),
            Subject::Layout(_) => None,
        };
        self.open(settings, window, cx);
    }

    /// Goes on with the chat, with `settings` if they were what was damaged.
    fn open(
        &mut self,
        settings: Option<SettingsStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A second click while the chat window is opening must not open another.
        if std::mem::replace(&mut self.done, true) {
            return;
        }
        let this = Some(window.window_handle());
        match &mut self.subject {
            Subject::Settings(themes) => {
                let (file, themes) = (self.file.clone(), themes.clone());
                let saved =
                    settings.map(|settings| Saved::new(settings, file, themes, self.may_save));
                open_with_layout(saved, this, cx);
            }
            Subject::Layout(saved) => open_chat(saved.take().map(|saved| *saved), this, cx),
        }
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
                "Dggerino {} failed to load: {}",
                self.subject.kind().to_lowercase(),
                self.error
            ))
            .child(self.subject.description())
            .child(question)
            .child(self.list(cx))
            .when(self.damaged, |body| {
                body.child("Some backups are damaged or otherwise unreadable.")
            })
            .children(self.failure.clone())
            .child(self.buttons(cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = r#"{"windows":[]}"#;

    /// Runs `check` on a layout file with these contents and backups, `None` for no file.
    fn with_files(name: &str, file: Option<&str>, backups: &[&str], check: impl FnOnce(&Path)) {
        let folder =
            std::env::temp_dir().join(format!("dgg-restore-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(LAYOUT_FILE);
        if let Some(text) = file {
            fs::write(&path, text).unwrap();
        }
        for (index, text) in backups.iter().enumerate() {
            fs::write(
                folder.join(format!("{LAYOUT_FILE}.bkp-{}", index + 1)),
                text,
            )
            .unwrap();
        }
        check(&path);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_layout_with_backups_is_asked_about() {
        for (name, text) in [("json", "{"), ("windows", "{}")] {
            with_files(name, Some(text), &[LAYOUT], |file| {
                assert!(layout_error(file).is_some());
            });
        }
        // also if no backup can be loaded, as in C++
        with_files("all", Some("{"), &["{"], |file| {
            assert!(layout_error(file).is_some());
        });
    }

    #[test]
    fn a_missing_layout_is_asked_about_only_with_backups() {
        with_files("missing", None, &[LAYOUT], |file| {
            assert_eq!(layout_error(file).as_deref(), Some("the file is missing"));
        });
        with_files("first-start", None, &[], |file| {
            assert_eq!(layout_error(file), None);
        });
    }

    #[test]
    fn nothing_is_asked_without_backups_or_damage() {
        with_files("no-backups", Some("{"), &[], |file| {
            assert_eq!(layout_error(file), None);
        });
        with_files("fine", Some(LAYOUT), &["{"], |file| {
            assert_eq!(layout_error(file), None);
        });
    }

    #[test]
    fn only_backups_that_are_layouts_are_loadable() {
        with_files("filter", None, &[LAYOUT, "{}", "{"], |file| {
            let loadable: Vec<bool> = layout_backups(file).iter().map(|(_, ok)| *ok).collect();
            assert_eq!(loadable, [true, false, false]);
        });
    }
}
