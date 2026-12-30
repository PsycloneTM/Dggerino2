// SPDX-License-Identifier: MIT
//! The window with the Twitch channels that the user follows, live or not. Port of
//! `FollowedChannelsWindow.cpp`. Owner: WP-410.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Duration;

use chat_util::helpers::localize_number;
use gpui::prelude::*;
use gpui::{
    ClickEvent, ClipboardItem, Context, Div, Entity, MouseButton, MouseDownEvent, Pixels, Point,
    ScrollHandle, Stateful, Window, div, px, rgb,
};
use jiff::Timestamp;
use twitch_helix::{FollowedChannel, Stream};

use chat_layout::measure::TextMeasurer;
use chat_model::font_style::FontStyle;

use super::{
    ChatWindow, PopupKind,
    change_channel::twitch_split,
    embeds::{ALTERNATE, BASE, GREYED, ROW_HEIGHT, column_width, moved, rows_in},
    embeds_input_style,
    surfaces::MAIN,
    tabs::empty_tab,
};
use crate::fonts::GpuiMeasurer;
use crate::input;
use crate::twitch::Followed;

/// How often the live channels are asked for.
const REFRESH: Duration = Duration::from_secs(60);
/// All channels are asked for every so many times.
const REFRESH_CHANNELS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Channel,
    Viewers,
    Uptime,
    Category,
    Title,
}

const COLUMNS: [(&str, Column); 5] = [
    ("Channel", Column::Channel),
    ("Viewers", Column::Viewers),
    ("Uptime", Column::Uptime),
    ("Category", Column::Category),
    ("Title", Column::Title),
];

/// What Twitch answered last, and whether it is asked again.
struct Answer<T> {
    /// By the ID of the channel. An error leaves what there was.
    found: BTreeMap<String, T>,
    error: Option<String>,
    /// The number of the request that is under way.
    asked: Option<u64>,
}

impl<T> Default for Answer<T> {
    fn default() -> Self {
        Self {
            found: BTreeMap::new(),
            error: None,
            asked: None,
        }
    }
}

impl<T> Answer<T> {
    fn arrived(&mut self, number: u64, answer: Result<Vec<T>, String>, id: fn(&T) -> &str) {
        if self.asked != Some(number) {
            // for a request before, or another user
            return;
        }
        self.asked = None;
        match answer {
            Ok(found) => {
                self.found = found
                    .into_iter()
                    .map(|one| (id(&one).to_owned(), one))
                    .collect();
            }
            Err(error) => self.error = Some(error),
        }
    }
}

/// A line of the table.
struct Row<'a> {
    login: &'a str,
    name: &'a str,
    stream: Option<&'a Stream>,
    /// Seconds since the stream began.
    uptime: Option<i64>,
}

impl Row<'_> {
    fn cells(&self) -> [String; 5] {
        let Some(stream) = self.stream else {
            return [
                self.name.to_owned(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            ];
        };
        let uptime = self.uptime.map(|seconds| {
            let minutes = seconds / 60;
            format!("{}h {}m", minutes / 60, minutes % 60)
        });
        [
            self.name.to_owned(),
            localize_number(stream.viewer_count),
            uptime.unwrap_or_default(),
            stream.game_name.clone(),
            stream.title.clone(),
        ]
    }

    fn has(&self, query: &str) -> bool {
        let texts = self.stream.map(|stream| [&stream.game_name, &stream.title]);
        let texts = texts.into_iter().flatten().map(String::as_str);
        let mut texts = [self.login, self.name].into_iter().chain(texts);
        texts.any(|text| text.to_lowercase().contains(query))
    }

    fn compare(&self, other: &Self, column: Column) -> Ordering {
        let text = |row: &Self, text: fn(&Stream) -> &str| {
            row.stream.map(|stream| text(stream).to_lowercase())
        };
        let by = |of: fn(&Stream) -> &str| text(self, of).cmp(&text(other, of));
        let viewers = |row: &Self| row.stream.map(|stream| stream.viewer_count);
        match column {
            Column::Channel => self.name.to_lowercase().cmp(&other.name.to_lowercase()),
            Column::Viewers => viewers(self).cmp(&viewers(other)),
            Column::Uptime => self.uptime.cmp(&other.uptime),
            Column::Category => by(|stream| &stream.game_name),
            Column::Title => by(|stream| &stream.title),
        }
    }
}

fn address(login: &str) -> String {
    format!("https://twitch.tv/{login}")
}

/// The open right-click menu.
struct Menu {
    login: String,
    at: Point<Pixels>,
}

pub(super) struct FollowedView {
    channels: Answer<FollowedChannel>,
    streams: Answer<Stream>,
    /// Counts the requests.
    requests: u64,
    /// Counts how often the window was opened, so that its timer ends with it.
    opened: u64,
    /// The window of the application that it was opened from. Channels open there.
    window: u64,
    search: Entity<input::TextInput>,
    query: String,
    hide_offline: bool,
    sort: (Column, bool),
    /// The login of the selected row.
    selected: Option<String>,
    scroll: ScrollHandle,
    menu: Option<Menu>,
}

impl FollowedView {
    pub(super) fn new(appearance: &super::Appearance, cx: &mut Context<ChatWindow>) -> Self {
        let hint = "Search channels";
        let search = input::new("", hint, hint, embeds_input_style(appearance), cx);
        cx.observe(&search, |this: &mut ChatWindow, input, cx| {
            let text = input.read(cx).content.trim().to_lowercase();
            if text != this.followed.query {
                this.followed.query = text;
                // the rows under an open menu have moved
                this.followed.menu = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            channels: Answer::default(),
            streams: Answer::default(),
            requests: 0,
            opened: 0,
            window: MAIN,
            search,
            query: String::new(),
            hide_offline: false,
            sort: (Column::Viewers, false),
            selected: None,
            scroll: ScrollHandle::default(),
            menu: None,
        }
    }

    pub(super) fn search(&self) -> Entity<input::TextInput> {
        self.search.clone()
    }

    /// Has requests 1 and 2 under way, for all channels and for those that are live.
    #[cfg(test)]
    pub(super) fn expect_answers(&mut self) {
        (self.channels.asked, self.streams.asked) = (Some(1), Some(2));
    }

    #[cfg(test)]
    pub(super) fn logins(&self) -> Vec<String> {
        let rows = self.rows(Timestamp::now());
        rows.iter().map(|row| row.login.to_owned()).collect()
    }

    /// The channels to show, in their order. Equal ones go by name.
    fn rows(&self, now: Timestamp) -> Vec<Row<'_>> {
        let live = self.streams.found.values().map(|stream| {
            let started: Option<Timestamp> = stream.started_at.parse().ok();
            Row {
                login: &stream.user_login,
                name: &stream.user_name,
                stream: Some(stream),
                uptime: started
                    .map(|started| now.as_second() - started.as_second())
                    .filter(|seconds| *seconds >= 0),
            }
        });
        let channels = self.channels.found.iter();
        let offline = channels
            .filter(|(id, _)| !self.hide_offline && !self.streams.found.contains_key(*id))
            .map(|(_, channel)| Row {
                login: &channel.broadcaster_login,
                name: &channel.broadcaster_name,
                stream: None,
                uptime: None,
            });
        let mut rows: Vec<_> = live
            .chain(offline)
            .filter(|row| row.has(&self.query))
            .collect();
        let (column, ascending) = self.sort;
        rows.sort_by(|a, b| {
            let order = a.compare(b, column);
            let order = if ascending { order } else { order.reverse() };
            order.then_with(|| a.compare(b, Column::Channel))
        });
        rows
    }

    /// What to say above the table, if anything.
    fn status(&self, logged_in: bool, rows: usize) -> Option<String> {
        let failed = |what: &str, error: &str| format!("Failed to load followed {what}: {error}");
        let offline = !self.hide_offline;
        let text = if !logged_in {
            "Log in to Twitch to see followed channels."
        } else if let Some(error) = &self.streams.error {
            return Some(failed("streams", error));
        } else if let Some(error) = self.channels.error.as_ref().filter(|_| offline) {
            return Some(failed("channels", error));
        } else if self.streams.asked.is_some() || offline && self.channels.asked.is_some() {
            "Loading followed channels..."
        } else if rows > 0 {
            return None;
        } else if !self.query.is_empty() {
            "No matching channels."
        } else if offline {
            "No followed channels found."
        } else {
            "No followed channels are live."
        };
        Some(text.to_owned())
    }
}

impl ChatWindow {
    /// Opens the window with the channels that the user follows.
    pub(super) fn open_followed(&mut self, cx: &mut Context<Self>) {
        self.followed.window = self.current;
        self.open_popup(PopupKind::Followed, cx);
    }

    /// The window opens new: sorted by viewers, with a new list that is kept up to date.
    pub(super) fn followed_opened(&mut self, cx: &mut Context<Self>) {
        let view = &mut self.followed;
        view.query.clear();
        view.hide_offline = false;
        view.sort = (Column::Viewers, false);
        view.selected = None;
        view.scroll = ScrollHandle::default();
        view.menu = None;
        view.opened += 1;
        let opened = view.opened;
        self.load_followed();
        cx.spawn(async move |this, cx| {
            for round in 1_u32.. {
                cx.background_executor().timer(REFRESH).await;
                let again = this.update(cx, |this: &mut Self, cx| {
                    let open =
                        this.followed.opened == opened && this.popup_open(PopupKind::Followed, cx);
                    if open && this.is_on_twitch() {
                        this.ask_followed(true);
                        if round.is_multiple_of(REFRESH_CHANNELS) {
                            this.ask_followed(false);
                        }
                        cx.notify();
                    }
                    open
                });
                // an error means that the application is going
                if !again.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Whether the user has a Twitch account in use.
    fn is_on_twitch(&self) -> bool {
        let twitch = self.twitch.as_ref();
        twitch.is_some_and(|twitch| twitch.server.is_logged_in())
    }

    /// Asks for everything anew. What there was is for another user, or old.
    fn load_followed(&mut self) {
        self.followed.channels = Answer::default();
        self.followed.streams = Answer::default();
        if self.is_on_twitch() {
            self.ask_followed(false);
            self.ask_followed(true);
        }
    }

    /// The list is for another user now.
    pub(super) fn followed_user_changed(&mut self, cx: &mut Context<Self>) {
        if self.popup_open(PopupKind::Followed, cx) {
            self.load_followed();
            cx.notify();
        }
    }

    fn ask_followed(&mut self, live: bool) {
        let Some(twitch) = &self.twitch else {
            return;
        };
        let view = &mut self.followed;
        view.requests += 1;
        let number = Some(view.requests);
        if live {
            (view.streams.asked, view.streams.error) = (number, None);
        } else {
            (view.channels.asked, view.channels.error) = (number, None);
        }
        twitch.ask_followed(view.requests, live);
    }

    pub(super) fn followed_arrived(
        &mut self,
        number: u64,
        answer: Followed,
        cx: &mut Context<Self>,
    ) {
        let view = &mut self.followed;
        match answer {
            Followed::Channels(answer) => {
                view.channels
                    .arrived(number, answer, |channel| &channel.broadcaster_id);
            }
            Followed::Streams(answer) => {
                view.streams
                    .arrived(number, answer, |stream| &stream.user_id);
            }
        }
        cx.notify();
    }

    /// Opens a channel in the window that this one was opened from.
    fn open_followed_channel(&mut self, login: &str, new_tab: bool, cx: &mut Context<Self>) {
        if login.is_empty() {
            return;
        }
        let split = twitch_split(login);
        let asked = self.followed.window;
        let there = self.window_ids().contains(&asked);
        self.in_window(if there { asked } else { MAIN }, |this| {
            if new_tab {
                this.change_tabs(cx, |tabs| {
                    let id = tabs.add(empty_tab());
                    tabs.select(id);
                });
            }
            this.add_split(split, cx);
        });
        cx.notify();
    }

    /// The selection keys of the window. Returns whether the key was used.
    pub(super) fn followed_key(&mut self, pressed: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(pressed, "up" | "down" | "pageup" | "pagedown" | "enter") {
            return false;
        }
        let view = &self.followed;
        let rows = view.rows(Timestamp::now());
        let selected = view.selected.as_deref();
        let at = rows.iter().position(|row| Some(row.login) == selected);
        if pressed == "enter" {
            if let Some(login) = at.and(view.selected.clone()) {
                self.open_followed_channel(&login, true, cx);
            }
            return true;
        }
        if let Some(next) = moved(at, rows.len(), pressed, rows_in(&view.scroll)) {
            let login = rows.get(next).map(|row| row.login.to_owned());
            self.followed.selected = login;
            self.followed.scroll.scroll_to_item(next);
            self.followed.menu = None;
            cx.notify();
        }
        true
    }

    /// Closes the right-click menu. Returns whether it was open.
    pub(super) fn close_followed_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.followed.menu.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    pub(super) fn followed_body(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let view = &self.followed;
        let logged_in = self.is_on_twitch();
        let rows = view.rows(Timestamp::now());
        let status = view.status(logged_in, rows.len());
        let status = status.map(|text| div().flex_none().child(text));
        let cells: Vec<_> = rows.iter().map(Row::cells).collect();
        let widths = self.followed_widths(&cells, window);
        let lines: Vec<_> = rows
            .iter()
            .zip(cells)
            .enumerate()
            .map(|(index, (row, cells))| self.followed_row(index, row, cells, widths, cx))
            .collect();
        let (sorted, ascending) = view.sort;
        let headings = COLUMNS.map(|(label, column)| {
            let arrow = (sorted == column).then_some(ascending);
            self.table_heading(label, arrow).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    let (sorted, ascending) = this.followed.sort;
                    this.followed.sort = (column, sorted != column || !ascending);
                    this.followed.menu = None;
                    cx.notify();
                },
            ))
        });
        let show_offline = self
            .checkbox(
                "followed-offline",
                "Show offline channels",
                !view.hide_offline,
            )
            .flex_none()
            .debug_selector(|| "followed-offline".to_owned())
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.followed.hide_offline = !this.followed.hide_offline;
                this.followed.menu = None;
                cx.notify();
            }));
        self.table_window()
            .child(self.input_box(&view.search, cx).flex_none())
            .child(show_offline)
            .children(status)
            .child(self.stream_table(
                "followed-list",
                self.table_header(headings, widths),
                &view.scroll,
                lines,
            ))
            .children(self.followed_menu_layer(cx))
    }

    /// The widths of all columns but the title, which takes what is left.
    fn followed_widths(&self, cells: &[[String; 5]], window: &Window) -> [Pixels; 4] {
        let scale = self.appearance.scale;
        let measurer =
            GpuiMeasurer::new(window.text_system().clone(), self.appearance.fonts.clone());
        let measure = |text: &str| measurer.advance(FontStyle::UiMedium, scale, text) as f32;
        std::array::from_fn(|index| {
            let (heading, _) = COLUMNS[index];
            let widest = cells.iter().map(|row| measure(&row[index]));
            let widest = widest.fold(0.0, f32::max);
            px(column_width(measure(heading), widest, scale))
        })
    }

    fn followed_row(
        &self,
        index: usize,
        row: &Row<'_>,
        cells: [String; 5],
        widths: [Pixels; 4],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.followed.selected.as_deref() == Some(row.login);
        let accent = self.color("accent");
        let stripe = rgb(if index.is_multiple_of(2) {
            BASE
        } else {
            ALTERNATE
        });
        let login = row.login.to_owned();
        let menu_for = login.clone();
        self.embed_cells(cells, widths)
            .id(("followed", index))
            .debug_selector(|| format!("followed-{index}"))
            .flex_none()
            .h(self.scaled(ROW_HEIGHT))
            .bg(if selected { accent } else { stripe })
            .when(row.stream.is_none(), |row| row.text_color(rgb(GREYED)))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                this.followed.selected = Some(login.clone());
                if event.click_count() == 2 {
                    this.open_followed_channel(&login, true, cx);
                }
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.followed.selected = Some(menu_for.clone());
                    this.followed.menu = Some(Menu {
                        login: menu_for.clone(),
                        at: event.position,
                    });
                    cx.notify();
                }),
            )
    }

    /// The open menu; a click anywhere else closes it.
    fn followed_menu_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        type Run = fn(&mut ChatWindow, &str, &mut Context<ChatWindow>);
        let menu = self.followed.menu.as_ref()?;
        let mut entries: Vec<(&'static str, bool, Run)> =
            vec![("Open link", false, |_, login, cx| {
                cx.open_url(&address(login));
            })];
        if platform::incognito::is_supported() {
            entries.push(("Open link incognito", false, |_, login, cx| {
                crate::links::open_as(&address(login), true, cx);
            }));
        }
        entries.extend([
            (
                "Copy link",
                false,
                (|_, login, cx| {
                    let url = address(login);
                    crate::clipboard::write(cx, ClipboardItem::new_string(url));
                }) as Run,
            ),
            ("Open in new split", true, |this, login, cx| {
                this.open_followed_channel(login, false, cx);
            }),
            ("Open in new tab", false, |this, login, cx| {
                this.open_followed_channel(login, true, cx);
            }),
            ("Open player in browser", true, |this, login, cx| {
                this.open_player_of(login, cx);
            }),
            ("Open in streamlink", false, |this, login, cx| {
                this.open_streamlink(login, cx);
            }),
        ]);
        if self.has_custom_player() {
            entries.push(("Open in custom player", false, |this, login, cx| {
                this.open_custom_player_of(login, cx);
            }));
        }
        let rows = entries.into_iter().map(|(label, line, run)| {
            let login = menu.login.clone();
            self.table_menu_row(label, line).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.close_followed_menu(cx);
                    run(this, &login, cx);
                },
            ))
        });
        let rows = rows.collect();
        Some(self.table_menu(menu.at, rows, Self::close_followed_menu, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row<'a>(name: &'a str, stream: Option<&'a Stream>, uptime: Option<i64>) -> Row<'a> {
        Row {
            login: name,
            name,
            stream,
            uptime,
        }
    }

    #[test]
    fn cells_show_the_stream() {
        let stream = Stream {
            viewer_count: 12,
            game_name: "Chess".to_owned(),
            title: "Hello".to_owned(),
            ..Stream::default()
        };
        let live = row("a", Some(&stream), Some(3600 * 25 + 60 * 3 + 59));
        assert_eq!(live.cells(), ["a", "12", "25h 3m", "Chess", "Hello"]);
        assert!(live.has("ches") && live.has("hell") && !live.has("12"));
        let offline = row("b", None, None);
        assert_eq!(offline.cells(), ["b", "", "", "", ""]);
        assert_eq!(offline.compare(&live, Column::Viewers), Ordering::Less);
        assert_eq!(offline.compare(&live, Column::Uptime), Ordering::Less);
    }
}
