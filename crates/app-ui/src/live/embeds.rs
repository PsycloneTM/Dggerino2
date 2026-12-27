// SPDX-License-Identifier: MIT
//! The DGG embeds window (`DggEmbedsWindow`): the streams the site lists in the bar of its
//! bigscreen page, most watched first, with a search box and a right-click menu.

use std::cmp::Reverse;

use dgg::{
    DggLiveEmbed,
    links::{platform_url, streamlink_url},
    site::bigscreen_url,
};
use gpui::prelude::*;
use gpui::{
    ClickEvent, ClipboardItem, Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels,
    Point, SharedString, Stateful, Window, anchored, div, px,
};
use url::Url;

use super::ChatWindow;

/// Column widths at scale 1; the title takes what is left.
const STREAM_WIDTH: f32 = 150.0;
const PLATFORM_WIDTH: f32 = 90.0;
const NUMBER_WIDTH: f32 = 70.0;
const MENU_WIDTH: f32 = 220.0;
/// The tooltip wraps at the width of the C++ one.
const TIP_WIDTH: f32 = 320.0;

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

/// The embeds with `query` in any column, most watched first and then by name.
fn shown<'a>(embeds: &'a [DggLiveEmbed], query: &str) -> Vec<&'a DggLiveEmbed> {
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
    found.sort_by_cached_key(|embed| (Reverse(embed.count), name(embed).to_lowercase()));
    found
}

/// What to say above the table, if anything. `received` is whether the site has sent a list.
fn status(received: bool, total: usize, matching: usize) -> Option<&'static str> {
    if !received {
        Some("Waiting for embeds...")
    } else if total == 0 {
        Some("No embeds are live right now.")
    } else if matching == 0 {
        Some("No matching embeds.")
    } else {
        None
    }
}

impl ChatWindow {
    /// What the DGG embeds window shows. A click on a row opens the site's bigscreen player.
    pub(super) fn embeds_body(&self, cx: &mut Context<Self>) -> Div {
        let all = self.embeds.as_deref().unwrap_or_default();
        let found = shown(all, &self.embeds_query);
        let status = status(self.embeds.is_some(), all.len(), found.len()).map(|text| {
            div()
                .flex_none()
                .p(self.scaled(8.0))
                .text_color(self.color("messages.textColors.system"))
                .child(text)
        });
        let rows: Vec<_> = found
            .into_iter()
            .enumerate()
            .map(|(index, embed)| self.embed_row(index, embed, cx))
            .collect();
        let headings = ["Stream", "Platform", "Watchers", "Viewers", "Title"].map(str::to_owned);
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(self.search_box(&self.embeds_search))
            .child(
                self.embed_cells(headings)
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .border_b_1()
                    .border_color(self.color("splits.messageSeperator")),
            )
            .children(status)
            .child(
                div()
                    .id("dgg-embeds-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(div().flex().flex_col().children(rows)),
            )
            .children(self.embed_menu_layer(cx))
    }

    /// One line of the table.
    fn embed_cells(&self, [stream, platform, watchers, viewers, title]: [String; 5]) -> Div {
        let cell = |text: String| div().px(self.scaled(6.0)).truncate().child(text);
        let fixed = |text: String, width: f32| cell(text).flex_none().w(self.scaled(width));
        div()
            .flex()
            .w_full()
            .py(self.scaled(3.0))
            .child(fixed(stream, STREAM_WIDTH))
            .child(fixed(platform, PLATFORM_WIDTH))
            .child(fixed(watchers, NUMBER_WIDTH))
            .child(fixed(viewers, NUMBER_WIDTH))
            .child(cell(title).flex_1().min_w_0())
    }

    fn embed_row(
        &self,
        index: usize,
        embed: &DggLiveEmbed,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let platform = embed.platform.to_lowercase();
        let id = embed.id.clone();
        let url = bigscreen_url(&platform, &id);
        let tip_name = SharedString::from(name(embed).to_owned());
        let tip_title = SharedString::from(embed.title.clone());
        let background = self.color("splits.header.background");
        let foreground = self.color("messages.textColors.regular");
        let hover = self.color("splits.messageSeperator");
        // as the site greys out a stream that isn't live
        let grey = self.color("messages.textColors.system");
        self.embed_cells(cells(embed))
            .id(("dgg-embed", index))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .when(!embed.live, |row| row.text_color(grey))
            .tooltip(move |_, cx| {
                cx.new(|_| EmbedTip {
                    name: tip_name.clone(),
                    title: tip_title.clone(),
                    background,
                    foreground,
                })
                .into()
            })
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| cx.open_url(url.as_str())))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.embed_menu = Some(EmbedMenu {
                        platform: platform.clone(),
                        id: id.clone(),
                        at: event.position,
                    });
                    cx.notify();
                }),
            )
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

        let hover = self.color("splits.messageSeperator");
        let rows: Vec<_> = entries
            .into_iter()
            .enumerate()
            .map(|(index, (label, action))| {
                div()
                    .id(label)
                    .px(self.scaled(12.0))
                    .py(self.scaled(3.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(hover))
                    .when(index == first_copy, |row| {
                        row.border_t_1().border_color(hover)
                    })
                    .child(label)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        match &action {
                            Action::Open(url) => cx.open_url(url.as_str()),
                            Action::Streamlink(url) => this.open_streamlink(url, cx),
                            Action::Copy(url) => cx.write_to_clipboard(ClipboardItem::new_string(
                                url.as_str().to_owned(),
                            )),
                        }
                        this.close_embed_menu(cx);
                    }))
            })
            .collect();
        let close =
            |this: &mut Self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>| {
                this.close_embed_menu(cx);
            };
        let panel = div()
            .w(self.scaled(MENU_WIDTH))
            .py(self.scaled(4.0))
            .flex()
            .flex_col()
            .bg(self.color("splits.header.background"))
            .border_1()
            .border_color(hover)
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(rows);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(close))
                .on_mouse_down(MouseButton::Right, cx.listener(close))
                // kept inside the window
                .child(anchored().position(menu.at).snap_to_window().child(panel)),
        )
    }
}

#[cfg(test)]
mod tests {
    use dgg::DggLiveEmbed;

    use super::{shown, status};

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
            shown(&embeds, query)
                .into_iter()
                .map(|embed| embed.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(""), ["c", "A", "b"]);
        assert_eq!(ids(" KICK "), ["c", "A", "b"]);
        assert_eq!(ids("9"), ["c"]);
        assert_eq!(status(false, 0, 0), Some("Waiting for embeds..."));
        assert_eq!(status(true, 3, 0), Some("No matching embeds."));
        assert_eq!(status(true, 3, 1), None);
    }
}
