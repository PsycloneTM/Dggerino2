// SPDX-License-Identifier: MIT
//! The DGG embeds window (`DggEmbedsWindow`): the streams the site lists in the bar of its
//! bigscreen page, most watched first, with a search box and a right-click menu. A click on a
//! heading sorts by it, the arrow and page keys move the selection, Enter opens it, and the
//! tooltip of a live stream shows its picture.

use std::{
    cmp::Ordering,
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use dgg::{
    DggLiveEmbed,
    links::{platform_url, streamlink_url},
    site::bigscreen_url,
};
use gpui::prelude::*;
use gpui::{
    ClickEvent, ClipboardItem, Context, Div, FontWeight, Image, ImageFormat, MouseButton,
    MouseDownEvent, Pixels, Point, ScrollHandle, SharedString, Stateful, Window, anchored, canvas,
    div, img, px, rgb,
};
use url::Url;

use chat_layout::measure::TextMeasurer;
use chat_model::font_style::FontStyle;

use super::{
    ChatWindow, Command, PopupKind,
    settings::{SCROLL_DOWN, SCROLL_UP, paint_glyph},
    tables::{header_edge, header_shine, header_strip},
};
use crate::fonts::GpuiMeasurer;

/// What Qt adds to the text of a heading, with room for the sort arrow, and of a cell. A
/// column is as wide as its widest text needs (`ResizeToContents`); the title takes what is left.
const HEADING_ROOM: f32 = 30.0;
const CELL_ROOM: f32 = 6.0;
const HEADER_HEIGHT: f32 = 20.0;
pub(super) const ROW_HEIGHT: f32 = 30.0;
/// `QPalette::Base`, `AlternateBase` and the text of what isn't live, dark in every theme.
pub(super) const BASE: u32 = 0x33_33_33;
pub(super) const ALTERNATE: u32 = 0x44_44_44;
pub(super) const GREYED: u32 = 0x7f_7f_7f;
const MENU_WIDTH: f32 = 220.0;
/// The tooltip wraps at the width of the C++ one.
const TIP_WIDTH: f32 = 320.0;
/// The picture's width, inside the tooltip's padding and border.
const PICTURE_WIDTH: f32 = TIP_WIDTH - 18.0;
/// A picture is fetched again after this long, as in the C++.
pub(super) const THUMBNAIL_MAX_AGE: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Stream,
    Platform,
    Watchers,
    Viewers,
    Title,
}

const COLUMNS: [(&str, Column); 5] = [
    ("Stream", Column::Stream),
    ("Platform", Column::Platform),
    ("Watchers", Column::Watchers),
    ("Viewers", Column::Viewers),
    ("Title", Column::Title),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Sort {
    column: Column,
    ascending: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Self {
            column: Column::Watchers,
            ascending: false,
        }
    }
}

impl Sort {
    /// What a click on the heading of `column` sorts by.
    fn clicked(self, column: Column) -> Self {
        Self {
            column,
            ascending: self.column != column || !self.ascending,
        }
    }
}

struct Thumbnail {
    /// `None` until it has arrived, and for good if it could not be fetched.
    image: Option<Arc<Image>>,
    asked: Instant,
}

/// What the embeds window keeps besides the list.
#[derive(Default)]
pub(super) struct EmbedsView {
    sort: Sort,
    /// Platform and id of the selected row.
    selected: Option<(String, String)>,
    scroll: ScrollHandle,
    /// By address.
    thumbnails: HashMap<String, Thumbnail>,
    /// Whether the live socket is connected.
    open: bool,
    /// How many of its connections have ended.
    closes: u64,
}

impl EmbedsView {
    /// A newly opened window starts unsorted by the user, with nothing selected.
    pub(super) fn opened(&mut self) {
        self.sort = Sort::default();
        self.selected = None;
        self.scroll = ScrollHandle::default();
    }

    /// The chat thread was replaced: what it was asked for won't arrive.
    pub(super) fn reconnected(&mut self) {
        self.thumbnails.retain(|_, held| held.image.is_some());
        self.open = false;
        self.closes = 0;
    }

    pub(super) fn socket_changed(&mut self, open: bool, closes: u64) {
        self.open = open;
        self.closes = closes;
    }

    pub(super) fn thumbnail_arrived(&mut self, url: &str, data: Option<Vec<u8>>) {
        let Some(held) = self.thumbnails.get_mut(url) else {
            return;
        };
        held.image = data.and_then(|data| {
            let format = image_format(&data)?;
            Some(Arc::new(Image::from_bytes(format, data)))
        });
    }
}

pub(super) fn image_format(data: &[u8]) -> Option<ImageFormat> {
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        Some(ImageFormat::Jpeg)
    } else if data.starts_with(b"\x89PNG") {
        Some(ImageFormat::Png)
    } else if data.starts_with(b"GIF8") {
        Some(ImageFormat::Gif)
    } else if data.starts_with(b"RIFF") && data.get(8..12) == Some(b"WEBP".as_slice()) {
        Some(ImageFormat::Webp)
    } else {
        None
    }
}

/// The picture to fetch for `embed`. The address comes from the server: only ever https.
fn preview(embed: &DggLiveEmbed) -> Option<&str> {
    let url = Url::parse(&embed.preview_url).ok()?;
    (embed.live && url.scheme() == "https").then_some(embed.preview_url.as_str())
}

fn key(embed: &DggLiveEmbed) -> (String, String) {
    (embed.platform.to_lowercase(), embed.id.clone())
}

/// Where `key` moves a selection at `at` in a list of `len` rows, `page` of which show.
pub(super) fn moved(at: Option<usize>, len: usize, key: &str, page: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    let back = matches!(key, "up" | "pageup");
    let step = if key.starts_with("page") {
        page.max(1)
    } else {
        1
    };
    Some(match at {
        None if back => last,
        None => 0,
        Some(at) if back => at.saturating_sub(step),
        Some(at) => at.saturating_add(step).min(last),
    })
}

/// How many whole rows of a table show.
pub(super) fn rows_in(scroll: &ScrollHandle) -> usize {
    scroll.bounds_for_item(0).map_or(1, |row| {
        let rows = f32::from(scroll.bounds().size.height) / f32::from(row.size.height).max(1.0);
        // a whole, small number of rows
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        {
            rows as usize
        }
    })
}

/// The open right-click menu. It holds which embed it is for, not the row, as the list can
/// change underneath it.
pub(super) struct EmbedMenu {
    platform: String,
    id: String,
    at: Point<Pixels>,
}

#[derive(Clone)]
enum Action {
    Open(Url),
    Streamlink(Url),
    Copy(Url),
}

/// A row's whole name and title, which the columns may cut short.
struct EmbedTip {
    name: SharedString,
    title: SharedString,
    picture: Option<Arc<Image>>,
    background: gpui::Rgba,
    foreground: gpui::Rgba,
}

impl Render for EmbedTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let title = (!self.title.is_empty()).then(|| div().child(self.title.clone()));
        div()
            .max_w(px(TIP_WIDTH))
            .px_2()
            .py_1()
            .border_1()
            .border_color(self.foreground)
            .bg(self.background)
            .text_color(self.foreground)
            .text_size(px(12.0))
            .children(
                self.picture
                    .clone()
                    .map(|picture| img(picture).w(px(PICTURE_WIDTH))),
            )
            .child(div().font_weight(FontWeight::BOLD).child(self.name.clone()))
            .children(title)
    }
}

fn name(embed: &DggLiveEmbed) -> &str {
    if embed.display_name.is_empty() {
        &embed.id
    } else {
        &embed.display_name
    }
}

/// What the columns show: stream, platform, watchers, viewers and title.
fn cells(embed: &DggLiveEmbed) -> [String; 5] {
    [
        name(embed).to_owned(),
        embed.platform.to_lowercase(),
        embed.count.to_string(),
        embed
            .viewers
            .map(|count| count.to_string())
            .unwrap_or_default(),
        embed.title.clone(),
    ]
}

fn compare(a: &DggLiveEmbed, b: &DggLiveEmbed, column: Column) -> Ordering {
    let lower = |text: &str| text.to_lowercase();
    match column {
        Column::Stream => lower(name(a)).cmp(&lower(name(b))),
        Column::Platform => lower(&a.platform).cmp(&lower(&b.platform)),
        Column::Watchers => a.count.cmp(&b.count),
        // unknown comes before any number
        Column::Viewers => a.viewers.unwrap_or(-1).cmp(&b.viewers.unwrap_or(-1)),
        Column::Title => lower(&a.title).cmp(&lower(&b.title)),
    }
}

/// The embeds with `query` in any column, in the order of `sort`. Equal rows go by name.
fn shown<'a>(embeds: &'a [DggLiveEmbed], query: &str, sort: Sort) -> Vec<&'a DggLiveEmbed> {
    let query = query.trim().to_lowercase();
    let mut found: Vec<_> = embeds
        .iter()
        .filter(|embed| {
            query.is_empty()
                || cells(embed)
                    .iter()
                    .any(|cell| cell.to_lowercase().contains(&query))
        })
        .collect();
    found.sort_by(|a, b| {
        let order = compare(a, b, sort.column);
        let order = if sort.ascending {
            order
        } else {
            order.reverse()
        };
        order.then_with(|| compare(a, b, Column::Stream))
    });
    found
}

/// What to say above the table, if anything. `received` is whether the site has sent a list,
/// `wanted` whether a split shows the chat, `open` whether the connection is up and `closes` how
/// many have ended.
fn status(
    received: bool,
    wanted: bool,
    open: bool,
    closes: u64,
    total: usize,
    matching: usize,
) -> Option<&'static str> {
    if !open && !wanted {
        // connected only while a split shows the chat; any rows are what the site said last
        Some("Not connected: no DGG chat is open.")
    } else if !received {
        Some(if open {
            "Waiting for embeds..."
        } else if closes > 0 {
            "Couldn't connect to destiny.gg. Retrying..."
        } else {
            "Connecting to destiny.gg..."
        })
    } else if !open {
        // the rows are what the site said last
        Some("Connection lost. Reconnecting...")
    } else if total == 0 {
        Some("No embeds are live right now.")
    } else if matching == 0 {
        Some("No matching embeds.")
    } else {
        None
    }
}

/// The width of a column whose heading and widest cell are this wide.
pub(super) fn column_width(heading: f32, widest: f32, scale: f32) -> f32 {
    (heading + HEADING_ROOM * scale)
        .max(widest + CELL_ROOM * scale)
        .ceil()
}

impl ChatWindow {
    /// What the DGG embeds window shows. A click on a row opens the site's bigscreen player.
    pub(super) fn embeds_body(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let all = self.embeds.as_deref().unwrap_or_default();
        let view = &self.embeds_view;
        let found = shown(all, &self.embeds_query, view.sort);
        let status = status(
            self.embeds.is_some(),
            self.chat_shown,
            view.open,
            view.closes,
            all.len(),
            found.len(),
        )
        .map(|text| div().flex_none().child(text));
        let widths = self.embed_widths(&found, window);
        let rows: Vec<_> = found
            .into_iter()
            .enumerate()
            .map(|(index, embed)| self.embed_row(index, embed, widths, cx))
            .collect();
        let sort = self.embeds_view.sort;
        let headings = COLUMNS.map(|(label, column)| {
            let arrow = (sort.column == column).then_some(sort.ascending);
            self.table_heading(label, arrow).on_click(cx.listener(
                move |this, _: &ClickEvent, _, cx| {
                    this.embeds_view.sort = this.embeds_view.sort.clicked(column);
                    this.embed_menu = None;
                    cx.notify();
                },
            ))
        });
        self.table_window()
            .child(self.input_box(&self.embeds_search, cx).flex_none())
            .children(status)
            .child(self.stream_table(
                "dgg-embeds-list",
                self.table_header(headings, widths),
                &self.embeds_view.scroll,
                rows,
            ))
            .children(self.embed_menu_layer(cx))
    }

    /// What a window with a table is drawn on.
    pub(super) fn table_window(&self) -> Div {
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .gap(self.scaled(6.0))
            .p(self.scaled(9.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .text_size(self.scaled(12.0))
            .line_height(self.scaled(16.0))
    }

    /// A heading, with an arrow if the table is sorted by it: up if `ascending`.
    pub(super) fn table_heading(
        &self,
        label: &'static str,
        ascending: Option<bool>,
    ) -> Stateful<Div> {
        let pixel = self.scaled(1.0);
        let arrow = ascending.map(|ascending| {
            let glyph = if ascending { SCROLL_UP } else { SCROLL_DOWN };
            canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_glyph(window, bounds.origin, pixel, &glyph, 0xc0_c0_c0);
                },
            )
            .absolute()
            .right(pixel * 5.0)
            .top(pixel * 7.0)
            .w(pixel * 8.0)
            .h(pixel * 4.0)
        });
        div()
            .id(label)
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(label)
            .children(arrow)
    }

    /// The line of headings. The last one takes what is left.
    pub(super) fn table_header(&self, headings: [Stateful<Div>; 5], widths: [Pixels; 4]) -> Div {
        let mut slots = widths.into_iter();
        header_strip(self.scaled(HEADER_HEIGHT))
            .border_color(rgb(0x24_24_24))
            .children(headings.map(|heading| match slots.next() {
                Some(width) => header_edge(div().flex_none().w(width).h_full()).child(heading),
                None => div().flex_1().min_w_0().h_full().child(heading),
            }))
            .child(header_shine())
    }

    pub(super) fn stream_table(
        &self,
        id: &'static str,
        header: Div,
        scroll: &ScrollHandle,
        rows: Vec<Stateful<Div>>,
    ) -> Div {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .bg(rgb(BASE))
            .border_1()
            .border_color(rgb(0x27_27_27))
            .child(header)
            .child(
                div()
                    .id(id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .flex()
                    .flex_col()
                    .children(rows),
            )
    }

    /// The widths of all columns but the title, which takes what is left.
    fn embed_widths(&self, embeds: &[&DggLiveEmbed], window: &Window) -> [Pixels; 4] {
        let scale = self.appearance.scale;
        let measurer =
            GpuiMeasurer::new(window.text_system().clone(), self.appearance.fonts.clone());
        let measure = |text: &str| measurer.advance(FontStyle::UiMedium, scale, text) as f32;
        let cells: Vec<_> = embeds.iter().map(|embed| cells(embed)).collect();
        std::array::from_fn(|index| {
            let (heading, _) = COLUMNS[index];
            let widest = cells
                .iter()
                .map(|row| measure(&row[index]))
                .fold(0.0, f32::max);
            px(column_width(measure(heading), widest, scale))
        })
    }

    /// One line of the table.
    pub(super) fn embed_cells<E: IntoElement>(
        &self,
        [stream, platform, watchers, viewers, title]: [E; 5],
        widths: [Pixels; 4],
    ) -> Div {
        let cell = |content: E| div().px(self.scaled(3.0)).truncate().child(content);
        let [first, second, third, fourth] = widths;
        let fixed = |content: E, width: Pixels| cell(content).flex_none().w(width);
        div()
            .flex()
            .items_center()
            .w_full()
            .h(self.scaled(ROW_HEIGHT))
            .child(fixed(stream, first))
            .child(fixed(platform, second))
            .child(fixed(watchers, third))
            .child(fixed(viewers, fourth))
            .child(cell(title).flex_1().min_w_0())
    }

    fn embed_row(
        &self,
        index: usize,
        embed: &DggLiveEmbed,
        widths: [Pixels; 4],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let platform = embed.platform.to_lowercase();
        let id = embed.id.clone();
        let url = bigscreen_url(&platform, &id);
        let tip_name = SharedString::from(name(embed).to_owned());
        let tip_title = SharedString::from(embed.title.clone());
        let background = self.color("splits.header.background");
        let foreground = self.color("messages.textColors.regular");
        let hover = rgb(0x4f_4f_4f);
        let accent = self.color("accent");
        let row_key = key(embed);
        let selected = self.embeds_view.selected.as_ref() == Some(&row_key);
        let menu_key = row_key.clone();
        let picture = preview(embed)
            .and_then(|url| self.embeds_view.thumbnails.get(url))
            .and_then(|held| held.image.clone());
        // as the site greys out a stream that isn't live
        let grey = rgb(GREYED);
        let stripe = rgb(if index % 2 == 0 { BASE } else { ALTERNATE });
        self.embed_cells(cells(embed), widths)
            .id(("dgg-embed", index))
            .debug_selector(|| format!("embed-{index}"))
            .flex_none()
            .cursor_pointer()
            .when(selected, |row| row.bg(accent))
            .when(!selected, |row| {
                row.bg(stripe).hover(move |style| style.bg(hover))
            })
            .when(!embed.live, |row| row.text_color(grey))
            .tooltip(move |_, cx| {
                cx.new(|_| EmbedTip {
                    name: tip_name.clone(),
                    title: tip_title.clone(),
                    picture: picture.clone(),
                    background,
                    foreground,
                })
                .into()
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.embeds_view.selected = Some(row_key.clone());
                crate::links::open(url.as_str(), cx);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.embeds_view.selected = Some(menu_key.clone());
                    this.embed_menu = Some(EmbedMenu {
                        platform: platform.clone(),
                        id: id.clone(),
                        at: event.position,
                    });
                    cx.notify();
                }),
            )
    }

    /// Asks for the pictures that are missing or old, while the window is in use.
    pub(super) fn load_thumbnails(&mut self) {
        if !self
            .popups
            .iter()
            .any(|(kind, _)| *kind == PopupKind::Embeds)
        {
            return;
        }
        let embeds = self.embeds.as_deref().unwrap_or_default();
        let wanted: Vec<&str> = embeds.iter().filter_map(preview).collect();
        let now = Instant::now();
        let held = &mut self.embeds_view.thumbnails;
        // forget the pictures of embeds that are gone
        held.retain(|url, _| wanted.contains(&url.as_str()));
        for url in wanted {
            if held
                .get(url)
                .is_some_and(|held| now.duration_since(held.asked) < THUMBNAIL_MAX_AGE)
            {
                continue;
            }
            // the old picture shows until the new one arrives
            let image = held.get(url).and_then(|held| held.image.clone());
            held.insert(url.to_owned(), Thumbnail { image, asked: now });
            // Fails only if the chat thread is gone.
            let _ = self.typed.send(Command::Thumbnail(url.to_owned()));
        }
    }

    /// The selection keys of the embeds window. Returns whether the key was used.
    pub(super) fn embeds_key(&mut self, pressed: &str, cx: &mut Context<Self>) -> bool {
        if !matches!(pressed, "up" | "down" | "pageup" | "pagedown" | "enter") {
            return false;
        }
        let all = self.embeds.as_deref().unwrap_or_default();
        let found = shown(all, &self.embeds_query, self.embeds_view.sort);
        let at = self
            .embeds_view
            .selected
            .as_ref()
            .and_then(|selected| found.iter().position(|embed| key(embed) == *selected));
        if pressed == "enter" {
            if let Some(embed) = at.and_then(|at| found.get(at)) {
                let (platform, id) = key(embed);
                crate::links::open(bigscreen_url(&platform, &id).as_str(), cx);
            }
            return true;
        }
        let page = rows_in(&self.embeds_view.scroll);
        if let Some(next) = moved(at, found.len(), pressed, page) {
            self.embeds_view.selected = found.get(next).map(|embed| key(embed));
            self.embeds_view.scroll.scroll_to_item(next);
            self.embed_menu = None;
            cx.notify();
        }
        true
    }

    /// Closes the right-click menu. Returns whether it was open.
    pub(super) fn close_embed_menu(&mut self, cx: &mut Context<Self>) -> bool {
        let open = self.embed_menu.take().is_some();
        if open {
            cx.notify();
        }
        open
    }

    /// The open menu; a click anywhere else closes it.
    fn embed_menu_layer(&self, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.embed_menu.as_ref()?;
        let bigscreen = bigscreen_url(&menu.platform, &menu.id);
        let page = platform_url(&menu.platform, &menu.id);
        let mut entries = vec![("Open bigscreen in browser", Action::Open(bigscreen.clone()))];
        if let Some(page) = &page {
            entries.push(("Open stream in browser", Action::Open(page.clone())));
        }
        if let Some(url) = streamlink_url(&menu.platform, &menu.id) {
            entries.push(("Open in Streamlink", Action::Streamlink(url)));
        }
        let first_copy = entries.len();
        entries.push(("Copy bigscreen link", Action::Copy(bigscreen)));
        if let Some(page) = page {
            entries.push(("Copy stream link", Action::Copy(page)));
        }

        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(index, (label, action))| {
                self.table_menu_row(label, index == first_copy)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        match &action {
                            Action::Open(url) => crate::links::open(url.as_str(), cx),
                            Action::Streamlink(url) => this.open_streamlink(url.as_str(), cx),
                            Action::Copy(url) => crate::clipboard::write(
                                cx,
                                ClipboardItem::new_string(url.as_str().to_owned()),
                            ),
                        }
                        this.close_embed_menu(cx);
                    }))
            })
            .collect();
        Some(self.table_menu(menu.at, rows, Self::close_embed_menu, cx))
    }

    /// An entry of the menu of a table, with a line above it if asked for.
    pub(super) fn table_menu_row(&self, label: &'static str, line: bool) -> Stateful<Div> {
        let hover = self.color("splits.messageSeperator");
        div()
            .id(label)
            .debug_selector(|| label.to_owned())
            .px(self.scaled(12.0))
            .py(self.scaled(3.0))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(line, |row| row.border_t_1().border_color(hover))
            .child(label)
    }

    /// The menu of a table at `at`. A click anywhere else runs `close`.
    pub(super) fn table_menu(
        &self,
        at: Point<Pixels>,
        rows: Vec<Stateful<Div>>,
        close: fn(&mut Self, &mut Context<Self>) -> bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let close =
            move |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                close(this, cx);
            };
        let panel = div()
            .w(self.scaled(MENU_WIDTH))
            .py(self.scaled(4.0))
            .flex()
            .flex_col()
            .bg(self.color("splits.header.background"))
            .border_1()
            .border_color(self.color("splits.messageSeperator"))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(rows);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(close))
            .on_mouse_down(MouseButton::Right, cx.listener(close))
            // kept inside the window
            .child(anchored().position(at).snap_to_window().child(panel))
    }
}

#[cfg(test)]
mod tests {
    use dgg::DggLiveEmbed;

    use super::{Column, Sort, column_width, moved, shown, status};

    #[test]
    fn most_watched_come_first_and_search_reads_every_column() {
        let embed = |id: &str, count| DggLiveEmbed {
            platform: "kick".to_owned(),
            id: id.to_owned(),
            count,
            ..DggLiveEmbed::default()
        };
        let embeds = [embed("b", 2), embed("c", 9), embed("A", 2)];
        let ids = |query| {
            shown(&embeds, query, Sort::default())
                .into_iter()
                .map(|embed| embed.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), ["c", "A", "b"]);
        assert_eq!(ids(" KICK "), ["c", "A", "b"]);
        assert_eq!(ids("9"), ["c"]);
    }

    #[test]
    fn a_column_fits_its_heading_and_its_widest_cell() {
        // "Platform" over short names, and "LiveNOW from FOX" under "Stream", as captured
        assert_eq!(column_width(45.2, 43.0, 1.0), 76.0);
        assert_eq!(column_width(37.0, 102.5, 1.0), 109.0);
        assert_eq!(column_width(90.4, 86.0, 2.0), 151.0);
    }

    #[test]
    fn headings_sort_and_reverse() {
        let by_name = Sort::default().clicked(Column::Stream);
        assert!(by_name.ascending);
        assert!(!by_name.clicked(Column::Stream).ascending);
        let embed = |id: &str, viewers| DggLiveEmbed {
            id: id.to_owned(),
            viewers,
            ..DggLiveEmbed::default()
        };
        let embeds = [embed("b", Some(5)), embed("a", None), embed("c", Some(5))];
        let ids = |sort| {
            shown(&embeds, "", sort)
                .into_iter()
                .map(|embed| embed.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(by_name), ["a", "b", "c"]);
        let by_viewers = Sort::default().clicked(Column::Viewers);
        assert_eq!(ids(by_viewers), ["a", "b", "c"]);
        assert_eq!(ids(by_viewers.clicked(Column::Viewers)), ["b", "c", "a"]);
    }

    #[test]
    fn keys_stay_inside_the_list() {
        assert_eq!(moved(None, 0, "down", 5), None);
        assert_eq!(moved(None, 3, "down", 5), Some(0));
        assert_eq!(moved(None, 3, "up", 5), Some(2));
        assert_eq!(moved(Some(0), 3, "up", 5), Some(0));
        assert_eq!(moved(Some(1), 30, "pagedown", 5), Some(6));
        assert_eq!(moved(Some(28), 30, "pagedown", 5), Some(29));
    }

    #[test]
    fn the_status_follows_the_connection() {
        assert_eq!(
            status(false, true, false, 0, 0, 0),
            Some("Connecting to destiny.gg...")
        );
        assert_eq!(
            status(false, true, true, 0, 0, 0),
            Some("Waiting for embeds...")
        );
        assert_eq!(
            status(false, true, false, 1, 0, 0),
            Some("Couldn't connect to destiny.gg. Retrying...")
        );
        assert_eq!(
            status(true, true, false, 1, 3, 3),
            Some("Connection lost. Reconnecting...")
        );
        assert_eq!(
            status(true, true, true, 0, 3, 0),
            Some("No matching embeds.")
        );
        assert_eq!(status(true, true, true, 0, 3, 1), None);
        let closed = Some("Not connected: no DGG chat is open.");
        assert_eq!(status(false, false, false, 0, 0, 0), closed);
        assert_eq!(status(true, false, false, 0, 3, 3), closed);
    }
}
