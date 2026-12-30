// SPDX-License-Identifier: MIT
//! The Live Notifications, External tools, Plugins and About pages, laid out as C++ has them.

use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, PathPromptOptions, Stateful, div, img, rgb};
use serde_json::Value;

use super::ChatWindow;
use super::notifications::{SHORTCUT, creates_shortcut};
use super::settings::{DESCRIPTION_LINE_HEIGHT, explained};

pub(super) const CHANNELS: &str = "/notifications/twitch";
pub(super) const CACHE_PATH: &str = "/cache/path";
pub(super) const SOUND_BACKEND: &str = "/sound/backend";
pub(super) const UPLOAD_ENABLED: &str = "/external/imageUploader/enabled";
pub(super) const UPLOAD_ASK: &str = "/misc/askOnImageUpload";
pub(super) const CUSTOM_SOUND: &str = "/notifications/highlightSoundPath";
pub(super) const DEFAULT_SOUND: &str = "qrc:/sounds/ping3.wav";
pub(super) const REACTION: &str = "/notifications/openFromToast";
const QUALITY: &str = "/external/streamlink/quality";
pub(super) const UPLOAD_URL: &str = "/external/imageUploader/url";
pub(super) const UPLOAD_FIELD: &str = "/external/imageUploader/formField";
pub(super) const UPLOAD_HEADERS: &str = "/external/imageUploader/headers";
pub(super) const UPLOAD_LINK: &str = "/external/imageUploader/link";
pub(super) const UPLOAD_DELETE: &str = "/external/imageUploader/deletionLink";
pub(super) const DICTIONARY: &str = "/behaviour/spellChecking/defaultDictionary";
pub(super) const SPELLING: &str = "/behaviour/spellChecking/enabled";
pub(super) const SUGGESTIONS: &str = "/behaviour/spellChecking/suggestions/count";

/// The values these pages edit, and what C++ starts them at.
pub(super) fn defaults() -> Vec<(&'static str, Value)> {
    let off = [
        "/notifications/enableFlashTaskbar",
        "/notifications/enablePlaySound",
        "/notifications/onAnyChannel",
        "/notifications/suppressInitialLive",
        "/notifications/enableToast",
        "/notifications/customPlaySound",
        "/external/streamlink/useCustomPath",
        UPLOAD_ENABLED,
        SPELLING,
        // on the General page
        crate::links::OPEN_PRIVATE,
        crate::links::SEARCH_PRIVATE,
        "/sound/miniaudio/keepEngineAlive",
        super::update::BETAS,
    ];
    let empty = [
        crate::more_settings::HISTORY_URL,
        "/external/streamlink/customPath",
        "/external/streamlink/options",
        "/external/urischeme",
        CACHE_PATH,
        UPLOAD_URL,
        UPLOAD_FIELD,
        UPLOAD_HEADERS,
        UPLOAD_LINK,
        UPLOAD_DELETE,
    ];
    let mut values: Vec<(&'static str, Value)> =
        off.iter().map(|&path| (path, false.into())).collect();
    values.extend(empty.iter().map(|&path| (path, "".into())));
    values.push((UPLOAD_ASK, true.into()));
    values.push((SHORTCUT, creates_shortcut().into()));
    values.push((CUSTOM_SOUND, DEFAULT_SOUND.into()));
    values.push((REACTION, 0.into()));
    values.push((QUALITY, "Choose".into()));
    values.push((DICTIONARY, "".into()));
    values.push((SUGGESTIONS, (-1).into()));
    values.push((SOUND_BACKEND, "Miniaudio".into()));
    values
}

impl ChatWindow {
    pub(super) fn text_value(&self, path: &str) -> String {
        let value = self.tables.get(path).and_then(Value::as_str);
        value.unwrap_or_default().to_owned()
    }

    fn is_on(&self, path: &str) -> bool {
        self.tables.get(path) == Some(&Value::Bool(true))
    }

    fn flag(&self, path: &'static str, label: &'static str, cx: &mut Context<Self>) -> Div {
        div().flex().child(self.log_check(path, label, cx))
    }

    fn note(&self, text: impl Into<gpui::SharedString>) -> Div {
        div()
            .py(self.scaled(3.0))
            .line_height(self.scaled(DESCRIPTION_LINE_HEIGHT))
            .text_color(rgb(0x99_99_99))
            .child(text.into())
    }

    fn link(&self, label: &'static str, url: &'static str) -> Stateful<Div> {
        div()
            .id(label)
            .cursor_pointer()
            .text_color(self.color("accent"))
            .underline()
            .child(label)
            .on_click(move |_, _, cx| cx.open_url(url))
    }

    /// A labelled text box. The labels of a group are `column` wide, so that its boxes line
    /// up; without it the box follows the label.
    fn field_row(
        &self,
        column: Option<f32>,
        label: &'static str,
        path: &'static str,
        hint: &'static str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .flex()
            .items_center()
            .gap(self.scaled(8.0))
            .py(self.scaled(4.0))
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .when_some(column, |label, column| label.min_w(self.scaled(column)))
                    .child(format!("{label}:")),
            )
            .child(self.text_field(path, hint, enabled, cx))
    }

    fn choose_sound(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let path = path.to_string_lossy().into_owned();
            // Fails only while shutting down.
            let _ = this.update(cx, |this, cx| this.put(CUSTOM_SOUND, path.into(), cx));
        })
        .detach();
    }

    pub(super) fn notifications_page(&self, cx: &mut Context<Self>) -> Div {
        const TABS: [&str; 2] = ["Options", "Selected Channels"];
        let reactions = [
            "Open stream in browser",
            "Open player in browser",
            "Open in streamlink",
            "Don't open",
            "Open in custom player",
        ];
        let choices: Vec<(String, u8)> = reactions
            .iter()
            .zip(0..)
            .map(|(name, number)| ((*name).to_owned(), number))
            .collect();
        let saved = self.tables.get(REACTION).and_then(Value::as_u64);
        let current = saved
            .and_then(|number| reactions.get(usize::try_from(number).ok()?))
            .copied()
            .unwrap_or("Don't open");
        let options = div()
            .child(
                "You can be informed when certain channels go live. You must be logged in to \
                 receive live notifications.",
            )
            .child("You can be informed in multiple ways:")
            // the gap of the C++ layout before its first box
            .child(div().h(self.scaled(5.0)))
            .child(self.flag("/notifications/enableFlashTaskbar", "Flash taskbar", cx))
            .child(self.flag(
                "/notifications/enablePlaySound",
                "Play sound for selected channels",
                cx,
            ))
            .child(self.flag(
                "/notifications/onAnyChannel",
                "Play sound for any channel going live",
                cx,
            ))
            .child(self.flag(
                "/notifications/suppressInitialLive",
                "Suppress live notifications on startup",
                cx,
            ))
            .child(self.flag("/notifications/enableToast", "Show notification", cx))
            .when(cfg!(windows), |options| {
                options.child(self.flag(
                    SHORTCUT,
                    "Create start menu shortcut (requires restart)",
                    cx,
                ))
            })
            .child(
                self.row()
                    .justify_start()
                    .pl(self.scaled(40.0))
                    .gap(self.scaled(14.0))
                    .child("Action when clicking on a notification:")
                    .child(self.dropdown_box(
                        "notification-action",
                        current.to_owned(),
                        choices,
                        |this: &mut Self, number: u8, cx: &mut Context<Self>| {
                            this.put(REACTION, number.into(), cx);
                        },
                        cx,
                    )),
            );
        let content = if self.settings_tab == 0 {
            options
        } else {
            div()
                .child("These are the channels for which you will be informed when they go live:")
                .child(self.table(CHANNELS, cx))
        };
        let sound = self.text_value(CUSTOM_SOUND);
        // `NotificationPage.cpp` puts it below both tabs
        let sound_row = div()
            .flex_none()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .pt(self.scaled(9.0))
                    .child(self.flag("/notifications/customPlaySound", "Custom sound", cx))
                    .child(
                        self.settings_button("select-sound", "Select custom sound file", true)
                            .w(self.scaled(356.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.choose_sound(cx);
                            })),
                    ),
            )
            .when(sound != DEFAULT_SOUND, |row| row.child(self.note(sound)));
        self.table_frame()
            .child(self.tab_pages(&TABS, content, cx))
            .child(sound_row)
    }

    pub(super) fn external_tools_page(&self, cx: &mut Context<Self>) -> Div {
        let binary = if cfg!(windows) {
            "streamlink.exe"
        } else {
            "streamlink"
        };
        let qualities = ["Choose", "Source", "High", "Medium", "Low", "Audio only"]
            .map(|name| (name.to_owned(), name))
            .to_vec();
        // The native Linux font needs a wider QFormLayout label column.
        let streamlink_column = if cfg!(any(target_os = "linux", target_os = "freebsd")) {
            172.0
        } else {
            149.0
        };
        let unix = cfg!(any(target_os = "linux", target_os = "freebsd"));
        let links = |first: Stateful<Div>| {
            div()
                .flex()
                .gap(self.scaled(6.0))
                .py(self.scaled(if unix { 2.0 } else { 3.0 }))
                .child(first)
        };
        // the blank room a group leaves below it
        let room = || div().h(self.scaled(if unix { 23.0 } else { 27.0 }));
        div()
            .child(self.heading("Streamlink:"))
            .child(self.note(
                "Streamlink is a command-line utility that pipes video streams from various \
                 services into a video player, such as VLC. Make sure to edit the configuration \
                 file before you use it!",
            ))
            .child(
                links(self.link("Website", "https://streamlink.github.io/"))
                    .child(self.link(
                        "Download",
                        "https://github.com/streamlink/streamlink/releases/latest",
                    ))
                    .child(self.link(
                        "Documentation",
                        "https://streamlink.github.io/cli.html#twitch",
                    )),
            )
            .child(self.flag(
                "/external/streamlink/useCustomPath",
                "Use custom path (Enable if using non-standard streamlink installation path)",
                cx,
            ))
            .child(self.note(format!(
                "Chatterino expects the executable to be called \"{binary}\"."
            )))
            .child(self.field_row(
                Some(streamlink_column),
                "Custom streamlink path",
                "/external/streamlink/customPath",
                "Path to folder where Streamlink executable can be found",
                self.is_on("/external/streamlink/useCustomPath"),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(8.0))
                    .py(self.scaled(4.0))
                    .child(
                        div()
                            .flex_none()
                            .min_w(self.scaled(streamlink_column))
                            .child("Preferred quality:"),
                    )
                    // as wide as the boxes above and below
                    .child(div().flex_1().flex().flex_col().child(self.dropdown_box(
                        "Preferred quality",
                        self.text_value(QUALITY),
                        qualities,
                        |this: &mut Self, quality: &'static str, cx: &mut Context<Self>| {
                            this.put(QUALITY, quality.into(), cx);
                        },
                        cx,
                    ))),
            )
            .child(self.field_row(
                Some(streamlink_column),
                "Additional options",
                "/external/streamlink/options",
                "",
                true,
                cx,
            ))
            .child(room())
            .child(self.heading("Custom stream player:"))
            .child(self.note(
                "You can open Twitch streams directly in any video player that has built-in \
                 Twitch support and its own URI Scheme.\nE.g.: IINA for macOS and PotPlayer (with \
                 extension) for Windows.\n\nWith this value set, you will get the option to \
                 \"Open in custom player\" when right-clicking a channel header.",
            ))
            .child(self.field_row(
                None,
                "Custom stream player URI Scheme",
                "/external/urischeme",
                "custom-player-scheme://",
                true,
                cx,
            ))
            .child(room())
            .child(self.heading("Image Uploader:"))
            .child(
                self.note(
                    "You can set custom host for uploading images, like imgur.com or s-ul.eu.",
                ),
            )
            .child(links(self.link(
                "Check this guide for help",
                "https://chatterino.com/help/image-uploader",
            )))
            .child(self.flag(UPLOAD_ENABLED, "Enable image uploader", cx))
            .child(self.flag(
                UPLOAD_ASK,
                "Ask for confirmation when uploading an image",
                cx,
            ))
            .child(self.field_row(Some(100.0), "Request URL", UPLOAD_URL, "", true, cx))
            .child(self.field_row(Some(100.0), "Form field", UPLOAD_FIELD, "", true, cx))
            .child(self.field_row(Some(100.0), "Extra Headers", UPLOAD_HEADERS, "", true, cx))
            .child(self.field_row(Some(100.0), "Image link", UPLOAD_LINK, "", true, cx))
            .child(self.field_row(Some(100.0), "Deletion link", UPLOAD_DELETE, "", true, cx))
            .child(self.note(
                "Export your current image uploader settings as JSON to share with others, or \
                 import settings from clipboard (compatible with ShareX .sxcu format).",
            ))
            .child(
                div()
                    .flex()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(6.0))
                    .child(
                        self.settings_button("import", "Import Settings from Clipboard", true)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.import_uploader(window, cx);
                            })),
                    )
                    .child(
                        self.settings_button("export", "Export Settings to Clipboard", true)
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.export_uploader(window, cx);
                            })),
                    ),
            )
            .child(room())
            .child(self.spelling_section(cx))
    }

    fn spelling_section(&self, cx: &mut Context<Self>) -> Div {
        // beside the settings' folder, as `Paths::dictionariesDirectory`
        let dictionaries = self.spelling.directory.clone();
        let shown = dictionaries.display().to_string().replace('\\', "/");
        let count = self
            .tables
            .get(SUGGESTIONS)
            .and_then(Value::as_i64)
            .unwrap_or(-1);
        let check = self
            .log_check(SPELLING, "Check spelling by default", cx)
            .child(self.hint(10.0));
        // `SpinBox`: -1 is no limit, and nothing goes under it
        let step = |id: &'static str, sign: &'static str, to: i64| {
            self.settings_button(id, sign, true)
                .min_w(self.scaled(24.0))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.put(SUGGESTIONS, to.max(-1).into(), cx);
                }))
        };
        div()
            .child(self.heading("Spell checker (experimental):"))
            .child(self.note(
                "Check the spelling of words in the input box of splits. Chatterino does not \
                 include dictionaries - they have to be downloaded or created manually. \
                 Chatterino expects Hunspell dictionaries in this folder. Dictionaries are pairs \
                 of .aff (affixes) and .dic (dictionary) files.",
            ))
            .child(
                self.settings_button("refresh-dictionaries", "Refresh dictionaries", true)
                    .on_click(cx.listener(|this, _, _, cx| this.spelling.refresh(cx))),
            )
            .child("Default dictionary")
            .children(
                std::iter::once(std::path::PathBuf::new())
                    .chain(self.spelling.available.iter().cloned())
                    .enumerate()
                    .map(|(i, path)| {
                        let name = path.to_string_lossy().into_owned();
                        let label = if name.is_empty() { "None" } else { &name };
                        let mark = if name == self.spelling.name {
                            "●"
                        } else {
                            "○"
                        };
                        div()
                            .id(("dictionary", i))
                            .cursor_pointer()
                            .child(format!("{mark} {label}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.put(DICTIONARY, name.clone().into(), cx)
                            }))
                    }),
            )
            .children(self.spelling.status.as_ref().map(|s| self.note(s.clone())))
            .child(
                div().flex().child(
                    div()
                        .id("dictionaries")
                        .cursor_pointer()
                        .text_color(self.color("accent"))
                        .underline()
                        .child(shown)
                        .on_click(move |_, _, cx| cx.reveal_path(&dictionaries)),
                ),
            )
            .child(div().flex().child(explained(
                check,
                "Check the spelling of words in the input box of all splits by default.",
            )))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(4.0))
                    .child(explained(
                        div()
                            .id("suggestions")
                            .flex()
                            .items_center()
                            .gap(self.scaled(6.0))
                            .child("Number of suggestions in context menu:")
                            .child(self.hint(12.0)),
                        "When right-clicking any word, show this many suggestions. If this is 0, \
                         no suggestions will be shown and if it's -1, no limit is set.",
                    ))
                    .child(div().flex_1())
                    .child(
                        self.sunken(super::settings::RING)
                            .w(self.scaled(80.0))
                            .px(self.scaled(5.0))
                            .child(count.to_string()),
                    )
                    .child(step("fewer-suggestions", "-", count - 1))
                    .child(step("more-suggestions", "+", count.saturating_add(1))),
            )
    }

    fn group(&self, title: &'static str, body: Div) -> Div {
        div().pt(self.scaled(8.0)).child(title).child(
            body.p(self.scaled(16.0))
                .border_1()
                .border_color(rgb(0x22_22_22)),
        )
    }

    pub(super) fn plugins_page(&self) -> Div {
        div()
            .pt(self.scaled(12.0))
            .px(self.scaled(8.0))
            .child(self.group(
                "General plugin settings",
                div().child(
                    "Plugins aren't part of this version, so Lua plugins made for Chatterino won't \
                 load. Your plugin files and settings are left as they are.",
                ),
            ))
    }

    pub(super) fn about_page(&self) -> Div {
        let directory = self
            .settings_file
            .as_ref()
            .and_then(|file| file.parent())
            .map(std::path::Path::to_path_buf);
        let line = |before: &'static str, label: &'static str, url: &'static str| {
            div()
                .flex()
                .gap(self.scaled(4.0))
                .child(before)
                .child(self.link(label, url))
        };
        let mut version = div()
            .child(app_core::version::full_version())
            .child(format!(
                "Running on {} ({})",
                std::env::consts::OS,
                std::env::consts::ARCH
            ));
        if let Some(directory) = directory {
            version = version
                .child(
                    div()
                        .pt(self.scaled(12.0))
                        .child("Your settings directory is located at"),
                )
                .child(
                    div()
                        .id("settings-directory")
                        .cursor_pointer()
                        .text_color(self.color("accent"))
                        .underline()
                        .child(directory.display().to_string())
                        .on_click(move |_, _, cx| cx.reveal_path(&directory)),
                );
        }
        div()
            .child(
                img("settings/aboutlogo.png")
                    .w(self.scaled(470.0))
                    .h(self.scaled(110.0)),
            )
            .child(self.group("Version", version))
            .child(
                self.group(
                    "About Chatterino…",
                    div()
                        .child(line(
                            "Chatterino Wiki can be found",
                            "here",
                            "https://wiki.chatterino.com",
                        ))
                        .child(line(
                            "All about Chatterino's",
                            "features",
                            "https://chatterino.com/#features",
                        ))
                        .child(line(
                            "Join the official Chatterino",
                            "Discord",
                            "https://discord.gg/7Y5AYhAK4z",
                        ))
                        .child(line(
                            "Join the official DGG",
                            "Destiny Discord",
                            "https://discord.com/invite/destiny",
                        )),
                ),
            )
            .child(self.group(
                "Open source software used",
                div().child(
                    "Built with Rust and GPUI. The licenses are in the LICENSES folder of the \
                     source.",
                ),
            ))
    }
}
