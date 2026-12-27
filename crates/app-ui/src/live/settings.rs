// SPDX-License-Identifier: MIT
//! The settings window: pages at the left, a search box above, Ok and Cancel below. It has the
//! settings that work here; changes show at once, and Cancel takes them back.

use dgg::site::{profile_url, site_url};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Hsla, SharedString, Stateful, Window, deferred, div, img, point, px,
    rgb, svg,
};

use super::{
    ChatWindow,
    general_rows::{GENERAL, Row},
    is_dark,
};
use crate::{
    appearance::{HeaderParts, TabPosition, TabSettings},
    poll_banner::PollSize,
    theme::Theme,
};

/// The themes built into the application.
const THEMES: [&str; 5] = ["White", "Light", "Dark", "Black", "System"];
/// The height of a row of an open dropdown.
const CHOICE_HEIGHT: f32 = 27.0;
/// The zoom levels offered, in percent.
const ZOOMS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    General,
    Accounts,
    Nicknames,
    Commands,
    Highlights,
    Ignores,
    Filters,
    Hotkeys,
    Moderation,
    LiveNotifications,
    ExternalTools,
    Plugins,
    About,
}

/// The pages at the left as C++ has them (`SettingsDialog::addTabs`): name, icon, page, and
/// whether a gap follows. About is apart, at the bottom.
const PAGES: [(&str, &str, Page, bool); 13] = [
    ("General", "settings/about.svg", Page::General, true),
    ("Accounts", "settings/accounts.svg", Page::Accounts, false),
    ("Nicknames", "settings/accounts.svg", Page::Nicknames, true),
    ("Commands", "settings/commands.svg", Page::Commands, false),
    (
        "Highlights",
        "settings/notifications.svg",
        Page::Highlights,
        false,
    ),
    ("Ignores", "settings/ignore.svg", Page::Ignores, false),
    ("Filters", "settings/filters.svg", Page::Filters, true),
    ("Hotkeys", "settings/keybinds.svg", Page::Hotkeys, false),
    (
        "Moderation",
        "settings/moderation.svg",
        Page::Moderation,
        false,
    ),
    (
        "Live Notifications",
        "settings/notification2.svg",
        Page::LiveNotifications,
        false,
    ),
    (
        "External tools",
        "settings/externaltools.svg",
        Page::ExternalTools,
        false,
    ),
    ("Plugins", "settings/plugins.svg", Page::Plugins, false),
    ("About", "settings/about.svg", Page::About, false),
];

/// What Cancel goes back to.
#[derive(Clone)]
pub(super) struct Snapshot {
    theme: String,
    scale: f32,
    on_top: bool,
    header: HeaderParts,
    tabs: TabSettings,
    poll_size: PollSize,
    live_only: bool,
    tables: std::collections::HashMap<&'static str, serde_json::Value>,
}

/// The checkboxes of the stream header: label and settings key.
const HEADER_FLAGS: [(&str, &str); 4] = [
    ("Uptime", "showUptime"),
    ("Viewer count", "showViewerCount"),
    ("Category", "showGame"),
    ("Title", "showTitle"),
];

fn header_flag<'a>(header: &'a mut HeaderParts, key: &str) -> &'a mut bool {
    match key {
        "showUptime" => &mut header.uptime,
        "showViewerCount" => &mut header.viewers,
        "showGame" => &mut header.game,
        _ => &mut header.title,
    }
}

impl ChatWindow {
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            theme: self.theme_name.clone(),
            scale: self.appearance.scale,
            on_top: self.appearance.always_on_top,
            header: self.appearance.header,
            tabs: self.appearance.tabs,
            poll_size: self.appearance.poll_size,
            live_only: self.appearance.tabs.live_only,
            tables: self.tables.clone(),
        }
    }

    fn revert(&mut self, cx: &mut Context<Self>) {
        let Some(mut before) = self.before.take() else {
            return;
        };
        if before.theme != self.theme_name {
            self.choose_theme(&before.theme, cx);
        }
        self.set_zoom(before.scale, cx);
        self.set_on_top(before.on_top, cx);
        for (_, key) in HEADER_FLAGS {
            let on = *header_flag(&mut before.header, key);
            self.set_header_flag(key, on, cx);
        }
        self.set_tab_position(before.tabs.position, cx);
        self.set_tab_close_button(before.tabs.close_button, cx);
        self.set_tab_rename(before.tabs.rename_on_click, cx);
        self.set_poll_size(before.poll_size, cx);
        if before.live_only != self.appearance.tabs.live_only {
            self.set_live_tabs_only(before.live_only, cx);
        }
        self.cell = None;
        for (path, value) in before.tables {
            if self.tables.get(path) != Some(&value) {
                self.put(path, value, cx);
            }
        }
    }

    fn choose_theme(&mut self, name: &str, cx: &mut Context<Self>) {
        name.clone_into(&mut self.theme_name);
        if name == "System" {
            self.appearance.set_system(is_dark(cx.window_appearance()));
        } else {
            self.appearance.set_theme(Theme::built_in(name));
        }
        self.apply_theme(cx);
        self.save("/appearance/theme/name", name.into());
    }

    pub(super) fn set_zoom(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.appearance.scale = scale;
        self.apply_scale(cx);
        self.save("/appearance/uiScale2", f64::from(scale).into());
    }

    pub(super) fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.always_on_top = on;
        self.save("/appearance/windowAlwaysOnTop", on.into());
        cx.notify();
    }

    fn set_tab_position(&mut self, position: TabPosition, cx: &mut Context<Self>) {
        self.appearance.tabs.position = position;
        let number: u8 = match position {
            TabPosition::Top => 0,
            TabPosition::Left => 1,
            TabPosition::Right => 2,
            TabPosition::Bottom => 3,
        };
        self.save("/appearance/tabDirection", number.into());
        cx.notify();
    }

    fn set_tab_close_button(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.tabs.close_button = on;
        self.save("/appearance/showTabCloseButton", on.into());
        cx.notify();
    }

    fn set_tab_rename(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.tabs.rename_on_click = on;
        self.save("/behaviour/disableTabRenamingOnClick", (!on).into());
        cx.notify();
    }

    fn set_poll_size(&mut self, size: PollSize, cx: &mut Context<Self>) {
        self.appearance.poll_size = size;
        // The question's text follows the size of the poll.
        self.apply_scale(cx);
        self.save("/x-dggerino/poll-size", format!("{size:?}").into());
    }

    /// The "Tab visibility" dropdown. Choosing from it also brings back hidden tabs.
    fn set_live_tabs_only(&mut self, live_only: bool, cx: &mut Context<Self>) {
        self.tabs_hidden = false;
        self.appearance.tabs.live_only = live_only;
        self.save("/appearance/tabVisibility", u8::from(live_only).into());
        cx.notify();
    }

    fn set_header_flag(&mut self, key: &str, on: bool, cx: &mut Context<Self>) {
        *header_flag(&mut self.appearance.header, key) = on;
        self.save(&format!("/appearance/splitheader/{key}"), on.into());
        cx.notify();
    }

    /// Runs `action` with the chat's window. An account change makes a new connection, which
    /// must not belong to the settings window.
    fn in_main(
        &self,
        cx: &mut Context<Self>,
        action: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let main = self.main;
        let chat = cx.entity();
        cx.defer(move |cx| {
            // Fails only while shutting down.
            let _ = main.update(cx, |_, window, cx| {
                chat.update(cx, |chat, cx| action(chat, window, cx));
            });
        });
    }

    pub(super) fn button(&self, id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id(id)
            .flex()
            .justify_center()
            .px(self.scaled(14.0))
            .py(self.scaled(3.0))
            .border_1()
            .border_color(hover)
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(label.into())
    }

    pub(super) fn heading(&self, text: impl Into<SharedString>) -> Div {
        div()
            .py(self.scaled(6.0))
            .text_size(self.scaled(20.0))
            .text_color(self.color("accent"))
            .child(text.into())
    }

    fn check_box(&self, on: bool) -> Div {
        div()
            .flex()
            .flex_none()
            .justify_center()
            .w(self.scaled(14.0))
            .h(self.scaled(14.0))
            .line_height(self.scaled(12.0))
            .bg(rgb(0x55_55_55))
            .child(if on { "✓" } else { "" })
    }

    fn checkbox(&self, id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .py(self.scaled(3.0))
            .cursor_pointer()
            .child(self.check_box(on))
            .child(label)
    }

    /// The info icon beside a label that C++ explains in a tooltip.
    fn hint(&self) -> impl IntoElement + use<> {
        img("settings/hint.svg")
            .flex_none()
            .w(self.scaled(14.0))
            .h(self.scaled(14.0))
    }

    fn label(&self, text: &'static str, hint: bool) -> Div {
        div()
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(format!("{text}:"))
            .children(hint.then(|| self.hint()))
    }

    /// The box of a dropdown or a field.
    fn value_box(&self, value: String, arrow: bool) -> Div {
        div()
            .flex()
            .justify_between()
            .min_w(self.scaled(148.0))
            .gap(self.scaled(6.0))
            .px(self.scaled(6.0))
            .py(self.scaled(2.0))
            .bg(rgb(0x55_55_55))
            .child(value)
            .children(arrow.then_some("▾"))
    }

    fn row(&self) -> Div {
        div()
            .flex()
            .justify_between()
            .items_center()
            .py(self.scaled(3.0))
    }

    /// A label with the current value at the right. The choices open over it, the current one
    /// where the value was, as a `QComboBox` does.
    pub(super) fn dropdown<T: Copy + 'static>(
        &self,
        name: &'static str,
        hint: bool,
        value: String,
        choices: Vec<(String, T)>,
        choose: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = choices.iter().position(|(label, _)| *label == value);
        let button = self
            .value_box(value, true)
            .id(name)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.dropdown = (this.dropdown != Some(name)).then_some(name);
                cx.notify();
            }));
        let list =
            (self.dropdown == Some(name)).then(|| {
                let above = self.scaled(CHOICE_HEIGHT) * selected.unwrap_or(0) as f32;
                deferred(
                    div()
                        .absolute()
                        .top(-above)
                        .right_0()
                        .min_w(self.scaled(148.0))
                        .whitespace_nowrap()
                        .occlude()
                        // black with a blue edge whatever the theme, as the C++ style sheet has it
                        .bg(rgb(0x00_00_00))
                        .text_color(rgb(0xff_ff_ff))
                        .border_1()
                        .border_color(rgb(0x66_bc_ff))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.dropdown = None;
                            cx.notify();
                        }))
                        .children(choices.into_iter().enumerate().map(
                            |(index, (label, choice))| {
                                div()
                                    .id((name, index))
                                    .flex()
                                    .items_center()
                                    .h(self.scaled(CHOICE_HEIGHT))
                                    .px(self.scaled(6.0))
                                    .cursor_pointer()
                                    .when(selected == Some(index), |row| row.bg(rgb(0x2a_82_da)))
                                    .hover(|style| style.bg(rgb(0x2a_82_da)))
                                    .child(label)
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.dropdown = None;
                                        choose(this, choice, cx);
                                    }))
                            },
                        )),
                )
                .with_priority(1)
            });
        self.row()
            .child(self.label(name, hint))
            .child(div().relative().child(button).children(list))
    }

    /// The sections of the General page, one element each, so that the list at the right can
    /// scroll to them.
    fn general_sections(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let query = self.settings_query.to_lowercase();
        let mut sections: Vec<Div> = Vec::new();
        let mut title = None;
        for row in GENERAL {
            let label = match *row {
                Row::Title(text) => {
                    sections.push(div());
                    title = Some(text);
                    continue;
                }
                Row::Sub(_) | Row::Note(_) if !query.is_empty() => continue,
                Row::Sub(text)
                | Row::Note(text)
                | Row::Button(text)
                | Row::Check(text, ..)
                | Row::Pick(text, ..)
                | Row::Field(text, ..) => text,
            };
            if !label.to_lowercase().contains(&query) {
                continue;
            }
            let element = self.general_row(*row, cx);
            if let Some(mut section) = sections.pop() {
                // The heading comes with the first row shown under it.
                if let Some(title) = title.take() {
                    section = section.child(self.heading(format!("{title}:")));
                }
                sections.push(section.child(element));
            }
        }
        sections
    }

    /// One control: working if it is ported, else as C++ shows it by default.
    fn general_row(&self, row: Row, cx: &mut Context<Self>) -> Div {
        match row {
            Row::Title(text) => self.heading(text),
            Row::Sub(text) => div()
                .py(self.scaled(4.0))
                .text_size(self.scaled(16.0))
                .text_color(self.color("accent"))
                .child(text),
            Row::Note(text) => div().py(self.scaled(3.0)).child(text),
            Row::Button(text) => div()
                .flex()
                .py(self.scaled(3.0))
                .child(self.button(text, text)),
            // plain text and a pencil, as C++ shows the font
            Row::Field(label @ "Font", value, hint) => {
                self.row().child(self.label(label, hint)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(self.scaled(8.0))
                        .child(value)
                        .child(
                            div().p(self.scaled(3.0)).bg(rgb(0x55_55_55)).child(
                                svg()
                                    .path("buttons/edit.svg")
                                    .w(self.scaled(14.0))
                                    .h(self.scaled(14.0))
                                    .text_color(rgb(0xff_ff_ff)),
                            ),
                        ),
                )
            }
            Row::Field(label, value, hint) => self
                .row()
                .child(self.label(label, hint))
                .child(self.value_box(value.to_owned(), false)),
            Row::Pick(label, value, hint) => self.general_pick(label, value, hint, cx),
            Row::Check(label, default, hint) => self.general_check(label, default, hint, cx),
        }
    }

    fn general_pick(
        &self,
        label: &'static str,
        default: &'static str,
        hint: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        match label {
            "Theme" => {
                let choices = THEMES.map(|name| (name.to_owned(), name)).to_vec();
                let choose = |this: &mut Self, name: &'static str, cx: &mut Context<Self>| {
                    this.choose_theme(name, cx);
                };
                let value = self.theme_name.clone();
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            "Zoom" => {
                let choices = ZOOMS
                    .map(|percent| {
                        let name = if percent == 100 {
                            "Default".to_owned()
                        } else {
                            format!("{percent}%")
                        };
                        (name, f32::from(percent) / 100.0)
                    })
                    .to_vec();
                let mut value = format!("{:.0}%", self.appearance.scale * 100.0);
                if value == "100%" {
                    "Default".clone_into(&mut value);
                }
                self.dropdown(label, hint, value, choices, Self::set_zoom, cx)
            }
            "Tab layout" => {
                let choices = [
                    ("Top", TabPosition::Top),
                    ("Left", TabPosition::Left),
                    ("Right", TabPosition::Right),
                    ("Bottom", TabPosition::Bottom),
                ]
                .map(|(name, position)| (name.to_owned(), position))
                .to_vec();
                let value = format!("{:?}", self.appearance.tabs.position);
                self.dropdown(label, hint, value, choices, Self::set_tab_position, cx)
            }
            "Tab visibility" => {
                let choices = [("All tabs", false), ("Only live tabs", true)]
                    .map(|(name, live_only)| (name.to_owned(), live_only))
                    .to_vec();
                let value = choices[usize::from(self.appearance.tabs.live_only)]
                    .0
                    .clone();
                self.dropdown(label, hint, value, choices, Self::set_live_tabs_only, cx)
            }
            "Destiny.gg poll size" => {
                let choices = [PollSize::Small, PollSize::Medium, PollSize::Large]
                    .map(|size| (format!("{size:?}"), size))
                    .to_vec();
                let value = format!("{:?}", self.appearance.poll_size);
                self.dropdown(label, hint, value, choices, Self::set_poll_size, cx)
            }
            _ => {
                // Greyed in C++ too while the theme doesn't follow the system.
                let greyed = matches!(label, "Dark system theme" | "Light system theme")
                    && self.theme_name != "System";
                let value = self.value_box(default.to_owned(), true);
                self.row()
                    .child(self.label(label, hint))
                    .child(value.when(greyed, |value| value.opacity(0.5)))
            }
        }
    }

    fn general_check(
        &self,
        label: &'static str,
        default: bool,
        hint: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = match label {
            "Show tab close button" => {
                let on = self.appearance.tabs.close_button;
                self.checkbox("tab-close", label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.set_tab_close_button(!on, cx),
                ))
            }
            "Always on top" => {
                let on = self.appearance.always_on_top;
                self.checkbox("on-top", "Always on top (after restart)", on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_on_top(!on, cx);
                    }))
            }
            "Disable renaming of tabs on double-click" => {
                let on = self.appearance.tabs.rename_on_click;
                self.checkbox("tab-rename", label, !on).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tab_rename(!on, cx)),
                )
            }
            _ => {
                if let Some(&(_, key)) = HEADER_FLAGS.iter().find(|(name, _)| *name == label) {
                    let mut header = self.appearance.header;
                    let on = *header_flag(&mut header, key);
                    self.checkbox(key, label, on).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.set_header_flag(key, !on, cx),
                    ))
                } else {
                    self.checkbox(label, label, default).cursor_default()
                }
            }
        };
        // The row's own element keeps the click area to the box and its label.
        div().flex().child(row.children(hint.then(|| self.hint())))
    }

    fn accounts_page(&self, cx: &mut Context<Self>) -> Div {
        let current = self.accounts.current().username().to_owned();
        let accent = self.color("accent");
        let guest = std::iter::once((String::new(), "- anonymous -".to_owned()));
        let accounts = self.accounts.accounts().iter().map(|account| {
            (
                account.username().to_owned(),
                account.display_name().to_owned(),
            )
        });
        let rows: Vec<_> = guest
            .chain(accounts)
            .enumerate()
            .map(|(index, (name, label))| {
                div()
                    .id(("account", index))
                    .px(self.scaled(6.0))
                    .cursor_pointer()
                    .when(name == current, |row| row.bg(accent))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let name = name.clone();
                        this.in_main(cx, move |this, window, cx| {
                            this.switch_account(&name, window, cx);
                        });
                    }))
            })
            .collect();
        let anonymous = current.is_empty();
        let name = current.clone();
        let mut buttons = div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(8.0))
            .py(self.scaled(8.0))
            .child(
                self.settings_button("add", "Add", true)
                    .on_click(cx.listener(Self::add_account)),
            )
            .child(
                self.settings_button("remove", "Remove", !anonymous)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if name.is_empty() {
                            return;
                        }
                        let name = name.clone();
                        this.in_main(cx, move |this, window, cx| {
                            this.accounts.remove(&name);
                            this.switch_account("", window, cx);
                        });
                    })),
            )
            .child(
                self.settings_button("key", "Get a login key…", true)
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                        cx.open_url(site_url("/profile/developer").as_str());
                    })),
            );
        if !anonymous {
            buttons = buttons.child(
                self.settings_button("profile", "My profile", true)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.open_url(profile_url(&current).as_str());
                    })),
            );
        }
        div().child(buttons).child(
            div()
                .min_h(self.scaled(420.0))
                .bg(rgb(0x33_33_33))
                .children(rows),
        )
    }

    pub(super) fn settings_body(&self, cx: &mut Context<Self>) -> Div {
        // A search filters the tables, and elsewhere looks through the general settings.
        let table = matches!(
            self.settings_page,
            Page::Nicknames
                | Page::Commands
                | Page::Highlights
                | Page::Ignores
                | Page::Filters
                | Page::Hotkeys
                | Page::Moderation
                | Page::LiveNotifications
        );
        let shown = if self.settings_query.is_empty() || table {
            self.settings_page
        } else {
            Page::General
        };
        let general = shown == Page::General;
        let pages = PAGES
            .iter()
            .enumerate()
            .map(|(index, &(label, icon, page, gap))| {
                let item = div()
                    .id(("page", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(self.scaled(10.0))
                    .h(self.scaled(30.0))
                    .px(self.scaled(5.0))
                    .cursor_pointer()
                    .when(shown == page, |item| {
                        item.bg(rgb(0x22_22_22)).text_color(self.color("accent"))
                    })
                    .child(
                        img(icon)
                            .flex_none()
                            .w(self.scaled(20.0))
                            .h(self.scaled(20.0)),
                    )
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.settings_page = page;
                        this.dropdown = None;
                        this.cell = None;
                        this.table_row = None;
                        this.settings_tab = 0;
                        this.settings_scroll.set_offset(point(px(0.0), px(0.0)));
                        this.settings_search
                            .update(cx, |input, cx| input.reset(window, cx));
                        cx.notify();
                    }));
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .when(gap, |group| group.pb(self.scaled(16.0)))
                    // About sits at the bottom
                    .when(page == Page::About, |group| group.mt_auto())
                    .child(item)
            })
            .collect::<Vec<_>>();
        let mut content = div()
            .id("settings-content")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .px(self.scaled(12.0));
        content = match shown {
            Page::General => content
                .track_scroll(&self.settings_scroll)
                .children(self.general_sections(cx)),
            Page::Accounts => content.child(self.accounts_page(cx)),
            Page::Nicknames
            | Page::Commands
            | Page::Highlights
            | Page::Ignores
            | Page::Filters
            | Page::Hotkeys
            | Page::Moderation => content.child(self.table_page(shown, cx)),
            Page::LiveNotifications => content.child(self.notifications_page(cx)),
            Page::ExternalTools => content.child(self.external_tools_page(cx)),
            Page::Plugins => content.child(self.plugins_page()),
            Page::About => content.child(self.about_page()),
        };
        // The list of sections at the right, the one at the top lit.
        let sections = general.then(|| {
            let top = self.settings_scroll.top_item();
            let titles = GENERAL.iter().filter_map(|row| match row {
                Row::Title(title) => Some(*title),
                _ => None,
            });
            div()
                .flex_none()
                .w(self.scaled(150.0))
                .px(self.scaled(8.0))
                .pt(self.scaled(6.0))
                .children(titles.enumerate().map(|(index, title)| {
                    let color: Hsla = if index == top {
                        self.color("accent").into()
                    } else {
                        rgb(0xa6_dd_f4).into()
                    };
                    div()
                        .id(("section", index))
                        .py(self.scaled(3.0))
                        // C++ leaves a gap before Beta
                        .when(title == "Beta", |item| item.mt(self.scaled(20.0)))
                        .cursor_pointer()
                        .text_color(color)
                        .child(title)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.settings_scroll.scroll_to_top_of_item(index);
                            cx.notify();
                        }))
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            // dark whatever the theme, as the C++ dialog is
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .child(self.search_box(&self.settings_search))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .id("settings-pages")
                            .flex()
                            .flex_col()
                            .flex_none()
                            .w(self.scaled(162.0))
                            .px(self.scaled(12.0))
                            .py(self.scaled(12.0))
                            .overflow_y_scroll()
                            .children(pages),
                    )
                    .child(content)
                    .children(sections),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(self.scaled(8.0))
                    .p(self.scaled(8.0))
                    .child(
                        self.settings_button("ok", "Ok", true)
                            .w(self.scaled(78.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, _| {
                                this.before = None;
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.settings_button("cancel", "Cancel", true)
                            .w(self.scaled(78.0))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.revert(cx);
                                window.remove_window();
                            })),
                    ),
            )
    }
}
