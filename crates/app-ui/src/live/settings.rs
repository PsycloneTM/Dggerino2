// SPDX-License-Identifier: MIT
//! The settings window: pages at the left, a search box above, Ok and Cancel below. It has the
//! settings that work here; changes show at once, and Cancel takes them back.

use std::rc::Rc;
use std::sync::PoisonError;

use gpui::prelude::*;
use gpui::{
    Background, Bounds, BoxShadow, ClickEvent, Context, DispatchPhase, Div, FontWeight,
    HighlightStyle, Hsla, InteractiveText, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, PathPromptOptions, Pixels, Point, ScrollHandle,
    SharedString, Stateful, StyledText, UnderlineStyle, Window, canvas, deferred, div, fill, img,
    linear_color_stop, linear_gradient, point, px, rgb, rgba, size,
};

use super::{
    ChatWindow,
    dialogs::{ColorTarget, color_face},
    display,
    general_rows::{GENERAL, Row, whole_section},
    general_tips, is_dark,
    pages::{CACHE_PATH, SOUND_BACKEND},
    popup::PopupKind,
};
use crate::{
    appearance::{HeaderParts, TabPosition, TabSettings},
    icons::sharp_svg,
    more_settings::{HISTORY_URL, LINK_TIPS, PERSONAL_EMOTES, PICKS},
    poll_banner::PollSize,
    theme::Theme,
};

/// The themes built into the application.
const THEMES: [&str; 5] = ["White", "Light", "Dark", "Black", "System"];
/// The height of a row of an open dropdown.
const CHOICE_HEIGHT: f32 = 27.0;
/// The blue of the headings and of the chosen page, from the C++ style sheet.
const TITLE_BLUE: u32 = 0x4f_c3_f7;
/// The blue of a link in a note.
const LINK_BLUE: u32 = 0x48_93_d8;
/// The space above the heading of every section but the first.
const SECTION_GAP: f32 = 28.0;
/// The height of a section's heading.
const HEADING_HEIGHT: f32 = 32.0;
// Qt Fusion's controls in the Linux reference captures are shorter than on Windows.
pub(super) const UNIX_CONTROLS: bool = cfg!(any(target_os = "linux", target_os = "freebsd"));
const INPUT_HEIGHT: f32 = if UNIX_CONTROLS { 22.0 } else { 25.0 };
const COMBO_HEIGHT: f32 = if UNIX_CONTROLS { 23.0 } else { 25.0 };
const CHECK_HEIGHT: f32 = if UNIX_CONTROLS { 23.0 } else { 27.0 };
/// The same with an info icon, which makes the row a little taller on Linux.
const PLAIN_CHECK_HEIGHT: f32 = if UNIX_CONTROLS { 23.0 } else { 25.0 };
const HINTED_CHECK_HEIGHT: f32 = if UNIX_CONTROLS { 25.0 } else { 27.0 };
const BUTTON_HEIGHT: f32 = if UNIX_CONTROLS { 23.0 } else { 26.0 };
pub(super) const DESCRIPTION_LINE_HEIGHT: f32 = if UNIX_CONTROLS { 17.0 } else { 19.0 };

/// The shading of a button or a dropdown in Qt's Fusion style.
pub(super) fn face() -> Background {
    linear_gradient(
        180.0,
        linear_color_stop(rgb(0x63_63_63), 0.0),
        linear_color_stop(rgb(0x52_52_52), 1.0),
    )
}

/// The dark line Fusion draws round a control.
pub(super) const RING: u32 = 0x10_10_10;

/// The light edge of a raised control. Over `face` it is lighter at the top than at the bottom.
pub(super) fn bevel() -> Hsla {
    rgba(0xff_ff_ff_1b).into()
}

/// A line of `color`, `width` wide, round the outside of a control. It takes no room.
pub(super) fn ring(width: Pixels, color: u32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgb(color).into(),
        offset: point(px(0.0), px(0.0)),
        blur_radius: px(0.0),
        spread_radius: width,
        inset: false,
    }]
}

// The arrows as Fusion anti-aliases them: `#` is solid, `+` half and `.` faint.
const COMBO_ARROW: [&str; 5] = [
    ".+++++++.",
    " +#####+ ",
    "  +###+  ",
    "   +#+   ",
    "    .    ",
];
pub(super) const SCROLL_UP: [&str; 4] = ["   ++   ", "  +##+  ", " +####+ ", "+######+"];
pub(super) const SCROLL_DOWN: [&str; 4] = ["+######+", " +####+ ", "  +##+  ", "   ++   "];

pub(super) fn paint_glyph(
    window: &mut Window,
    origin: Point<Pixels>,
    pixel: Pixels,
    rows: &[&str],
    color: u32,
) {
    for (y, row) in (0u8..).zip(rows) {
        for (x, cell) in (0u8..).zip(row.bytes()) {
            let alpha = match cell {
                b'#' => 0xff,
                b'+' => 0x80,
                b'.' => 0x30,
                _ => continue,
            };
            let at = point(
                origin.x + pixel * f32::from(x),
                origin.y + pixel * f32::from(y),
            );
            let dot = Bounds::new(at, size(pixel, pixel));
            window.paint_quad(fill(dot, rgba((color << 8) | alpha)));
        }
    }
}

/// The zoom levels offered, in percent.
const ZOOMS: [f32; 16] = [
    0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.33, 2.66, 3.0, 3.5, 4.0,
];
/// The height of a row of the zoom list, and how many rows it shows at once.
const ZOOM_ROW: f32 = 19.0;
const ZOOM_ROWS: usize = 10;

/// How the zoom box writes a level, as C++ does.
pub(super) fn zoom_label(scale: f32) -> String {
    if (scale - 1.0).abs() < 0.001 {
        "Default".to_owned()
    } else {
        format!("{scale}x")
    }
}

/// The first number in what was typed, else 1, as C++ `fuzzyToFloat` reads it.
pub(super) fn parse_zoom_text(text: &str) -> f32 {
    let from = text
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(text.len());
    let mut dot = false;
    let number: String = text[from..]
        .chars()
        .take_while(|&c| c.is_ascii_digit() || (c == '.' && !std::mem::replace(&mut dot, true)))
        .collect();
    number
        .trim_end_matches('.')
        .parse()
        .map_or(1.0, |scale: f32| scale.clamp(0.2, 10.0))
}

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
    system_names: [String; 2],
    system_pair: (Theme, Theme),
    scale: f32,
    on_top: bool,
    autostart: bool,
    header: HeaderParts,
    tabs: TabSettings,
    poll_size: PollSize,
    live_only: bool,
    display: [(&'static str, serde_json::Value); crate::appearance::OPTIONS],
    tables: std::collections::HashMap<&'static str, serde_json::Value>,
}

/// Checkboxes that only save their value and take effect through `put`: label and settings path.
const SAVED_FLAGS: [(&str, &str); 4] = [
    ("Receive beta updates", super::update::BETAS),
    (
        "Open links in incognito/private mode",
        crate::links::OPEN_PRIVATE,
    ),
    (
        "Search in incognito/private mode",
        crate::links::SEARCH_PRIVATE,
    ),
    (
        "Keep sound backend alive (requires restart)",
        "/sound/miniaudio/keepEngineAlive",
    ),
];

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

/// Shows `text` while the pointer rests on `element`.
pub(super) fn explained(element: Stateful<Div>, text: &'static str) -> Stateful<Div> {
    element.tooltip(move |_, cx| cx.new(|_| general_tips::Explanation(text.into())).into())
}

/// `ZOOM_LEVELS` of the C++ General page.
const OVERLAY_ZOOMS: [f64; 16] = [
    0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.2, 1.4, 1.6, 1.8, 2.0, 2.33, 2.66, 3.0, 3.5, 4.0,
];

impl ChatWindow {
    pub(super) fn snapshot(&self) -> Snapshot {
        Snapshot {
            theme: self.theme_name.clone(),
            system_names: [false, true].map(|dark| self.appearance.system_theme(dark).to_owned()),
            system_pair: self.appearance.system_pair(),
            scale: self.appearance.scale,
            on_top: self.appearance.always_on_top,
            autostart: self.start_with_windows,
            header: self.appearance.header,
            tabs: self.appearance.tabs,
            poll_size: self.appearance.poll_size,
            live_only: self.appearance.tabs.live_only,
            display: self.appearance.options(),
            tables: self.tables.clone(),
        }
    }

    fn revert(&mut self, cx: &mut Context<Self>) {
        let Some(mut before) = self.before.take() else {
            return;
        };
        let (light, dark) = before.system_pair;
        for (is_dark, theme) in [(false, light), (true, dark)] {
            let name = &before.system_names[usize::from(is_dark)];
            if name != self.appearance.system_theme(is_dark) {
                self.set_system_theme(is_dark, name, theme, cx);
            }
        }
        if before.theme != self.theme_name {
            self.choose_theme(&before.theme, cx);
        }
        self.set_zoom(before.scale, cx);
        self.set_on_top(before.on_top, cx);
        self.set_start_with_windows(before.autostart, cx);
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
        // only what changed, so that nothing else is written to the file
        let now = self.appearance.options();
        for ((path, value), (_, now)) in before.display.into_iter().zip(now) {
            if now != value {
                self.set_display_option(path, value, cx);
            }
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

    /// Saves the theme `System` takes on a dark or a light system, and shows it if in use.
    fn set_system_theme(&mut self, dark: bool, name: &str, theme: Theme, cx: &mut Context<Self>) {
        self.appearance.set_system_theme(dark, name, theme);
        if self.theme_name == "System" {
            self.appearance.set_system(is_dark(cx.window_appearance()));
            self.apply_theme(cx);
        }
        let path = if dark {
            crate::appearance::DARK_SYSTEM_THEME
        } else {
            crate::appearance::LIGHT_SYSTEM_THEME
        };
        self.save(path, name.into());
        cx.notify();
    }

    pub(super) fn set_zoom(&mut self, scale: f32, cx: &mut Context<Self>) {
        self.appearance.scale = scale;
        self.apply_scale(cx);
        self.save("/appearance/uiScale2", f64::from(scale).into());
    }

    pub(super) fn set_on_top(&mut self, on: bool, cx: &mut Context<Self>) {
        self.appearance.always_on_top = on;
        self.save("/appearance/windowAlwaysOnTop", on.into());
        // the main window follows at once, as in C++
        self.in_main(cx, move |_, window, cx| {
            crate::topmost::set_on_top(window, on, cx)
        });
        // so do the popup chat windows
        let popups: Vec<_> = self
            .popups
            .iter()
            .filter(|(kind, _)| matches!(kind, super::popup::PopupKind::Window(_)))
            .filter_map(|(_, handle)| *handle)
            .collect();
        cx.defer(move |cx| {
            for popup in popups {
                // fails if it was closed
                let _ = popup.update(cx, |_, window, cx| {
                    crate::topmost::set_on_top(window, on, cx);
                });
            }
        });
        cx.notify();
    }

    fn set_start_with_windows(&mut self, on: bool, cx: &mut Context<Self>) {
        if on != self.start_with_windows && crate::autostart::set(on) {
            self.start_with_windows = on;
            cx.notify();
        }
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
    pub(super) fn in_main(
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
            .pb(self.scaled(if UNIX_CONTROLS { 1.0 } else { 3.0 }))
            .text_size(self.scaled(24.0))
            .line_height(self.scaled(HEADING_HEIGHT))
            .font_family(crate::fonts::drawing_family("Segoe UI Light"))
            .text_color(rgb(TITLE_BLUE))
            .child(text.into())
    }

    pub(super) fn check_box(&self, on: bool) -> Div {
        let pixel = self.scaled(1.0);
        let tick = move || {
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    let at =
                        |x: f32, y: f32| point(bounds.left() + pixel * x, bounds.top() + pixel * y);
                    let mut path = PathBuilder::stroke(pixel * 1.7);
                    path.move_to(at(2.3, 5.3));
                    path.line_to(at(4.6, 10.0));
                    path.line_to(at(9.3, 1.2));
                    // Fails only for a path without any length.
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(0xd4_d4_d4));
                    }
                },
            )
            .size_full()
        };
        div()
            .flex_none()
            .w(self.scaled(14.0))
            .h(self.scaled(14.0))
            .border_1()
            .border_color(rgb(0x26_26_26))
            .rounded(self.scaled(2.0))
            .bg(rgb(0x33_33_33))
            .children(on.then(tick))
    }

    pub(super) fn checkbox(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        on: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .group(id)
            .debug_selector(move || format!("checkbox-{id}"))
            .tab_index(0)
            .focus_visible(|style| style.shadow(ring(self.scaled(1.0), 0x53_a0_ed)))
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .min_h(self.scaled(CHECK_HEIGHT))
            .cursor_pointer()
            // Fusion darkens the box while it is held down
            .child(
                self.check_box(on)
                    .id(id)
                    // GPUI watches the mouse for an element with a hover style, but not for one
                    // with a `group_active` style alone
                    .hover(|style| style)
                    .group_active(id, |style| style.bg(rgb(0x51_51_51))),
            )
            .child(label.into())
    }

    /// The info icon beside a label that C++ explains in a tooltip.
    pub(super) fn hint(&self, side: f32) -> impl IntoElement + use<> {
        sharp_svg("settings/hint.svg", self.scaled(side))
    }

    /// A label, with the info icon and its explanation if `hint`.
    pub(super) fn label(&self, text: &'static str, hint: bool) -> Stateful<Div> {
        div()
            .id(text)
            .when_some(general_tips::of(text).filter(|_| hint), explained)
            .flex()
            .items_center()
            .gap(self.scaled(6.0))
            .child(format!("{text}:"))
            .children(hint.then(|| self.hint(12.0)))
    }

    /// A sunken box: a dark ring, and a shade under its top edge.
    pub(super) fn sunken(&self, ring_color: u32) -> Div {
        div()
            .relative()
            .flex()
            .items_center()
            .h(self.scaled(INPUT_HEIGHT))
            .rounded(self.scaled(2.0))
            .bg(rgb(0x33_33_33))
            .shadow(ring(self.scaled(1.0), ring_color))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(self.scaled(1.0))
                    .bg(rgb(0x2f_2f_2f)),
            )
    }

    /// The box of a value that isn't picked from a list.
    fn value_box(&self, value: String) -> Div {
        self.sunken(RING)
            .min_w(self.scaled(148.0))
            .px(self.scaled(5.0))
            .child(value)
    }

    /// The arrow of a dropdown.
    pub(super) fn arrow(&self, greyed: bool) -> impl IntoElement + use<> {
        let pixel = self.scaled(1.0);
        let color = if greyed { 0x71_71_71 } else { 0xc2_c2_c2 };
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                paint_glyph(window, bounds.origin, pixel, &COMBO_ARROW, color);
            },
        )
        .flex_none()
        .w(pixel * 9.0)
        .h(pixel * 5.0)
    }

    /// A closed `QComboBox`.
    pub(super) fn combo_box(&self, value: String, greyed: bool) -> Div {
        div()
            .flex()
            .justify_between()
            .items_center()
            .min_w(self.scaled(148.0))
            .h(self.scaled(COMBO_HEIGHT))
            .border_1()
            .rounded(self.scaled(3.0))
            .overflow_hidden()
            .bg(face())
            .border_color(bevel())
            .shadow(ring(self.scaled(1.0), RING))
            .when(greyed, |combo| combo.text_color(rgb(0x7f_7f_7f)))
            .child(div().px(self.scaled(4.0)).child(value))
            .child(div().pr(self.scaled(5.0)).child(self.arrow(greyed)))
    }

    /// The line between the field and the button of a `QComboBox` that can be typed in.
    fn split_line(&self) -> Div {
        div()
            .flex_none()
            .w(self.scaled(1.0))
            .h_full()
            .bg(rgb(0x11_11_11))
    }

    /// The arrow button of a `QComboBox` that can be typed in.
    fn drop_button(&self) -> Div {
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(self.scaled(19.0))
            .h_full()
            .border_t_1()
            .border_r_1()
            .border_b_1()
            .border_color(bevel())
            .rounded_tr(self.scaled(2.0))
            .rounded_br(self.scaled(2.0))
            .bg(face())
            .child(self.arrow(false))
    }

    /// A closed `QComboBox` that can be typed in: a field, and the arrow as its own button.
    fn edit_box(&self, value: impl IntoElement) -> Div {
        self.sunken(RING)
            .w(self.scaled(148.0))
            .child(div().flex_1().min_w_0().pl(self.scaled(4.0)).child(value))
            .child(self.split_line())
            .child(self.drop_button())
    }

    /// Grey explanatory text, as a `DescriptionLabel`.
    fn description(&self) -> Div {
        div()
            .py(self.scaled(3.0))
            .line_height(self.scaled(DESCRIPTION_LINE_HEIGHT))
            .text_color(rgb(0x99_99_99))
    }

    /// A description with links, each found in the text by its words.
    fn rich_text(&self, text: &'static str, links: &'static [(&'static str, &'static str)]) -> Div {
        let style = HighlightStyle {
            color: Some(rgb(LINK_BLUE).into()),
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (ranges, urls): (Vec<_>, Vec<_>) = links
            .iter()
            .filter_map(|&(words, url)| text.find(words).map(|at| (at..at + words.len(), url)))
            .unzip();
        let styled = StyledText::new(text)
            .with_highlights(ranges.iter().map(|range| (range.clone(), style)));
        self.description().child(
            InteractiveText::new(text, styled)
                .on_click(ranges, move |index, _, cx| cx.open_url(urls[index])),
        )
    }

    /// Where the cache is, shortened as C++ does; a click opens it.
    fn cache_path(&self) -> Div {
        let Some(directory) = self.cache_directory.clone() else {
            return div();
        };
        let full = directory.display().to_string().replace('\\', "/");
        let shown = if full.chars().count() > 50 {
            format!("{}...", full.chars().take(50).collect::<String>())
        } else {
            full
        };
        self.description()
            .flex()
            .gap(self.scaled(4.0))
            .child("Cache saved at")
            .child(
                div()
                    .id("cache-path")
                    .cursor_pointer()
                    .text_color(rgb(0xff_ff_ff))
                    .underline()
                    .child(shown)
                    .on_click(move |_, _, cx| cx.open_with_system(&directory)),
            )
    }

    /// Puts `/cache/path` in use; empty is the `Cache` folder beside `Settings`.
    pub(super) fn use_cache_path(&mut self, path: &str) {
        let directory = if path.is_empty() {
            let data = self.settings_file.as_ref();
            let data = data.and_then(|file| file.parent()?.parent());
            data.map(|data| data.join("Cache"))
        } else {
            Some(std::path::PathBuf::from(path))
        };
        if let Some(directory) = directory {
            crate::emotes::set_cache_directory(directory.clone());
            self.cache_directory = Some(directory);
        }
    }

    fn choose_cache_path(cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            // Closing the dialog keeps the path, where C++ goes back to the default.
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first() else {
                return;
            };
            let path = path.to_string_lossy().into_owned();
            // Fails only while shutting down.
            let _ = this.update(cx, |this, cx| this.put(CACHE_PATH, path.into(), cx));
        })
        .detach();
    }

    fn clear_cache(&self, window: &Window, cx: &mut Context<Self>) {
        let answer = self.ask(
            "Clear cache",
            "Are you sure that you want to clear your cache? Emotes may take longer to load \
             next time Chatterino is started.",
            ["Yes", "No"],
            window,
            cx,
        );
        let Some(directory) = self.cache_directory.clone() else {
            return;
        };
        cx.spawn(async move |_, cx| {
            if matches!(answer.await, Ok(0)) {
                cx.background_executor()
                    .spawn(async move { crate::image_cache::clear(&directory) })
                    .await;
            }
        })
        .detach();
    }

    /// A push button of the General page.
    fn general_button(&self, label: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        let button = self
            .settings_button(label, label, true)
            .h(self.scaled(25.0));
        // the folder that holds `Settings`, `Cache` and `Themes`
        let data = self
            .settings_file
            .as_ref()
            .and_then(|file| file.parent()?.parent())
            .map(std::path::Path::to_path_buf);
        match data {
            Some(data) if label == "Open AppData directory" => {
                button.on_click(move |_, _, cx| cx.open_with_system(&data))
            }
            _ => match label {
                "Choose cache path" => button
                    .on_click(cx.listener(|_, _: &ClickEvent, _, cx| Self::choose_cache_path(cx))),
                "Reset" => button.on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.put(CACHE_PATH, "".into(), cx);
                })),
                "Clear Cache" => button.on_click(
                    cx.listener(|this, _: &ClickEvent, window, cx| this.clear_cache(window, cx)),
                ),
                _ => button,
            },
        }
    }

    /// The zoom box, which can be typed in, and the list under it.
    fn zoom_row(&self, name: &'static str, hint: bool, cx: &mut Context<Self>) -> Div {
        let open = self.dropdown == Some(name);
        let arrow_bounds = self.zoom_arrow.clone();
        let button = self
            .drop_button()
            .id("zoom-arrow")
            .relative()
            .cursor_pointer()
            .child(
                canvas(
                    move |bounds, _, _| arrow_bounds.set(bounds),
                    |_, (), _, _| (),
                )
                .absolute()
                .size_full(),
            )
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.dropdown = (this.dropdown != Some(name)).then_some(name);
                this.dropdown_hover = None;
                if this.dropdown.is_some() {
                    this.show_current_zoom();
                }
                cx.notify();
            }));
        let field = self
            .sunken(if self.zoom_focused { 0x66_bc_ff } else { RING })
            .w(self.scaled(148.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(self.scaled(4.0))
                    .child(self.zoom_input.clone()),
            )
            .child(self.split_line())
            .child(button)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "escape") {
                    this.dropdown = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }));
        let list = open.then(|| self.zoom_list(cx));
        self.row()
            .child(self.label(name, hint))
            .child(div().relative().child(field).children(list))
    }

    /// Scrolls the zoom list so that the level in use is among the rows shown.
    fn show_current_zoom(&self) {
        let current = zoom_label(self.appearance.scale);
        let index = ZOOMS
            .iter()
            .position(|&scale| zoom_label(scale) == current)
            .unwrap_or(0);
        let above = (index + 1).saturating_sub(ZOOM_ROWS);
        // not `scaled`: the settings are drawn at 100%
        let offset = px(-ZOOM_ROW * above as f32);
        self.zoom_scroll.set_offset(point(px(0.0), offset));
    }

    fn zoom_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let current = zoom_label(self.appearance.scale);
        let selected = ZOOMS.iter().position(|&s| zoom_label(s) == current);
        let lit = self.dropdown_hover.or(selected);
        let arrow_bounds = self.zoom_arrow.clone();
        let rows = ZOOMS
            .into_iter()
            .enumerate()
            .map(|(index, scale)| {
                div()
                    .id(("zoom", index))
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(self.scaled(ZOOM_ROW))
                    .px(self.scaled(3.0))
                    .cursor_pointer()
                    .when(lit == Some(index), |row| row.bg(rgb(0x2a_82_da)))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        if *over {
                            this.dropdown_hover = Some(index);
                            cx.notify();
                        }
                    }))
                    .child(zoom_label(scale))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.dropdown = None;
                        // the box's observer applies it
                        this.zoom_input.update(cx, |input, cx| {
                            input.set_text(&zoom_label(scale), window, cx);
                        });
                        cx.notify();
                    }))
            })
            .collect::<Vec<_>>();
        deferred(
            div()
                .absolute()
                .top(self.scaled(25.0))
                .left(-self.scaled(1.0))
                .w(self.scaled(150.0))
                .flex()
                .h(self.scaled(ZOOM_ROW) * ZOOM_ROWS as f32 + px(2.0))
                .occlude()
                .bg(rgb(0x00_00_00))
                .text_color(rgb(0xff_ff_ff))
                .border_1()
                .border_color(rgb(0x66_bc_ff))
                .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    // the arrow closes the list itself
                    if !arrow_bounds.get().contains(&event.position) {
                        this.dropdown = None;
                        cx.notify();
                    }
                }))
                .child(
                    div()
                        .id("zoom-list")
                        .flex_1()
                        .h_full()
                        .flex()
                        .flex_col()
                        .overflow_y_scroll()
                        .track_scroll(&self.zoom_scroll)
                        .children(rows),
                )
                .child(self.scrollbar(&self.zoom_scroll, &self.zoom_drag, ZOOM_ROW)),
        )
        .with_priority(1)
    }

    pub(super) fn row(&self) -> Div {
        div()
            .flex()
            .justify_between()
            .items_center()
            .py(self.scaled(4.0))
    }

    /// Draws nothing, but renders again when what `handle` scrolls has started or stopped
    /// needing the bar, which is only known once it has been laid out.
    pub(super) fn bar_watch(
        &self,
        handle: &ScrollHandle,
        shown: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let handle = handle.clone();
        let this = cx.entity_id();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                if (handle.max_offset().y > px(0.0)) != shown {
                    window.on_next_frame(move |_, cx| cx.notify(this));
                }
            },
        )
        .absolute()
        .size_0()
    }

    /// A scrollbar as Fusion draws it. It reads the scroll position while painting, after
    /// what it scrolls has been laid out.
    pub(super) fn scrollbar(
        &self,
        handle: &ScrollHandle,
        drag: &Rc<std::cell::Cell<Option<Pixels>>>,
        step: f32,
    ) -> impl IntoElement + use<> {
        self.styled_scrollbar(handle, drag, step, false)
    }

    /// [`Self::scrollbar`], or `flat`: only raised edges on what is under it, as the chatter
    /// list draws its bar under the style sheet of the input box.
    pub(super) fn styled_scrollbar(
        &self,
        handle: &ScrollHandle,
        drag: &Rc<std::cell::Cell<Option<Pixels>>>,
        step: f32,
        flat: bool,
    ) -> impl IntoElement + use<> {
        let handle = handle.clone();
        let drag = drag.clone();
        let arrow = self.scaled(13.0);
        let step = self.scaled(step);
        let pixel = self.scaled(1.0);
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let width = bounds.size.width;
                let track_top = bounds.top() + arrow;
                let track = (bounds.size.height - arrow * 2.0).max(px(0.0));
                let max = handle.max_offset().y;
                let page = handle.bounds().size.height;
                let (thumb, at) = if max > px(0.0) {
                    let thumb = (track * (page / (page + max))).max(step).min(track);
                    (thumb, (-handle.offset().y / max).clamp(0.0, 1.0))
                } else {
                    (track, 0.0)
                };
                let room = track - thumb;
                let thumb_top = track_top + room * at;

                let (left, right) = (bounds.left(), bounds.right());
                let bottom = bounds.bottom() - arrow;
                let rect = |window: &mut Window,
                            x: Pixels,
                            y: Pixels,
                            w: Pixels,
                            h: Pixels,
                            color: u32| {
                    let area = Bounds::new(point(x, y), size(w, h));
                    window.paint_quad(fill(area, rgb(color)));
                };
                let across = |from: u32, to: u32| {
                    linear_gradient(
                        90.0,
                        linear_color_stop(rgb(from), 0.0),
                        linear_color_stop(rgb(to), 1.0),
                    )
                };

                if flat {
                    // a raised edge around each button and the thumb, which starts a pixel
                    // lower than its place
                    for (top, height) in [
                        (bounds.top(), arrow),
                        (bottom, arrow),
                        (thumb_top + pixel, thumb - pixel),
                    ] {
                        let low = top + height - pixel * 2.0;
                        rect(window, left, top, width - pixel * 2.0, pixel, 0x78_78_78);
                        rect(window, left, top, pixel, height - pixel * 2.0, 0x78_78_78);
                        rect(window, right - pixel * 2.0, top, pixel, height, 0x23_23_23);
                        rect(window, left, low, width - pixel, pixel, 0x23_23_23);
                        rect(window, right - pixel, top, pixel, height, 0x14_14_14);
                        rect(
                            window,
                            left - pixel,
                            low + pixel,
                            width + pixel,
                            pixel,
                            0x14_14_14,
                        );
                    }
                    rect(window, right - pixel, thumb_top, pixel, pixel, 0x14_14_14);
                    for (top, glyph) in [(bounds.top(), SCROLL_UP), (bottom, SCROLL_DOWN)] {
                        let at = point(left + pixel * 3.0, top + pixel * 5.0);
                        paint_glyph(window, at, pixel, &glyph, 0xc0_c0_c0);
                    }
                } else {
                    // the track, shaded at its sides and next to the buttons
                    window.paint_quad(fill(bounds, rgb(0x35_35_35)));
                    for x in [left, right - pixel] {
                        rect(window, x, track_top, pixel, track, 0x2f_2f_2f);
                    }
                    rect(window, left, track_top, width, pixel, 0x1b_1b_1b);
                    rect(window, left, track_top + pixel, width, pixel, 0x2f_2f_2f);
                    rect(window, left, bottom - pixel * 2.0, width, pixel, 0x2f_2f_2f);
                    rect(window, left, bottom - pixel, width, pixel, 0x1b_1b_1b);
                    // the shadow it casts on what is at its left
                    rect(window, left - pixel, track_top, pixel, track, 0x18_18_18);

                    for (top, glyph) in [(bounds.top(), SCROLL_UP), (bottom, SCROLL_DOWN)] {
                        rect(window, left - pixel, top, pixel, arrow, 0x12_12_12);
                        let button = Bounds::new(point(left, top), size(width, arrow));
                        window.paint_quad(fill(button, across(0x5d_5d_5d, 0x5a_5a_5a)));
                        let inner = Bounds::new(
                            point(left + pixel, top + pixel),
                            size(width - pixel * 2.0, arrow - pixel * 2.0),
                        );
                        window.paint_quad(fill(inner, across(0x59_59_59, 0x54_54_54)));
                        for y in [top, top + arrow - pixel] {
                            rect(window, left, y, pixel, pixel, 0x54_54_54);
                            rect(window, right - pixel, y, pixel, pixel, 0x52_52_52);
                        }
                        let at = point(left + pixel * 3.0, top + pixel * 5.0);
                        paint_glyph(window, at, pixel, &glyph, 0xc0_c0_c0);
                    }

                    // the thumb: raised, with a dark line above and below it
                    let end = thumb_top + thumb;
                    rect(window, left - pixel, thumb_top, pixel, thumb, 0x1b_1b_1b);
                    rect(window, left, thumb_top, width, pixel, 0x14_14_14);
                    rect(window, left, end - pixel, width, pixel, 0x20_20_20);
                    let raised = thumb - pixel * 2.0;
                    rect(window, left, thumb_top + pixel, width, raised, 0x6c_6c_6c);
                    rect(
                        window,
                        right - pixel,
                        thumb_top + pixel,
                        pixel,
                        raised,
                        0x53_53_53,
                    );
                    for y in [thumb_top + pixel, end - pixel * 2.0] {
                        rect(window, right - pixel, y, pixel, pixel, 0x45_45_45);
                    }
                    let inside = size(width - pixel * 2.0, thumb - pixel * 4.0);
                    let at = point(left + pixel, thumb_top + pixel * 2.0);
                    window.paint_quad(fill(Bounds::new(at, inside), rgb(0x58_58_58)));
                }

                let scroll = {
                    let handle = handle.clone();
                    move |y: Pixels| {
                        handle.set_offset(point(handle.offset().x, y.max(-max).min(px(0.0))));
                    }
                };
                window.on_mouse_event({
                    let (handle, drag, scroll) = (handle.clone(), drag.clone(), scroll.clone());
                    move |event: &MouseDownEvent, phase, window, _| {
                        let y = event.position.y;
                        if phase != DispatchPhase::Bubble
                            || event.button != MouseButton::Left
                            || !bounds.contains(&event.position)
                        {
                            return;
                        }
                        let now = handle.offset().y;
                        if y < track_top {
                            scroll(now + step);
                        } else if y >= bottom {
                            scroll(now - step);
                        } else if y < thumb_top {
                            scroll(now + page);
                        } else if y >= thumb_top + thumb {
                            scroll(now - page);
                        } else {
                            drag.set(Some(y - thumb_top));
                        }
                        window.refresh();
                    }
                });
                window.on_mouse_event({
                    let drag = drag.clone();
                    move |event: &MouseMoveEvent, _, window, _| {
                        let Some(grab) = drag.get() else {
                            return;
                        };
                        if event.pressed_button != Some(MouseButton::Left) {
                            drag.set(None);
                        } else if room > px(0.0) {
                            let at = (event.position.y - grab - track_top) / room;
                            scroll(-max * at.clamp(0.0, 1.0));
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event({
                    let drag = drag.clone();
                    move |_: &MouseUpEvent, _, _, _| drag.set(None)
                });
            },
        )
        .flex_none()
        .w(self.scaled(13.0))
        .h_full()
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
        self.row()
            .child(self.label(name, hint))
            .child(self.dropdown_box(name, value, choices, choose, cx))
    }

    /// Makes a control a tab stop, with the blue ring while the keyboard is on it.
    pub(super) fn tab_stop(&self, control: Stateful<Div>) -> Stateful<Div> {
        let pixel = self.scaled(1.0);
        control
            .tab_index(0)
            .focus_visible(move |style| style.shadow(ring(pixel, super::dialogs::DEFAULT_EDGE)))
    }

    /// A box with a list of choices, without a label. `name` tells it from the others.
    pub(super) fn dropdown_box<T: Copy + 'static>(
        &self,
        name: &'static str,
        value: String,
        choices: Vec<(String, T)>,
        choose: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let selected = choices.iter().position(|(label, _)| *label == value);
        let keyboard_choices = choices.clone();
        let typed_in = GENERAL
            .iter()
            .any(|row| matches!(row, Row::Combo(label, ..) if *label == name));
        let button = if typed_in {
            self.edit_box(value)
        } else {
            self.combo_box(value, false)
        };
        let button = button
            .id(name)
            .tab_index(0)
            .focus_visible(|style| {
                style
                    .border_color(rgb(0x53_a0_ed))
                    .shadow(ring(self.scaled(1.0), 0x53_a0_ed))
            })
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() || keyboard_choices.is_empty() {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let open = this.dropdown == Some(name);
                let last = keyboard_choices.len() - 1;
                let current = if open {
                    this.dropdown_hover.or(selected)
                } else {
                    selected
                }
                .unwrap_or(0)
                .min(last);
                match key {
                    "up" | "down" | "home" | "end" => {
                        let next = match key {
                            "up" => current.saturating_sub(1),
                            "down" => (current + 1).min(last),
                            "home" => 0,
                            _ => last,
                        };
                        if open {
                            this.dropdown_hover = Some(next);
                        } else {
                            choose(this, keyboard_choices[next].1, cx);
                        }
                    }
                    "enter" | "space" => {
                        this.dropdown = (!open).then_some(name);
                        this.dropdown_hover = None;
                        if open {
                            choose(this, keyboard_choices[current.min(last)].1, cx);
                        }
                    }
                    "escape" if open => {
                        this.dropdown = None;
                        this.dropdown_hover = None;
                    }
                    _ => return,
                }
                // Handle activation here rather than letting the key-up click open the
                // list again, or letting Enter accept the parent dialog.
                window.prevent_default();
                cx.stop_propagation();
                cx.notify();
            }))
            .cursor_pointer()
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if matches!(event, ClickEvent::Keyboard(_)) {
                    return;
                }
                this.dropdown = (this.dropdown != Some(name)).then_some(name);
                this.dropdown_hover = None;
                cx.notify();
            }));
        // one row is lit: the one last under the mouse, else the current value
        let lit = self.dropdown_hover.or(selected);
        let list =
            (self.dropdown == Some(name)).then(|| {
                deferred(
                    div()
                        .id((name, usize::MAX))
                        .max_h(self.scaled(CHOICE_HEIGHT * 10.0))
                        .overflow_y_scroll()
                        .absolute()
                        // over the box, its top on the box's top, as the C++ opens it
                        .top_0()
                        .left_0()
                        .right_0()
                        .min_w(self.scaled(150.0))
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
                                    .px(self.scaled(7.0))
                                    .cursor_pointer()
                                    .when(lit == Some(index), |row| row.bg(rgb(0x2a_82_da)))
                                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                                        if *over {
                                            this.dropdown_hover = Some(index);
                                            cx.notify();
                                        }
                                    }))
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
        div().relative().child(button).children(list)
    }

    /// The sections of the General page, one element each, so that the list at the right can
    /// scroll to them.
    fn general_sections(&self, cx: &mut Context<Self>) -> Vec<Div> {
        let query = self.settings_query.to_lowercase();
        let mut sections: Vec<Div> = Vec::new();
        let mut title = None;
        let mut whole = false;
        for (index, &row) in GENERAL.iter().enumerate() {
            if let Row::Title(text) = row {
                whole = query.is_empty() || whole_section(&GENERAL[index..], &query);
                sections.push(div());
                title = Some(text);
                continue;
            }
            if !whole && !row.matches(&query) {
                continue;
            }
            // as in C++, not offered where the browser has no private windows we know
            if matches!(row, Row::Check(label, ..) if label.contains("incognito"))
                && !platform::incognito::is_supported()
            {
                continue;
            }
            let element = self.general_row(row, cx);
            if let Some(mut section) = sections.pop() {
                // The heading comes with the first row shown under it.
                if let Some(title) = title.take() {
                    let later = !sections.is_empty();
                    let heading = self.heading(format!("{title}:"));
                    section =
                        section.child(heading.when(later, |h| h.pt(self.scaled(SECTION_GAP))));
                }
                sections.push(section.child(element));
            }
        }
        sections
    }

    /// The section lit in the list at the right: as in C++, the first whose heading has not
    /// scrolled out of view, else the last.
    fn section_at_top(&self) -> usize {
        let scroll = &self.settings_scroll;
        // nothing has been laid out yet
        if scroll.bounds_for_item(0).is_none() {
            return 0;
        }
        let top = scroll.bounds().top() - scroll.offset().y;
        let count = GENERAL
            .iter()
            .filter(|row| matches!(row, Row::Title(_)))
            .count();
        (0..count)
            .find(|&index| {
                let gap = if index == 0 { 0.0 } else { SECTION_GAP };
                scroll.bounds_for_item(index).is_some_and(|section| {
                    // a section that a search emptied has no height
                    section.size.height > px(0.0)
                        && section.top() + self.scaled(gap + HEADING_HEIGHT) > top
                })
            })
            .unwrap_or(count.saturating_sub(1))
    }

    /// Puts a section's heading at the top of the page, as C++ does. The offset is set here and
    /// not with `scroll_to_top_of_item`, which waits for the next layout: the list at the right
    /// would be drawn before it, with the old section lit.
    fn scroll_to_section(&self, index: usize) {
        let scroll = &self.settings_scroll;
        let Some(section) = scroll.bounds_for_item(index) else {
            return;
        };
        // not `scaled`: the settings are drawn at 100%, and a click comes after drawing
        let gap = if index == 0 { 0.0 } else { SECTION_GAP };
        let y = scroll.bounds().top() - section.top() - px(gap);
        let y = y.max(-scroll.max_offset().y).min(px(0.0));
        scroll.set_offset(point(scroll.offset().x, y));
    }

    /// One control: working if it is ported, else as C++ shows it by default.
    fn general_row(&self, row: Row, cx: &mut Context<Self>) -> Div {
        match row {
            Row::Title(text) => self.heading(text),
            Row::Sub(text) => div()
                .py(self.scaled(4.0))
                .text_size(self.scaled(16.0))
                .font_family(crate::fonts::drawing_family("Segoe UI Light"))
                .text_color(rgb(TITLE_BLUE))
                .child(format!("{text}:")),
            Row::Note(text) => self.description().child(text),
            Row::Rich(text, links) => self.rich_text(text, links),
            Row::Detail(text, links) => self.rich_text(text, links).pl(self.scaled(10.0)),
            Row::CachePath => self.cache_path(),
            Row::Line => div()
                .my(self.scaled(6.0))
                .h(self.scaled(1.0))
                .bg(rgb(0x55_55_55)),
            Row::Button(text) => div()
                .flex()
                .py(self.scaled(2.0))
                .child(self.general_button(text, cx)),
            Row::Buttons(labels) => div()
                .flex()
                .gap(self.scaled(8.0))
                .py(self.scaled(2.0))
                .children(labels.iter().map(|&label| self.general_button(label, cx))),
            Row::Combo(label @ "Zoom", _, hint) => self.zoom_row(label, hint, cx),
            Row::Combo(label @ "Zoom factor", _, hint) => self.overlay_zoom(label, hint, cx),
            Row::Field(label @ "Background opacity (0-255)", _, hint) => {
                self.overlay_opacity(label, hint, cx)
            }
            Row::Combo(label, value, hint) | Row::Field(label, value, hint)
                if display::COMBOS.contains(&label)
                    || PICKS.iter().any(|pick| pick.label == label) =>
            {
                self.general_pick(label, value, hint, cx)
            }
            Row::Combo(label, value, hint) => self
                .row()
                .child(self.label(label, hint))
                .child(self.edit_box(value)),
            Row::Input(label @ ("Search engine URL" | "Search engine name"), _, hint) => {
                let path = if label == "Search engine URL" {
                    crate::appearance::SEARCH_URL
                } else {
                    crate::appearance::SEARCH_NAME
                };
                let enabled = self.appearance.search_enabled;
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .py(self.scaled(4.0))
                    .child(self.label(label, hint).flex_none())
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .child(self.text_field(path, "", enabled, cx)),
                    )
            }
            Row::Input(label @ "Message history URL", placeholder, hint) => div()
                .flex()
                .items_center()
                .gap(self.scaled(6.0))
                .py(self.scaled(4.0))
                .child(self.label(label, hint).flex_none())
                .child(div().flex().flex_1().min_w_0().child(self.text_field(
                    HISTORY_URL,
                    placeholder,
                    true,
                    cx,
                ))),
            Row::Input(label, placeholder, hint) => div()
                .flex()
                .items_center()
                .gap(self.scaled(6.0))
                .py(self.scaled(4.0))
                .child(self.label(label, hint).flex_none())
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .h(self.scaled(25.0))
                        .px(self.scaled(5.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .bg(rgb(0x33_33_33))
                        .text_color(rgb(0x7f_7f_7f))
                        .child(placeholder),
                ),
            Row::Color(label @ "Line color", _) => {
                let saved = self.tables.get(crate::appearance::LINE_COLOR);
                let saved = saved
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_owned();
                let shown = self.appearance.look.line_color;
                let color = shown.map_or([0, 0, 0, 0xff], |color| {
                    [color.r, color.g, color.b, color.a]
                });
                self.row().child(self.label(label, false)).child(
                    div()
                        .id("line-color")
                        .w(self.scaled(50.0))
                        .h(self.scaled(30.0))
                        .cursor_pointer()
                        .child(color_face(color))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.open_color_dialog(ColorTarget::Line, &saved, cx);
                        })),
                )
            }
            Row::Color(label, color) => self.row().child(self.label(label, false)).child(
                div()
                    .w(self.scaled(50.0))
                    .h(self.scaled(23.0))
                    .border_1()
                    .border_color(rgb(0x76_76_76))
                    .bg(rgb(color)),
            ),
            // the font and a button for the dialog, as `FontSettingWidget`
            Row::Field(label @ "Font", _, hint) => {
                let fonts = &self.appearance.fonts;
                let value = format!("{}, {}pt", fonts.family, fonts.size);
                self.row().child(self.label(label, hint)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(self.scaled(8.0))
                        .child(value)
                        .child(
                            div()
                                .id("pick-font")
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(self.scaled(22.0))
                                .bg(face())
                                .border_1()
                                .rounded(self.scaled(3.0))
                                .border_color(bevel())
                                .cursor_pointer()
                                .child(sharp_svg("buttons/edit.svg", self.scaled(14.0)))
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                    this.open_font_dialog(cx);
                                })),
                        ),
                )
            }
            Row::Field(label, value, hint)
                if label.ends_with("scrollback limit (requires restart)") =>
            {
                self.general_pick(label, value, hint, cx)
            }
            Row::Field(label, value, hint) => self
                .row()
                .child(self.label(label, hint))
                .child(self.value_box(value.to_owned())),
            Row::Pick(label, value, hint) => self.general_pick(label, value, hint, cx),
            Row::Check(label, default, hint) => self.general_check(label, default, hint, cx),
        }
    }

    fn overlay_zoom(&self, label: &'static str, hint: bool, cx: &mut Context<Self>) -> Div {
        let named = |scale: f64| {
            if (scale - 1.0).abs() < 0.001 {
                "Default".to_owned()
            } else {
                format!("{scale}x")
            }
        };
        let choices = OVERLAY_ZOOMS.map(|scale| (named(scale), scale)).to_vec();
        let value = named((f64::from(self.appearance.overlay.scale) * 100.0).round() / 100.0);
        let choose = |this: &mut Self, scale: f64, cx: &mut Context<Self>| {
            this.set_display_option(crate::appearance::OVERLAY_SCALE, scale.into(), cx);
        };
        self.dropdown(label, hint, value, choices, choose, cx)
    }

    fn overlay_opacity(&self, label: &'static str, hint: bool, cx: &mut Context<Self>) -> Div {
        let choices = [0u8, 25, 50, 75, 100, 150, 200, 255]
            .map(|opacity| (opacity.to_string(), opacity))
            .to_vec();
        let value = self.appearance.overlay.background_opacity.to_string();
        let choose = |this: &mut Self, opacity: u8, cx: &mut Context<Self>| {
            this.set_display_option(crate::appearance::OVERLAY_OPACITY, opacity.into(), cx);
        };
        self.dropdown(label, hint, value, choices, choose, cx)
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
            "Dark system theme" | "Light system theme" => {
                let dark = label == "Dark system theme";
                let value = self.appearance.system_theme(dark).to_owned();
                // As in C++, only of use while the theme follows the system.
                if self.theme_name != "System" {
                    return self
                        .row()
                        .child(self.label(label, hint))
                        .child(self.combo_box(value, true));
                }
                let choices = THEMES
                    .into_iter()
                    .filter(|&name| name != "System")
                    .map(|name| (name.to_owned(), name))
                    .collect();
                let choose: fn(&mut Self, &'static str, &mut Context<Self>) = if dark {
                    |this, name, cx| {
                        this.set_system_theme(true, name, Theme::built_in(name), cx);
                    }
                } else {
                    |this, name, cx| {
                        this.set_system_theme(false, name, Theme::built_in(name), cx);
                    }
                };
                self.dropdown(label, hint, value, choices, choose, cx)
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
            "Sound backend (requires restart)" => {
                let choices = ["Miniaudio", "Null"]
                    .map(|name| (name.to_owned(), name))
                    .to_vec();
                let value = self.tables.get(SOUND_BACKEND).and_then(|v| v.as_str());
                let value = value.unwrap_or(default).to_owned();
                let choose = |this: &mut Self, name: &'static str, cx: &mut Context<Self>| {
                    this.put(SOUND_BACKEND, name.into(), cx);
                };
                self.dropdown(label, hint, value, choices, choose, cx)
            }
            _ => {
                if let Some(pick) = self.display_pick(label, hint, cx) {
                    return pick;
                }
                self.row()
                    .child(self.label(label, hint))
                    .child(self.combo_box(default.to_owned(), false))
            }
        }
    }

    /// `GeneralPage.cpp` names the key that opens the settings without the button.
    fn preferences_button_label(&self, label: &str) -> String {
        let hotkeys = self
            .rules
            .hotkeys
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let key = hotkeys
            .hotkeys()
            .iter()
            .find(|hotkey| hotkey.action == "openSettings")
            .map(|hotkey| hotkey.key_sequence.as_str())
            .filter(|key| !key.is_empty());
        match key {
            Some(key) => format!("{label} ({key} to show)"),
            None => format!("{label} (no key bound to open them otherwise)"),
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
            // C++ greys this out until links open that way (`conditionallyEnabledBy`)
            "Open streams and players in incognito/private mode"
                if self
                    .tables
                    .get(crate::links::OPEN_PRIVATE)
                    .and_then(|saved| saved.as_bool())
                    != Some(true) =>
            {
                self.checkbox(label, label, default)
                    .cursor_default()
                    .text_color(rgb(0x7f_7f_7f))
            }
            "Show tab close button" => {
                let on = self.appearance.tabs.close_button;
                self.checkbox("tab-close", label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.set_tab_close_button(!on, cx),
                ))
            }
            // both are ticked while the button is not hidden
            "Show preferences button" => {
                let hidden = self.appearance.hide_preferences_button;
                let label = self.preferences_button_label(label);
                self.checkbox("preferences-button", label, !hidden)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let key = crate::appearance::HIDE_PREFERENCES_BUTTON;
                        this.set_display_option(key, (!hidden).into(), cx);
                    }))
            }
            "Show user button" => {
                let hidden = self.appearance.hide_user_button;
                self.checkbox("user-button", label, !hidden)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let key = crate::appearance::HIDE_USER_BUTTON;
                        this.set_display_option(key, (!hidden).into(), cx);
                    }))
            }
            "Always on top" => {
                let on = self.appearance.always_on_top;
                self.checkbox("on-top", label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.set_on_top(!on, cx);
                    },
                ))
            }
            "Start with Windows" if cfg!(windows) => {
                let on = self.start_with_windows;
                self.checkbox("autostart", label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| this.set_start_with_windows(!on, cx),
                ))
            }
            // ticked while moderation messages are not hidden
            "Show moderation messages" => {
                let hidden = self.appearance.hide_moderation;
                self.checkbox("mod-messages", label, !hidden)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let key = crate::appearance::HIDE_MODERATION;
                        this.set_display_option(key, (!hidden).into(), cx);
                    }))
            }
            "Disable renaming of tabs on double-click" => {
                let on = self.appearance.tabs.rename_on_click;
                self.checkbox("tab-rename", label, !on).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.set_tab_rename(!on, cx)),
                )
            }
            "Restart on crash (requires restart)" => {
                let on = crate::crash::restarts();
                self.checkbox("restart-on-crash", label, on)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        crate::crash::set_restarts(!on);
                        cx.notify();
                    }))
            }
            // the box of the emotes; that of the link previews is off by default
            "Enable" if default => {
                let on = self.appearance.emote_images;
                self.checkbox("emote-images", label, on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let key = crate::appearance::EMOTE_IMAGES;
                        this.set_display_option(key, (!on).into(), cx);
                    }))
            }
            "Enable" => {
                let on = self.appearance.more.is_on(LINK_TIPS.path);
                self.checkbox("link-tips", label, on).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.set_display_option(LINK_TIPS.path, (!on).into(), cx);
                    },
                ))
            }
            // the second checkbox of this name
            label if label == PERSONAL_EMOTES.label && hint => {
                let on = self.appearance.more.is_on(PERSONAL_EMOTES.path);
                self.checkbox("personal-emotes", label, on)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.set_display_option(PERSONAL_EMOTES.path, (!on).into(), cx);
                    }))
            }
            _ => {
                if let Some(&(_, path)) = SAVED_FLAGS.iter().find(|(name, _)| *name == label) {
                    let on = self.tables.get(path).and_then(|v| v.as_bool()) == Some(true);
                    self.checkbox(label, label, on).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.put(path, (!on).into(), cx),
                    ))
                } else if let Some(&(_, key)) = HEADER_FLAGS.iter().find(|(name, _)| *name == label)
                {
                    let mut header = self.appearance.header;
                    let on = *header_flag(&mut header, key);
                    self.checkbox(key, label, on).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| this.set_header_flag(key, !on, cx),
                    ))
                } else if let Some((path, on)) = self.display_check(label) {
                    self.checkbox(label, label, on).on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.set_display_option(path, (!on).into(), cx);
                        },
                    ))
                } else {
                    self.checkbox(label, label, default).cursor_default()
                }
            }
        };
        // The row's own element keeps the click area to the box and its label.
        div().flex().child(
            row.min_h(self.scaled(if hint {
                HINTED_CHECK_HEIGHT
            } else {
                PLAIN_CHECK_HEIGHT
            }))
            .when_some(general_tips::of(label).filter(|_| hint), explained)
            .children(hint.then(|| self.hint(10.0))),
        )
    }

    fn accounts_page(&self, cx: &mut Context<Self>) -> Div {
        // as in `AccountModel`: the accounts of each site below its name
        let twitch = self.twitch_accounts();
        let kick = self.kick_accounts.list.iter();
        let kick: Vec<_> = kick.map(|account| account.username.clone()).collect();
        let accounts = self.accounts.accounts();
        let before_dgg = twitch.len() + kick.len();
        let selected = self.table_row;
        let of_twitch = selected.and_then(|row| twitch.get(row).cloned());
        let of_kick = selected.and_then(|row| kick.get(row.checked_sub(twitch.len())?).cloned());
        let of_dgg = selected.and_then(|row| accounts.get(row.checked_sub(before_dgg)?));
        let of_dgg = of_dgg.map(|account| account.username().to_owned());
        let buttons = div()
            .flex()
            .gap(self.scaled(8.0))
            .pt(self.scaled(11.0))
            .pb(self.scaled(8.0))
            .child(
                self.settings_button("add", "Add", true)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.open_popup(PopupKind::Login, cx);
                    })),
            )
            .child(
                self.settings_button("remove", "Remove", true)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if let Some(name) = &of_twitch {
                            this.table_row = None;
                            this.change_twitch_accounts(cx, |accounts| accounts.remove(name));
                        } else if let Some(name) = of_kick.clone() {
                            this.table_row = None;
                            this.in_main(cx, move |this, _, cx| {
                                this.remove_kick_account(&name, cx);
                            });
                        } else if let Some(name) = of_dgg.clone() {
                            this.table_row = None;
                            this.in_main(cx, move |this, window, cx| {
                                this.remove_account(&name, window, cx);
                            });
                        }
                    })),
            );
        let accent = self.color("accent");
        let row = |index: usize, name: String| {
            div()
                .id(("account", index))
                .px(self.scaled(6.0))
                .cursor_pointer()
                .when(self.table_row == Some(index), |row| row.bg(accent))
                .child(name)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.table_row = Some(index);
                    cx.notify();
                }))
        };
        let site = |name: &'static str| {
            div()
                .px(self.scaled(6.0))
                .text_size(self.scaled(21.0))
                .line_height(self.scaled(30.0))
                .font_weight(FontWeight::LIGHT)
                .child(name)
        };
        let dgg = accounts.iter();
        let dgg = dgg.map(|account| account.display_name().to_owned());
        let sites = [("Twitch", twitch), ("Kick", kick), ("Dgg", dgg.collect())];
        let mut list = div()
            .flex_1()
            .min_h(self.scaled(448.0))
            // the frame of the list, which has its colour, is outside the page's margin
            .when(UNIX_CONTROLS, |list| list.m(-self.scaled(1.0)))
            .bg(rgb(0x33_33_33));
        let mut index = 0;
        for (name, accounts) in sites {
            if !accounts.is_empty() {
                list = list.child(site(name));
            }
            for account in accounts {
                list = list.child(row(index, account));
                index += 1;
            }
        }
        // the list takes the room that is left, as in C++
        div()
            .flex()
            .flex_col()
            .min_h_full()
            .pb(self.scaled(if UNIX_CONTROLS { 10.0 } else { 9.0 }))
            .child(buttons.flex_none())
            .child(list)
    }

    pub(super) fn settings_body(&self, cx: &mut Context<Self>) -> Div {
        let typed = !self.settings_search.read(cx).content.is_empty();
        let clear = typed.then(|| {
            div()
                .id("clear-settings-search")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(self.scaled(22.0))
                .child(img("buttons/clearSearch.png").size(self.scaled(16.0)))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    let search = this.settings_search.clone();
                    search.update(cx, |input, cx| input.set_text("", window, cx));
                }))
        });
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
                    .gap(self.scaled(9.0))
                    .h(self.scaled(30.0))
                    .px(self.scaled(6.0))
                    .cursor_pointer()
                    .when(shown == page, |item| {
                        item.bg(rgb(0x22_22_22)).text_color(rgb(TITLE_BLUE))
                    })
                    .child(sharp_svg(icon, self.scaled(20.0)))
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.settings_page = page;
                        this.dropdown = None;
                        this.cell = None;
                        this.table_row = None;
                        this.settings_tab = 0;
                        this.settings_scroll.set_offset(point(px(0.0), px(0.0)));
                        this.table_scroll.set_offset(point(px(0.0), px(0.0)));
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
            .px(self.scaled(9.0));
        content = match shown {
            // a panel a shade lighter than the window, its text clear of the scrollbar
            Page::General | Page::ExternalTools => content
                .h_full()
                .bg(rgb(0x161616))
                .pl(self.scaled(9.0))
                .pr(self.scaled(11.0))
                .py(self.scaled(if UNIX_CONTROLS { 7.0 } else { 9.0 }))
                .track_scroll(&self.settings_scroll)
                .map(|content| match shown {
                    Page::General => content.children(self.general_sections(cx)),
                    _ => content.child(self.external_tools_page(cx)),
                }),
            Page::Accounts => content.h_full().child(self.accounts_page(cx)),
            Page::Nicknames
            | Page::Commands
            | Page::Highlights
            | Page::Ignores
            | Page::Filters
            | Page::Hotkeys
            | Page::Moderation => content.h_full().child(self.table_page(shown, cx)),
            Page::LiveNotifications => content.h_full().child(self.notifications_page(cx)),
            Page::Plugins => content.child(self.plugins_page()),
            Page::About => content
                .h_full()
                .pt(self.scaled(8.0))
                .track_scroll(&self.settings_scroll)
                .child(self.about_page()),
        };
        // both scroll in a panel with a scrollbar of its own
        let panel = general || shown == Page::ExternalTools;
        let content = if panel {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .pl(self.scaled(18.0))
                // C++ keeps the scrollbar of External tools further in
                .when(!general, |panel| panel.pr(self.scaled(17.0)))
                .py(self.scaled(19.0))
                .child(content)
                .child(self.scrollbar(&self.settings_scroll, &self.settings_drag, 20.0))
        } else if shown == Page::About {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .pr(self.scaled(9.0))
                .pt(self.scaled(11.0))
                .pb(self.scaled(9.0))
                .child(content)
                .child(self.scrollbar(&self.settings_scroll, &self.settings_drag, 20.0))
        } else {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(content.min_h_0())
        };
        // The list of sections at the right, the one at the top lit.
        let sections = general.then(|| {
            let top = self.section_at_top();
            let titles: Vec<_> = GENERAL
                .iter()
                .filter_map(|row| match row {
                    Row::Title(title) => Some(*title),
                    _ => None,
                })
                .collect();
            let family = crate::fonts::drawing_family("Segoe UI Light");
            let font = gpui::font(family.clone());
            let system = gpui::WindowTextSystem::new(cx.text_system().clone());
            let font_id = system.resolve_font(&font);
            let line_height = (f32::from(system.ascent(font_id, self.scaled(15.0)))
                + f32::from(system.descent(font_id, self.scaled(15.0))))
            .ceil()
            .max(f32::from(self.scaled(if UNIX_CONTROLS {
                18.0
            } else {
                20.0
            })));
            let width = titles
                .iter()
                .map(|title| {
                    let run = gpui::TextRun {
                        len: title.len(),
                        font: font.clone(),
                        color: Default::default(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    f32::from(
                        system
                            .shape_line((*title).into(), self.scaled(15.0), &[run], None)
                            .width(),
                    )
                })
                .fold(0.0_f32, f32::max);
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width.ceil()) + self.scaled(if cfg!(windows) { 30.0 } else { 40.0 }))
                .pl(self.scaled(22.0))
                .pt(self.scaled(25.0))
                .whitespace_nowrap()
                .text_size(self.scaled(15.0))
                .font_family(family)
                .children(titles.into_iter().enumerate().map(|(index, title)| {
                    let color: Hsla = if index == top {
                        rgb(0x00_ab_f4).into()
                    } else {
                        rgb(0xa6_dd_f4).into()
                    };
                    div()
                        .id(("section", index))
                        .debug_selector(move || format!("settings-section-{index}"))
                        .h(px(line_height))
                        .mb(self.scaled(6.0))
                        // C++ leaves a gap before Beta
                        .when(title == "Beta", |item| item.mt(self.scaled(24.0)))
                        .cursor_pointer()
                        .text_color(color)
                        .child(title)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.scroll_to_section(index);
                            cx.notify();
                        }))
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(self.scaled(12.0))
            // dark whatever the theme, as the C++ dialog is
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .child(
                self.sunken(RING)
                    // the blue ring of a focused line edit
                    .track_focus(&self.settings_search.read(cx).focus_handle)
                    .focus({
                        let ring = ring(self.scaled(1.0), 0x53_a0_ed);
                        move |style| style.shadow(ring)
                    })
                    .flex_none()
                    .mb(self.scaled(12.0))
                    .px(self.scaled(4.0))
                    .child(div().flex_1().child(self.settings_search.clone()))
                    .children(clear),
            )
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
                            .w(self.scaled(150.0))
                            .pt(self.scaled(21.0))
                            .pb(self.scaled(20.0))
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
                    .pt(self.scaled(12.0))
                    .child(
                        self.settings_button("ok", "Ok", true)
                            .w(self.scaled(78.0))
                            .h(self.scaled(BUTTON_HEIGHT))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.before = None;
                                this.close_dialogs(cx);
                                window.remove_window();
                            })),
                    )
                    .child(
                        self.settings_button("cancel", "Cancel", true)
                            .w(self.scaled(78.0))
                            .h(self.scaled(BUTTON_HEIGHT))
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                this.close_dialogs(cx);
                                this.revert(cx);
                                window.remove_window();
                            })),
                    ),
            )
    }
}
