// SPDX-License-Identifier: MIT
//! The only crate that depends on the UI toolkit (GPUI): windows, tabs, splits, dialogs, settings pages, themes.
//!
//! Replaces C++ paths under `src/` (unless noted): see README.md. Owner: WP-202, WP-203, WP-301, WP-302, WP-303, WP-307, WP-410, WP-501, WP-503.
//!
//! So far this holds only the WP-004 validation spike.

mod input;

use std::{borrow::Cow, time::Instant};

use gpui::*;

const ROW: f32 = 22.0;
const EMOTE_GAP: f32 = 6.0;
const STEP: f32 = 21.0;
const NAMES: [&str; 4] = ["PepeLaugh", "OverRustle", "DANKMEMES", "Klappa"];
/// (message index, byte offset; each emote past the text counts as one more).
type Pos = (usize, usize);

struct Spike {
    messages: Vec<SharedString>,
    input: Entity<input::TextInput>,
    rows: Vec<(Entity<input::TextInput>, usize)>,
    focus: FocusHandle,
    emotes: usize,
    /// Pixels scrolled up from the bottom.
    scroll: f32,
    selection: Option<(Pos, Pos)>,
    bounds: Bounds<Pixels>,
    slider: Bounds<Pixels>,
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
        let Some((a, b)) = self.selection else { return };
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

    fn slide(&mut self, x: Pixels) {
        let t = f32::from(x - self.slider.left()) / f32::from(self.slider.size.width);
        self.emotes = (t.clamp(0., 1.) * 16.).round() as usize;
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
        .flex()
        .items_center()
        .gap_1()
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

fn button(label: &'static str) -> Stateful<Div> {
    div()
        .id(label)
        .px_1()
        .rounded_sm()
        .bg(rgb(0x3c3c3c))
        .cursor_pointer()
        .child(label)
}

#[cfg(windows)]
fn hwnd(window: &Window) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Applies "always on top" and "frameless" outside GPUI's update, as Win32 calls back into it.
#[cfg(windows)]
#[allow(unsafe_code)]
fn apply_window(window: &Window, on_top: bool, frameless: bool, cx: &mut App) {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let Some(h) = hwnd(window) else { return };
    cx.spawn(async move |_| {
        // SAFETY: the handle belongs to the main window, which outlives this task.
        unsafe {
            let h = h as _;
            let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            SetWindowLongPtrW(
                h,
                GWL_STYLE,
                if frameless {
                    style & !frame
                } else {
                    style | frame
                },
            );
            let after = if on_top { HWND_TOPMOST } else { HWND_NOTOPMOST };
            SetWindowPos(
                h,
                after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
            );
        }
    })
    .detach();
}
#[cfg(not(windows))]
fn apply_window(_: &Window, _: bool, _: bool, _: &mut App) {}

/// Keeps animations running while the title bar is held still. Windows stops dispatching messages
/// there until the mouse moves, so post a movement, as winit does.
#[cfg(windows)]
#[allow(unsafe_code)]
fn keep_animating_on_title_bar_press(window: &Window) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        HTCAPTION, PostMessageW, WM_MOUSEMOVE, WM_NCLBUTTONDOWN,
    };

    unsafe extern "system" fn proc(
        h: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: Windows calls this with the live handle of the subclassed window.
        unsafe {
            if msg == WM_NCLBUTTONDOWN && wparam == HTCAPTION as WPARAM {
                PostMessageW(h, WM_MOUSEMOVE, 0, 0);
            }
            DefSubclassProc(h, msg, wparam, lparam)
        }
    }

    if let Some(h) = hwnd(window) {
        // SAFETY: called on the window's own thread; `proc` is a plain function with no state.
        unsafe { SetWindowSubclass(h as _, Some(proc), 1, 0) };
    }
}
#[cfg(not(windows))]
fn keep_animating_on_title_bar_press(_: &Window) {}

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
            let _ = this.update(cx, |s, _| s.second = window);
        })
        .detach();
    }

    fn table(&self, cx: &mut Context<Self>) -> impl IntoElement {
        const SWATCHES: [u32; 4] = [0xff8080, 0xffff00, 0x80ff80, 0x80b0ff];
        div()
            .w(px(140.))
            .flex()
            .flex_col()
            .items_start()
            .gap_1()
            .px_2()
            .py_1()
            .border_l_1()
            .border_color(rgb(0x3c3c3c))
            .child(
                button("Sort by phrase").on_click(cx.listener(|s, _, _, cx| {
                    s.rows
                        .sort_by_key(|(input, _)| input.read(cx).content.to_string());
                    cx.notify();
                })),
            )
            .child(button("Add row").on_click(cx.listener(|s, _, _, cx| {
                s.rows.push((input::new("", "", cx), 1));
                cx.notify();
            })))
            .children(self.rows.iter().enumerate().map(|(i, (field, colour))| {
                div()
                    .flex()
                    .w_full()
                    .gap_2()
                    .child(div().flex_1().overflow_hidden().child(field.clone()))
                    .child(
                        div()
                            .id(("swatch", i))
                            .w(px(40.))
                            .h(px(18.))
                            .bg(rgb(SWATCHES[*colour % 4]))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.rows[i].1 += 1;
                                cx.notify();
                            })),
                    )
            }))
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
                        view.clone().update(cx, |s, cx| s.paint(bounds, window, cx))
                    })
                }
            },
        )
        .size_full();
        let track = cx.entity();
        let slider = div()
            .id("slider")
            .w(px(100.))
            .h(px(18.))
            .relative()
            .cursor_pointer()
            .child(
                canvas(
                    move |b, _, cx| track.update(cx, |s, _| s.slider = b),
                    |_, _, _, _| {},
                )
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(5.))
                    .w_full()
                    .h(px(8.))
                    .rounded_sm()
                    .bg(rgb(0x3c3c3c)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(1.))
                    .left(px(self.emotes as f32 / 16. * 90.))
                    .w(px(10.))
                    .h(px(16.))
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(0xb4b4b4))
                    .bg(rgb(0x3c3c3c)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    s.slide(e.position.x);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                if e.dragging() {
                    s.slide(e.position.x);
                    cx.notify();
                }
            }));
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
                    apply_window(w, s.on_top, s.frameless, cx);
                },
                cx,
            ))
            .child(check(
                "Frameless",
                self.frameless,
                |s, w, cx| {
                    s.frameless = !s.frameless;
                    apply_window(w, s.on_top, s.frameless, cx);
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
            .child(slider)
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
            );
        let area = div()
            .flex_1()
            .h_full()
            .px_2()
            .pt_1()
            .pb_1()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, _, cx| {
                if e.keystroke.modifiers.secondary(cx) && e.keystroke.key == "c" {
                    s.copy(cx);
                }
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
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, w, cx| {
                if e.dragging() {
                    let at = s.hit(e.position, w);
                    if let Some((_, head)) = &mut s.selection {
                        *head = at;
                    }
                    cx.notify();
                }
            }))
            .child(chat);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x1b1b1b))
            .text_color(rgb(0xdddddd))
            .font_family("Ubuntu")
            .font_weight(FontWeight::LIGHT)
            .text_size(px(14.))
            .line_height(px(18.))
            .child(bar)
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
        let samples = [
            "PepeLaugh he doesn't know",
            "mixed scripts: héllo 日本語 한국어 العربية",
            "colour emoji: 😂 👍🏽 👨‍👩‍👧 🇸🇪",
        ];
        let messages = (0..500)
            .map(|i| format!("user{}: {} #{i}", i % 37, samples[i % 3]).into())
            .collect();
        let input = input::new("", "Type a message (test IME here)", cx);
        let rows = vec![(input::new("Cyclone", "", cx), 0)];
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        let options = WindowOptions {
            titlebar: title("Dggerino WP-004 spike"),
            inactive_frame_interval: None,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            keep_animating_on_title_bar_press(window);
            cx.new(|cx| Spike {
                messages,
                input,
                rows,
                focus: cx.focus_handle(),
                emotes: 16,
                scroll: 0.0,
                selection: None,
                bounds: Bounds::default(),
                slider: Bounds::default(),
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
