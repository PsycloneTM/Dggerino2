// SPDX-License-Identifier: MIT
//! The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503.
//!
//! So far this holds the WP-004 validation spike and theme loading (WP-202).

pub mod channel_view;
pub mod fonts;
pub mod images;
mod input;
mod live;
mod platform;
mod preview;
pub mod scrollbar;
pub mod theme;

use std::{
    borrow::Cow,
    time::{Duration, Instant},
};

use gpui::*;

pub use live::run_chat;
pub use preview::run_channel_view;

actions!(
    spike,
    [
        /// Move focus to the next control.
        NextField,
        /// Move focus to the previous control.
        PreviousField
    ]
);

const ROW: f32 = 22.0;
const EMOTE_GAP: f32 = 6.0;
const STEP: f32 = 21.0;
const NAMES: [&str; 4] = ["PepeLaugh", "OverRustle", "DANKMEMES", "Klappa"];
/// (message index, byte offset; each emote past the text counts as one more).
type Pos = (usize, usize);

struct Spike {
    messages: Vec<SharedString>,
    input: Entity<input::TextInput>,
    /// Highlight phrases and their colours.
    rows: Vec<(Entity<input::TextInput>, u32)>,
    /// The row whose colour is being picked.
    picker: Option<usize>,
    hex: Entity<input::TextInput>,
    /// The message the keyboard and screen readers are on.
    current: usize,
    /// Pointer position while a chat selection is being dragged.
    drag: Option<Point<Pixels>>,
    /// Started to live inside another application's window: no toolbar.
    is_embed: bool,
    focus: FocusHandle,
    emotes: usize,
    /// Pixels scrolled up from the bottom.
    scroll: f32,
    selection: Option<(Pos, Pos)>,
    bounds: Bounds<Pixels>,
    /// Slider tracks: emotes, red, green, blue.
    tracks: [Bounds<Pixels>; 4],
    attach: Option<Task<()>>,
    status: SharedString,
    start: Instant,
    last: Instant,
    on_top: bool,
    frameless: bool,
    second: Option<WindowHandle<Second>>,
    settings: bool,
}

fn shape(text: SharedString, window: &mut Window) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: font("Open Sans"),
        color: rgb(0xdddddd).into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text, px(14.), &[run], None)
}

impl Spike {
    /// Distance from the top of the view to the top of message 0.
    fn top(&self) -> f32 {
        f32::from(self.bounds.size.height) - self.messages.len() as f32 * ROW + self.scroll
    }

    fn hit(&self, p: Point<Pixels>, window: &mut Window) -> Pos {
        let y = f32::from(p.y - self.bounds.top()) - self.top();
        let i = ((y / ROW).max(0.0) as usize).min(self.messages.len() - 1);
        let text = self.messages[i].clone();
        let len = text.len();
        let line = shape(text, window);
        let x = p.x - self.bounds.left();
        if x > line.width() {
            let n = (f32::from(x - line.width()) / STEP).round() as usize;
            (i, len + n.min(self.emotes))
        } else {
            (i, line.closest_index_for_x(x))
        }
    }

    fn copy(&self, cx: &mut Context<Self>) {
        let Some((a, b)) = self.selection.filter(|(a, b)| a != b) else {
            let mut out = self.messages[self.current].to_string();
            for e in 0..self.emotes {
                out = out + " " + NAMES[e % 4];
            }
            cx.write_to_clipboard(ClipboardItem::new_string(out));
            return;
        };
        let (start, end) = (a.min(b), a.max(b));
        let lines: Vec<String> = (start.0..=end.0)
            .map(|i| {
                let t = &self.messages[i];
                let from = if i == start.0 { start.1 } else { 0 };
                let to = if i == end.0 {
                    end.1
                } else {
                    t.len() + self.emotes
                };
                let mut out = t[from.min(t.len())..to.min(t.len())].to_string();
                for e in from.saturating_sub(t.len())..to.saturating_sub(t.len()) {
                    out = out + " " + NAMES[e % 4];
                }
                out
            })
            .collect();
        cx.write_to_clipboard(ClipboardItem::new_string(lines.join("\n")));
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        let top = self.top();
        let first = (-top / ROW).max(0.0) as usize;
        let count = (f32::from(bounds.size.height) / ROW) as usize + 2;
        let time = self.start.elapsed().as_secs_f64();
        for i in first..(first + count).min(self.messages.len()) {
            let origin = bounds.origin + point(px(0.), px(top + i as f32 * ROW));
            let line = shape(self.messages[i].clone(), window);
            let len = self.messages[i].len();
            let emote_x = |e: usize| line.width() + px(EMOTE_GAP + e as f32 * STEP);
            if i == self.current && self.focus.is_focused(window) {
                let area = Bounds::new(origin, size(bounds.size.width, px(ROW)));
                window.paint_quad(fill(area, rgb(0x2a2a2a)));
            }
            if let Some((a, b)) = self.selection {
                let (start, end) = (a.min(b), a.max(b));
                if (start.0..=end.0).contains(&i) {
                    let from = if i == start.0 { start.1 } else { 0 };
                    let to = if i == end.0 { end.1 } else { len + self.emotes };
                    let x = |p: usize| {
                        if p <= len {
                            line.x_for_index(p)
                        } else {
                            emote_x(p - len)
                        }
                    };
                    let area = Bounds::from_corners(
                        origin + point(x(from), px(0.)),
                        origin + point(x(to), px(ROW)),
                    );
                    window.paint_quad(fill(area, rgb(0x284678)));
                }
            }
            let _ = line.paint(origin, px(ROW), TextAlign::Left, None, window, cx);
            for e in 0..self.emotes {
                // Same pulse and colour cycle as the egui spike's circles.
                let phase = (time * 2.0 + e as f64 * 0.13).fract() as f32;
                let r = 4.5 * (1.0 + phase);
                let centre = origin + point(emote_x(e) + px(9.), px(ROW / 2.));
                let at = Bounds::new(centre - point(px(r), px(r)), size(px(2. * r), px(2. * r)));
                window.paint_quad(fill(at, hue(phase)).corner_radii(px(r)));
            }
        }
        // Scrollbar thumb.
        let total = self.messages.len() as f32 * ROW;
        let h = f32::from(bounds.size.height);
        if total > h {
            let thumb = (h * h / total).max(24.);
            let y = (h - thumb) * (1.0 - self.scroll / (total - h));
            let at = Bounds::new(
                point(bounds.right() - px(3.), bounds.top() + px(y)),
                size(px(2.), px(thumb)),
            );
            window.paint_quad(fill(at, rgb(0xa0a0a0)));
        }
    }

    /// Moves the current message and scrolls it into view.
    fn step(&mut self, delta: isize) {
        let last = self.messages.len() - 1;
        self.current = self.current.saturating_add_signed(delta).min(last);
        self.selection = None;
        let h = f32::from(self.bounds.size.height);
        let y = self.top() + self.current as f32 * ROW;
        if y < 0.0 {
            self.scroll -= y;
        } else if y + ROW > h {
            self.scroll -= y + ROW - h;
        }
        let max = (self.messages.len() as f32 * ROW - h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// Follows the pointer during a selection drag, including outside the chat area.
    fn track_drag(view: Entity<Self>, window: &mut Window) {
        let moved = view.clone();
        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && e.dragging() {
                moved.update(cx, |s, cx| {
                    if s.drag.is_some() {
                        s.drag = Some(e.position);
                        cx.notify();
                    }
                });
            }
        });
        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                view.update(cx, |s, _| s.drag = None);
            }
        });
    }

    /// Extends the selection to the pointer, scrolling while it is above or below the view.
    fn drag_select(&mut self, window: &mut Window) {
        let Some(mut p) = self.drag else { return };
        let (top, bottom) = (self.bounds.top(), self.bounds.bottom());
        let past = if p.y < top {
            f32::from(top - p.y)
        } else if p.y > bottom {
            f32::from(bottom - p.y)
        } else {
            0.0
        };
        if past != 0.0 {
            let h = f32::from(self.bounds.size.height);
            let max = (self.messages.len() as f32 * ROW - h).max(0.0);
            self.scroll = (self.scroll + past * 0.2).clamp(0.0, max);
            window.request_animation_frame();
        }
        p.y = p.y.max(top).min(bottom - px(1.));
        let at = self.hit(p, window);
        if let Some((_, head)) = &mut self.selection {
            *head = at;
            self.current = at.0;
        }
    }

    /// Value and maximum of a slider.
    fn value(&self, slider: usize) -> (u32, u32) {
        if slider == 0 {
            return (self.emotes as u32, 16);
        }
        let colour = self
            .picker
            .and_then(|i| self.rows.get(i))
            .map_or(0, |row| row.1);
        ((colour >> (8 * (3 - slider))) & 0xff, 255)
    }

    fn set_value(&mut self, slider: usize, value: i64, cx: &mut Context<Self>) {
        let (_, max) = self.value(slider);
        let value = value.clamp(0, i64::from(max)) as u32;
        if slider == 0 {
            self.emotes = value as usize;
        } else if let Some(row) = self.picker.and_then(|i| self.rows.get_mut(i)) {
            let shift = 8 * (3 - slider);
            row.1 = (row.1 & !(0xff << shift)) | (value << shift);
        }
        cx.notify();
    }

    fn slide(&mut self, slider: usize, x: Pixels, cx: &mut Context<Self>) {
        let track = self.tracks[slider];
        let t = f32::from(x - track.left()) / f32::from(track.size.width);
        let (_, max) = self.value(slider);
        self.set_value(slider, (t.clamp(0., 1.) * max as f32).round() as i64, cx);
    }

    fn slider(
        &self,
        n: usize,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let (value, max) = self.value(n);
        let big = i64::from((max / 16).max(1));
        let (track, up, down) = (cx.entity(), cx.entity(), cx.entity());
        div()
            .id(("slider", n))
            .role(Role::Slider)
            .aria_label(label)
            .aria_numeric_value(f64::from(value))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(f64::from(max))
            .focusable()
            .tab_stop(true)
            .w(px(100.))
            .h(px(18.))
            .relative()
            .border_1()
            .border_color(rgba(0x00000000))
            .focus_visible(|s| s.border_color(rgb(0x80b0ff)))
            .cursor_pointer()
            .child(
                canvas(
                    move |b, _, cx| track.update(cx, |s, _| s.tracks[n] = b),
                    |_, _, _, _| {},
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(4.))
                    .w_full()
                    .h(px(8.))
                    .rounded_sm()
                    .bg(rgb(0x3c3c3c)),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(value as f32 / max as f32 * 88.))
                    .w(px(10.))
                    .h(px(16.))
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(0xb4b4b4))
                    .bg(rgb(0x3c3c3c)),
            )
            .on_a11y_action(AccessibleAction::Increment, move |_, _, cx| {
                up.update(cx, |s, cx| s.set_value(n, i64::from(s.value(n).0) + 1, cx));
            })
            .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| {
                down.update(cx, |s, cx| s.set_value(n, i64::from(s.value(n).0) - 1, cx));
            })
            .on_key_down(cx.listener(move |s, e: &KeyDownEvent, _, cx| {
                let delta = match e.keystroke.key.as_str() {
                    "left" | "down" => -1,
                    "right" | "up" => 1,
                    "pagedown" => -big,
                    "pageup" => big,
                    _ => return,
                };
                s.set_value(n, i64::from(s.value(n).0) + delta, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| s.slide(n, e.position.x, cx)),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    s.slide(n, e.position.x, cx);
                }
            }))
    }

    /// "Always on top" covers every window, as the C++ `windowTopMost` setting does.
    fn apply_second(&self, cx: &mut Context<Self>) {
        if let Some(second) = self.second {
            let on_top = self.on_top;
            let _ = second.update(cx, |_, w, cx| platform::apply(w, on_top, false, cx));
        }
    }

    fn apply_window(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.apply_second(cx);
        self.status = platform::apply(window, self.on_top, self.frameless, cx)
            .err()
            .unwrap_or_default()
            .into();
    }

    fn toggle_attach(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.attach.take().is_some() {
            self.status = "".into();
            return;
        }
        let own = platform::own_handle(window);
        self.status = "focus the target window within 3 seconds".into();
        self.attach = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let target = platform::attachment(own);
            let _ = this.update(cx, |s, cx| {
                s.status = target.err().unwrap_or("attached").into();
                cx.notify();
            });
            if let Ok(target) = target {
                while platform::follow(target) {
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
            }
            let _ = this.update(cx, |s, cx| {
                s.attach = None;
                if target.is_ok() {
                    s.status = "target window closed".into();
                }
                cx.notify();
            });
        }));
    }

    fn pick(&mut self, row: usize, cx: &mut Context<Self>) {
        self.picker = (self.picker != Some(row)).then_some(row);
        self.hex.update(cx, |input, cx| {
            input.content = "".into();
            input.clear_cursor();
            cx.notify();
        });
        cx.notify();
    }

    fn colour_picker(&self, row: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        const PRESETS: [u32; 12] = [
            0xff8080, 0xffb060, 0xffff00, 0x80ff80, 0x40e0d0, 0x80b0ff, 0xc080ff, 0xff80d0,
            0xffffff, 0x808080, 0x7f3f3f, 0x284678,
        ];
        let colour = self.rows[row].1;
        div()
            .id("picker")
            .role(Role::Group)
            .aria_label("Colour picker")
            .flex()
            .flex_col()
            .gap_1()
            .pt_1()
            .child(div().h(px(18.)).w_full().bg(rgb(colour)))
            .child(format!("#{colour:06x}"))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(PRESETS.iter().enumerate().map(|(n, &preset)| {
                        button(("preset", n), format!("Colour #{preset:06x}"))
                            .size(px(18.))
                            .bg(rgb(preset))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(r) = s.rows.get_mut(row) {
                                    r.1 = preset;
                                }
                                cx.notify();
                            }))
                    })),
            )
            .child(self.slider(1, "Red", cx))
            .child(self.slider(2, "Green", cx))
            .child(self.slider(3, "Blue", cx))
            .child(div().child(self.hex.clone()).on_key_down(cx.listener(
                move |s, e: &KeyDownEvent, _, cx| {
                    if e.keystroke.key != "enter" {
                        return;
                    }
                    let text = s.hex.read(cx).content.clone();
                    let digits = text.trim().trim_start_matches('#');
                    match u32::from_str_radix(digits, 16) {
                        Ok(value) if digits.len() == 6 => {
                            if let Some(r) = s.rows.get_mut(row) {
                                r.1 = value;
                            }
                            s.status = "".into();
                        }
                        _ => s.status = "enter six hex digits".into(),
                    }
                    cx.notify();
                },
            )))
            .child(
                button("close-picker", "Close colour picker")
                    .child("Close")
                    .on_click(cx.listener(move |s, _, _, cx| s.pick(row, cx))),
            )
    }
}

/// egui's `Hsva::new(h, 0.7, 0.9, 1.0)`: HSV in linear light, shown as sRGB.
fn hue(h: f32) -> Rgba {
    let c = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        let v = 0.9 - 0.9 * 0.7 * k.min(4.0 - k).clamp(0.0, 1.0);
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    Rgba {
        r: c(5.0),
        g: c(3.0),
        b: c(1.0),
        a: 1.0,
    }
}

fn check(
    label: &'static str,
    on: bool,
    f: impl Fn(&mut Spike, &mut Window, &mut Context<Spike>) + 'static,
    cx: &mut Context<Spike>,
) -> impl IntoElement {
    div()
        .id(label)
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .focusable()
        .tab_stop(true)
        .flex()
        .items_center()
        .gap_1()
        .border_1()
        .border_color(rgba(0x00000000))
        .focus_visible(|s| s.border_color(rgb(0x80b0ff)))
        .cursor_pointer()
        .child(
            div()
                .size(px(14.))
                .rounded_sm()
                .bg(rgb(0x3c3c3c))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(11.))
                .child(if on { "\u{2713}" } else { "" }),
        )
        .child(label)
        .on_click(cx.listener(move |s, _, w, cx| {
            f(s, w, cx);
            cx.notify();
        }))
}

/// A focusable button; Enter and Space click it.
fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .px_1()
        .rounded_sm()
        .bg(rgb(0x3c3c3c))
        .border_1()
        .border_color(rgba(0x00000000))
        .focus_visible(|s| s.border_color(rgb(0x80b0ff)))
        .cursor_pointer()
}

struct Second;
impl Render for Second {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_2()
            .bg(rgb(0x1b1b1b))
            .text_color(rgb(0x8c8c8c))
            .font_family("Ubuntu")
            .text_size(px(14.))
            .child("A second native window")
    }
}

fn title(text: &'static str) -> Option<TitlebarOptions> {
    Some(TitlebarOptions {
        title: Some(text.into()),
        ..Default::default()
    })
}

impl Spike {
    fn toggle_second(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.second.take() {
            let _ = open.update(cx, |_, w, _| w.remove_window());
            return;
        }
        let bounds = Bounds::centered(None, size(px(320.), px(200.)), cx);
        let options = WindowOptions {
            titlebar: title("Second window"),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let spike = cx.entity();
        let task = cx.open_window(options, move |_, cx| {
            let second = cx.new(|_| Second);
            // Untick the box when the window is closed from its title bar.
            cx.observe_release(&second, move |_, cx| {
                spike.update(cx, |s, cx| {
                    s.second = None;
                    cx.notify();
                })
            })
            .detach();
            second
        });
        cx.spawn(async move |this, cx| {
            let window = task.await.ok();
            let _ = this.update(cx, |s, cx| {
                s.second = window;
                if s.on_top {
                    s.apply_second(cx);
                }
            });
        })
        .detach();
    }

    fn table(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .id("settings")
            .w(px(180.))
            .h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .px_2()
            .py_1()
            .border_l_1()
            .border_color(rgb(0x3c3c3c))
            .child(
                button("sort", "Sort by phrase")
                    .child("Sort by phrase")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.picker = None;
                        s.rows
                            .sort_by_key(|(input, _)| input.read(cx).content.to_string());
                        cx.notify();
                    })),
            )
            .child(
                button("add", "Add row")
                    .child("Add row")
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.rows.push((input::new("", "", "Phrase", cx), 0xffff00));
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("table")
                    .role(Role::Table)
                    .aria_label("Highlight phrases")
                    .aria_row_count(self.rows.len())
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(self.rows.iter().enumerate().map(|(i, (field, colour))| {
                        div()
                            .id(("table-row", i))
                            .role(Role::Row)
                            .aria_row_index(i + 1)
                            .flex()
                            .w_full()
                            .gap_2()
                            .child(div().flex_1().overflow_hidden().child(field.clone()))
                            .child(
                                button(
                                    ("swatch", i),
                                    format!("Colour for row {}: #{colour:06x}", i + 1),
                                )
                                .w(px(40.))
                                .h(px(18.))
                                .bg(rgb(*colour))
                                .on_click(cx.listener(move |s, _, _, cx| s.pick(i, cx))),
                            )
                    })),
            )
            .children(
                self.picker
                    .filter(|&i| i < self.rows.len())
                    .map(|i| self.colour_picker(i, cx)),
            )
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ms = self.last.elapsed().as_secs_f32() * 1000.0;
        self.last = Instant::now();
        if self.emotes > 0 {
            window.request_animation_frame();
        }
        let view = cx.entity();
        let chat = canvas(
            move |bounds, _, cx| view.update(cx, |s, _| s.bounds = bounds),
            {
                let view = cx.entity();
                move |bounds, _, window, cx| {
                    window.with_content_mask(Some(ContentMask { bounds }), |window| {
                        view.clone().update(cx, |s, cx| s.paint(bounds, window, cx));
                        Spike::track_drag(view.clone(), window);
                    })
                }
            },
        )
        .size_full();
        self.drag_select(window);
        if let Some(name) = platform::take_channel() {
            self.messages.push(format!("channel set to {name}").into());
        }
        // Row nodes for screen readers, built only while one is listening.
        let rows = window.is_a11y_active().then(|| {
            let top = self.top();
            let first = (-top / ROW).max(0.0) as usize;
            let count = (f32::from(self.bounds.size.height) / ROW) as usize + 1;
            let end = (first + count).min(self.messages.len());
            (first..end)
                .map(|i| {
                    let mut label = self.messages[i].to_string();
                    for e in 0..self.emotes {
                        label = label + " " + NAMES[e % 4];
                    }
                    let row = div()
                        .id(("message", i))
                        .role(Role::ListItem)
                        .aria_label(label)
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(self.messages.len())
                        .aria_selected(i == self.current)
                        .absolute()
                        .left_0()
                        .top(px(top + i as f32 * ROW))
                        .w_full()
                        .h(px(ROW));
                    if i == self.current {
                        row.aria_active_descendant()
                    } else {
                        row
                    }
                })
                .collect::<Vec<_>>()
        });
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .px_2()
            .py(px(3.))
            .border_b_1()
            .border_color(rgb(0x3c3c3c))
            .text_color(rgb(0xb4b4b4))
            .child(check(
                "Always on top",
                self.on_top,
                |s, w, cx| {
                    s.on_top = !s.on_top;
                    s.apply_window(w, cx);
                },
                cx,
            ))
            .child(check(
                "Frameless",
                self.frameless,
                |s, w, cx| {
                    s.frameless = !s.frameless;
                    s.apply_window(w, cx);
                },
                cx,
            ))
            .child(check(
                "Second window",
                self.second.is_some(),
                |s, _, cx| s.toggle_second(cx),
                cx,
            ))
            .child(check(
                "Settings table",
                self.settings,
                |s, _, _| s.settings = !s.settings,
                cx,
            ))
            .child(check(
                "Attach",
                self.attach.is_some(),
                |s, w, cx| s.toggle_attach(w, cx),
                cx,
            ))
            .child(self.slider(0, "Emotes per row", cx))
            .child(
                div()
                    .w(px(40.))
                    .rounded_sm()
                    .bg(rgb(0x3c3c3c))
                    .flex()
                    .justify_center()
                    .child(self.emotes.to_string()),
            )
            .child(div().text_color(rgb(0x8c8c8c)).child("emotes per row"))
            .child(
                div()
                    .text_color(rgb(0x8c8c8c))
                    .child(format!("frame interval {ms:.1} ms")),
            )
            .child(div().text_color(rgb(0xffb060)).child(self.status.clone()));
        let area = div()
            .id("chat")
            .role(Role::List)
            .aria_label("Chat messages")
            .flex_1()
            .h_full()
            .px_2()
            .pt_1()
            .pb_1()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                let page = (f32::from(s.bounds.size.height) / ROW) as isize;
                match e.keystroke.key.as_str() {
                    "c" if e.keystroke.modifiers.secondary(cx) => s.copy(cx),
                    "up" => s.step(-1),
                    "down" => s.step(1),
                    "pageup" => s.step(-page),
                    "pagedown" => s.step(page),
                    "home" => s.step(isize::MIN),
                    "end" => s.step(isize::MAX),
                    _ => return,
                }
                cx.notify();
            }))
            .on_scroll(cx.listener(|s, e: &ScrollEvent, _, cx| {
                let max =
                    (s.messages.len() as f32 * ROW - f32::from(s.bounds.size.height)).max(0.0);
                s.scroll = (s.scroll + f32::from(e.delta.pixel_delta(px(ROW)).y)).clamp(0.0, max);
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, w, cx| {
                    w.focus(&s.focus, cx);
                    let at = s.hit(e.position, w);
                    s.selection = Some((at, at));
                    s.current = at.0;
                    s.drag = Some(e.position);
                    cx.notify();
                }),
            )
            .child(
                div()
                    .relative()
                    .size_full()
                    .overflow_hidden()
                    .child(chat)
                    .children(rows.into_iter().flatten()),
            );
        div()
            .on_action(|_: &NextField, w, cx| w.focus_next(cx))
            .on_action(|_: &PreviousField, w, cx| w.focus_prev(cx))
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1b1b1b))
            .text_color(rgb(0xdddddd))
            .font_family("Ubuntu")
            .font_weight(FontWeight::LIGHT)
            .text_size(px(14.))
            .line_height(px(18.))
            .children((!self.is_embed).then_some(bar))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .overflow_hidden()
                    .child(area)
                    .children(self.settings.then(|| self.table(cx))),
            )
            .child(
                div()
                    .px_2()
                    .py(px(2.))
                    .border_t_1()
                    .border_color(rgb(0x3c3c3c))
                    .child(div().bg(rgb(0x0a0a0a)).px(px(1.)).child(self.input.clone()))
                    .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                        let text = s.input.read(cx).content.clone();
                        if e.keystroke.key == "enter" && !text.is_empty() {
                            s.messages.push(format!("you: {text}").into());
                            s.input.update(cx, |input, cx| {
                                input.content = "".into();
                                input.clear_cursor();
                                cx.notify();
                            });
                            cx.notify();
                        }
                    })),
            )
    }
}

/// The window to embed into, from C++ `Args`: `--x-attach-split-to-window=<id>`.
fn parent_window(mut args: impl Iterator<Item = String>) -> Option<u64> {
    const FLAG: &str = "--x-attach-split-to-window";
    while let Some(arg) = args.next() {
        if arg == FLAG {
            return args.next()?.parse().ok();
        }
        if let Some(id) = arg.strip_prefix(FLAG).and_then(|a| a.strip_prefix('=')) {
            return id.parse().ok();
        }
    }
    None
}

/// Opens the WP-004 spike window and returns when the application quits.
#[allow(clippy::expect_used)] // the font is compiled in, and a failed window open is fatal
pub fn run_spike() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![Cow::Borrowed(
                include_bytes!("../fonts/Ubuntu-Light.ttf").as_slice(),
            )])
            .expect("load font");
        input::bind(cx);
        cx.bind_keys([
            KeyBinding::new("tab", NextField, None),
            KeyBinding::new("shift-tab", PreviousField, None),
        ]);
        let samples = [
            "PepeLaugh he doesn't know",
            "mixed scripts: héllo 日本語 한국어 العربية",
            "colour emoji: 😂 👍🏽 👨‍👩‍👧 🇸🇪",
        ];
        let messages = (0..500)
            .map(|i| format!("user{}: {} #{i}", i % 37, samples[i % 3]).into())
            .collect::<Vec<SharedString>>();
        let input = input::new("", "Type a message (test IME here)", "Chat message", cx);
        let hex = input::new("", "#rrggbb, then Enter", "Hex colour", cx);
        let rows = vec![(input::new("Cyclone", "", "Phrase", cx), 0xff8080)];
        let parent = parent_window(std::env::args());
        let mut bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        if parent.is_some() {
            bounds.origin = point(px(0.), px(0.));
        }
        let options = WindowOptions {
            titlebar: parent
                .is_none()
                .then(|| title("Dggerino WP-004 spike"))
                .flatten(),
            inactive_frame_interval: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, move |window, cx| {
            if let Some(parent) = parent {
                platform::embed_in(window, parent, cx);
            }
            platform::keep_animating_on_title_bar_press(window);
            let focus = cx.focus_handle().tab_stop(true);
            window.focus(&focus, cx);
            cx.new(|_| Spike {
                current: messages.len() - 1,
                messages,
                input,
                rows,
                picker: None,
                hex,
                focus,
                emotes: 16,
                scroll: 0.0,
                selection: None,
                bounds: Bounds::default(),
                tracks: [Bounds::default(); 4],
                attach: None,
                drag: None,
                is_embed: parent.is_some(),
                status: SharedString::default(),
                start: Instant::now(),
                last: Instant::now(),
                on_top: false,
                frameless: false,
                second: None,
                settings: false,
            })
        })
        .detach();
        cx.activate(true);
    });
}
