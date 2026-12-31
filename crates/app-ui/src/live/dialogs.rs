// SPDX-License-Identifier: MIT
//! "Pick Font" (`FontDialog.cpp`) and the colour picker (`ColorPickerDialog.cpp`), each in a
//! window of its own.

use std::{cell::Cell, rc::Rc, sync::OnceLock};

use chat_rules::highlights::SavedHighlight;
use cosmic_text::fontdb;
use gpui::prelude::*;
use gpui::{
    Background, BorderStyle, Bounds, ClickEvent, Context, Corners, DispatchPhase, Div, Entity,
    FontWeight, KeyDownEvent, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollHandle, SharedString, Stateful, Window, canvas, div, fill, img,
    linear_color_stop, linear_gradient, point, px, quad, rgb, rgba, size,
};
use serde_json::Value;

use super::{
    ChatWindow,
    popup::PopupKind,
    settings::{RING, SCROLL_DOWN, SCROLL_UP, bevel, face, paint_glyph},
    settings_input_style,
};
use crate::{
    appearance::{FONT_FAMILY, FONT_SIZE, FONT_WEIGHT, LINE_COLOR},
    fonts::PX_PER_POINT,
    input::{self, TextInput},
};

/// `QFontDatabase::standardSizes`.
const SIZES: [i32; 18] = [
    6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72,
];
/// `ColorProvider::initDefaultColors`, as RGBA. The grid shows the first fifteen.
const DEFAULT_COLORS: [u32; 15] = [
    0x4b7f_6b64,
    0x697f_3f64,
    0x3f53_7f64,
    0x487f_3f64,
    0x1f8d_2b73,
    0x1c7e_8d5a,
    0x888d_315a,
    0x8f30_187f,
    0x1c8d_755a,
    0x7f3f_497f,
    0xc466_ff64,
    0xc466_ff64,
    0xff66_b264,
    0x50c8_7864,
    0xffbe_3c64,
];
/// The blue edge of a dialog's default button.
pub(super) const DEFAULT_EDGE: u32 = 0x53_a0_ed;
/// The smallest and largest size in the box, as the `QSpinBox` of the C++ has them.
const SIZE_LIMITS: (i32, i32) = (1, 99);
/// The side of the saturation and brightness square, and the width of the sliders.
const CANVAS: f32 = 256.0;
const SLIDER: f32 = 12.0;
/// The fields of the colour picker, in the order of [`Dialogs::channels`].
const CHANNELS: [&str; 4] = ["Red:", "Green:", "Blue:", "Alpha:"];
const SELECTED: u32 = 0x2a_82_da;

/// What a picked colour is put into.
#[derive(Debug, Clone, Copy)]
pub(super) enum ColorTarget {
    /// `/appearance/messages/lastMessageColor`.
    Line,
    /// The highlight being edited (see `highlights`).
    Highlight,
}

/// The part of the picker that the mouse holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Shade,
    Hue,
    Alpha,
}

/// A text box and what it held when last looked at.
struct Entry {
    input: Entity<TextInput>,
    seen: String,
}

impl Entry {
    fn new(hint: &'static str, label: &'static str, cx: &mut Context<ChatWindow>) -> Self {
        let input = input::new("", hint, label, settings_input_style(), cx);
        cx.observe(&input, |this: &mut ChatWindow, input, cx| {
            this.dialog_typed(&input, cx);
        })
        .detach();
        Self {
            input,
            seen: String::new(),
        }
    }

    /// Puts `text` in the box, which is not taken as typed.
    fn show(&mut self, text: String, window: &mut Window, cx: &mut Context<ChatWindow>) {
        if self.seen != text {
            self.seen.clone_from(&text);
            self.input
                .update(cx, |input, cx| input.set_text(&text, window, cx));
        }
    }

    /// The new text, if the box was typed in.
    fn typed(&mut self, input: &Entity<TextInput>, cx: &Context<ChatWindow>) -> Option<String> {
        if self.input != *input {
            return None;
        }
        let text = input.read(cx).content.to_string();
        (text != self.seen).then(|| {
            self.seen.clone_from(&text);
            text
        })
    }
}

/// The state of both dialogs.
pub(super) struct Dialogs {
    /// The font the dialog shows: family, size in points, weight.
    family: String,
    points: i32,
    weight: i32,
    /// The font to go back to unless the dialog is left with Ok.
    revert: Option<(String, i32, i32)>,
    search: Entry,
    size: Entry,
    family_scroll: ScrollHandle,
    family_drag: Rc<Cell<Option<Pixels>>>,
    size_scroll: ScrollHandle,
    size_drag: Rc<Cell<Option<Pixels>>>,
    target: ColorTarget,
    /// Red, green, blue, alpha.
    color: [u8; 4],
    /// Hue (0 to 360), saturation and value (0 to 1). Kept beside `color`, which loses the hue
    /// of a grey.
    hsv: [f32; 3],
    held: Rc<Cell<Option<Part>>>,
    hex: Entry,
    channels: [Entry; 4],
}

impl Dialogs {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        Self {
            family: String::new(),
            points: crate::fonts::DEFAULT_SIZE,
            weight: 400,
            revert: None,
            search: Entry::new("Search...", "Search fonts", cx),
            size: Entry::new("", "Font size", cx),
            family_scroll: ScrollHandle::new(),
            family_drag: Rc::default(),
            size_scroll: ScrollHandle::new(),
            size_drag: Rc::default(),
            target: ColorTarget::Line,
            color: [0, 0, 0, 0xff],
            hsv: [0.0; 3],
            held: Rc::default(),
            hex: Entry::new("#rrggbbaa", "Hex", cx),
            channels: CHANNELS.map(|name| Entry::new("", name, cx)),
        }
    }

    /// The box that the search hotkey focuses.
    pub(super) fn search_input(&self) -> Entity<TextInput> {
        self.search.input.clone()
    }

    fn set_rgba(&mut self, color: [u8; 4]) {
        self.color = color;
        let [hue, saturation, value] = to_hsv(color);
        if saturation > 0.0 {
            self.hsv = [hue, saturation, value];
        } else {
            self.hsv = [self.hsv[0], saturation, value];
        }
    }

    fn set_hsv(&mut self, hsv: [f32; 3]) {
        self.hsv = hsv;
        let [r, g, b] = from_hsv(hsv);
        self.color = [r, g, b, self.color[3]];
    }
}

/// The installed font families, each with the weights it has, in order of name.
fn families() -> &'static [(String, Vec<i32>)] {
    static FAMILIES: OnceLock<Vec<(String, Vec<i32>)>> = OnceLock::new();
    FAMILIES.get_or_init(|| {
        let mut database = fontdb::Database::new();
        database.load_system_fonts();
        let mut families = std::collections::BTreeMap::<String, Vec<i32>>::new();
        for face in database.faces() {
            let Some((name, _)) = face.families.first() else {
                continue;
            };
            // private and vertical families
            if name.starts_with('.') || name.starts_with('@') {
                continue;
            }
            let weights = families.entry(name.clone()).or_default();
            // A variable font is one face that names its other weights.
            let named = database.with_face_data(face.id, |data, index| {
                let face = ttf_parser::RawFace::parse(data, index).ok()?;
                let table = face.table(ttf_parser::Tag::from_bytes(b"fvar"))?;
                Some(named_weights(table))
            });
            let own = i32::from(face.weight.0);
            for weight in named.flatten().into_iter().flatten().chain([own]) {
                if let Err(index) = weights.binary_search(&weight) {
                    weights.insert(index, weight);
                }
            }
        }
        let mut families: Vec<_> = families.into_iter().collect();
        // QFontDatabase lists names without putting all-capital prefixes before
        // the rest of the alphabet (for example SF after Segoe, not before Sans).
        families.sort_by_cached_key(|(name, _)| name.to_lowercase());
        families
    })
}

/// The weights of the named instances in a font's `fvar` table.
fn named_weights(table: &[u8]) -> Vec<i32> {
    let word = |at: usize| {
        let bytes = table.get(at..at + 2)?;
        Some(usize::from(u16::from_be_bytes([bytes[0], bytes[1]])))
    };
    let read = || {
        let (axes, count, size) = (word(4)?, word(8)?, word(10)?);
        let weight = (0..count).find(|axis| {
            let at = axes + axis * size;
            table.get(at..at + 4) == Some(b"wght")
        })?;
        let (instances, instance_size) = (word(12)?, word(14)?);
        // each is a name, flags and then a 16.16 number for every axis
        let first = axes + count * size + 4 + weight * 4;
        let weights = (0..instances).filter_map(|index| word(first + index * instance_size));
        Some(
            weights
                .filter_map(|weight| i32::try_from(weight).ok())
                .collect(),
        )
    };
    read().unwrap_or_default()
}

fn weights_of(family: &str) -> &'static [i32] {
    families()
        .iter()
        .find(|(name, _)| name == family)
        .map_or(&[400][..], |(_, weights)| weights.as_slice())
}

/// Hue, saturation and value of an RGB colour.
fn to_hsv([r, g, b, _]: [u8; 4]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|part| f32::from(part) / 255.0);
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    let hue = if delta <= 0.0 {
        0.0
    } else if max <= r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max <= g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    let saturation = if max > 0.0 { delta / max } else { 0.0 };
    [hue, saturation, max]
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn from_hsv([hue, saturation, value]: [f32; 3]) -> [u8; 3] {
    let channel = |offset: f32| {
        let k = (offset + hue / 60.0).rem_euclid(6.0);
        let part = value - value * saturation * k.min(4.0 - k).clamp(0.0, 1.0);
        (part.clamp(0.0, 1.0) * 255.0).round() as u8
    };
    [channel(5.0), channel(3.0), channel(1.0)]
}

/// `#RRGGBB` or `#RRGGBBAA`, as typed in the picker.
fn parse_typed(text: &str) -> Option<[u8; 4]> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(digits, 16).ok()?;
    // in the short forms each digit stands for two of itself
    let doubled = |shift: u32| u8::try_from((value >> shift) & 0xf).map(|d| d * 0x11).ok();
    match digits.len() {
        3 => Some([doubled(8)?, doubled(4)?, doubled(0)?, 0xff]),
        4 => Some([doubled(12)?, doubled(8)?, doubled(4)?, doubled(0)?]),
        6 => Some(((value << 8) | 0xff).to_be_bytes()),
        8 => Some(value.to_be_bytes()),
        _ => None,
    }
}

/// `#RRGGBB` or `#AARRGGBB`, as the settings file has it, as RGBA.
fn parse_saved(text: &str) -> Option<[u8; 4]> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    let [a, r, g, b] = value.to_be_bytes();
    match digits.len() {
        6 => Some([r, g, b, 0xff]),
        8 => Some([r, g, b, a]),
        _ => None,
    }
}

/// `QColor::name(QColor::HexArgb)`.
fn saved_name([r, g, b, a]: [u8; 4]) -> String {
    format!("#{a:02x}{r:02x}{g:02x}{b:02x}")
}

/// The corners of `area` that are also corners of `bounds`, rounded.
fn rounded(area: Bounds<Pixels>, bounds: Bounds<Pixels>, radius: Pixels) -> Corners<Pixels> {
    let pick = |on: bool| if on { radius } else { px(0.0) };
    let (top, left) = (area.top() <= bounds.top(), area.left() <= bounds.left());
    let (bottom, right) = (
        area.bottom() >= bounds.bottom(),
        area.right() >= bounds.right(),
    );
    Corners {
        top_left: pick(top && left),
        top_right: pick(top && right),
        bottom_right: pick(bottom && right),
        bottom_left: pick(bottom && left),
    }
}

/// Fills `area`, rounding it where it reaches the corners of `bounds`.
fn fill_within(
    window: &mut Window,
    area: Bounds<Pixels>,
    bounds: Bounds<Pixels>,
    radius: Pixels,
    color: impl Into<Background>,
) {
    let mut square = fill(area, color);
    square.corner_radii = rounded(area, bounds, radius);
    window.paint_quad(square);
}

/// The squares behind a colour that can be seen through.
fn checkerboard(window: &mut Window, bounds: Bounds<Pixels>, side: Pixels, radius: Pixels) {
    fill_within(window, bounds, bounds, radius, rgb(0xff_ff_ff));
    let mut y = bounds.top();
    let mut odd_row = false;
    while y < bounds.bottom() {
        let mut x = bounds.left() + if odd_row { side } else { px(0.0) };
        while x < bounds.right() {
            let square = size(side.min(bounds.right() - x), side.min(bounds.bottom() - y));
            let area = Bounds::new(point(x, y), square);
            fill_within(window, area, bounds, radius, rgb(0xcc_cc_cc));
            x += side * 2.0;
        }
        y += side;
        odd_row = !odd_row;
    }
}

/// A `ColorButton`: the colour over squares, with a light rounded edge.
pub(super) fn color_face(color: [u8; 4]) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            if color[3] != 0xff {
                let side = (bounds.size.height / 2.0).min(px(10.0));
                checkerboard(window, bounds, side, px(5.0));
            }
            window.paint_quad(quad(
                bounds,
                px(5.0),
                rgba(u32::from_be_bytes(color)),
                px(1.0),
                rgba(0xff_ff_ff_7f),
                BorderStyle::Solid,
            ));
        },
    )
    .size_full()
}

/// The ring that marks the chosen point.
fn marker(window: &mut Window, center: Point<Pixels>, radius: f32, color: [u8; 3], edge: u32) {
    let [r, g, b] = color;
    let origin = point(center.x - px(radius), center.y - px(radius));
    window.paint_quad(quad(
        Bounds::new(origin, size(px(radius * 2.0), px(radius * 2.0))),
        px(radius),
        rgb(u32::from_be_bytes([0, r, g, b])),
        px(2.0),
        rgb(edge),
        BorderStyle::Solid,
    ));
}

fn across(from: u32, to: u32) -> Background {
    linear_gradient(
        90.0,
        linear_color_stop(rgba(from), 0.0),
        linear_color_stop(rgba(to), 1.0),
    )
}

/// How far `at` is along `length` from `start`, from 0 to 1.
fn fraction(at: Pixels, start: Pixels, length: Pixels) -> f32 {
    ((at - start) / length).clamp(0.0, 1.0)
}

/// The window a spin box is in: the channels of a colour come before the size of a font.
fn spin_owner(id: usize) -> PopupKind {
    if id < CHANNELS.len() {
        PopupKind::ColorPicker
    } else {
        PopupKind::FontPicker
    }
}

/// The row a key moves a list to, from the chosen one.
fn stepped(key: &Keystroke, chosen: Option<usize>, rows: usize) -> Option<usize> {
    let last = rows.checked_sub(1)?;
    if key.modifiers.modified() {
        return None;
    }
    Some(match key.key.as_str() {
        "up" => chosen.map_or(0, |row| row.saturating_sub(1)),
        "down" => chosen.map_or(0, |row| (row + 1).min(last)),
        "home" => 0,
        "end" => last,
        _ => return None,
    })
}

impl ChatWindow {
    /// Opens "Pick Font" at the chat font.
    pub(super) fn open_font_dialog(&mut self, cx: &mut Context<Self>) {
        if !self.popup_open(PopupKind::FontPicker, cx) {
            let fonts = &self.appearance.fonts;
            let now = (fonts.family.to_string(), fonts.size, fonts.weight);
            self.dialogs.family.clone_from(&now.0);
            self.dialogs.points = now.1;
            self.dialogs.weight = now.2;
            self.dialogs.revert = Some(now);
            if let Some(index) = families()
                .iter()
                .position(|(name, _)| *name == self.dialogs.family)
            {
                // the chosen family at the foot of the list, as Qt leaves it
                let above = u16::try_from(index.saturating_sub(13)).unwrap_or(u16::MAX);
                let offset = point(px(0.0), px(-19.0 * f32::from(above)));
                self.dialogs.family_scroll.set_offset(offset);
            }
        }
        self.open_popup(PopupKind::FontPicker, cx);
    }

    /// Opens the colour picker at `saved`, a colour as the settings file has it.
    pub(super) fn open_color_dialog(
        &mut self,
        target: ColorTarget,
        saved: &str,
        cx: &mut Context<Self>,
    ) {
        self.dialogs.target = target;
        self.dialogs
            .set_rgba(parse_saved(saved).unwrap_or([0, 0, 0, 0xff]));
        self.open_popup(PopupKind::ColorPicker, cx);
    }

    /// The font dialog went away, by whatever means.
    pub(super) fn font_dialog_released(&mut self, cx: &mut Context<Self>) {
        if let Some((family, points, weight)) = self.dialogs.revert.take() {
            self.use_font(family, points, weight, cx);
        }
    }

    /// Closes the dialogs over the settings, keeping what they have put in use.
    pub(super) fn close_dialogs(&mut self, cx: &mut Context<Self>) {
        self.dialogs.revert = None;
        for kind in [
            PopupKind::FontPicker,
            PopupKind::ColorPicker,
            PopupKind::Highlight,
            PopupKind::Hotkey,
            PopupKind::FilterCreator,
            PopupKind::Login,
        ] {
            self.close_popup(kind, cx);
        }
    }

    fn use_font(&mut self, family: String, points: i32, weight: i32, cx: &mut Context<Self>) {
        let fonts = &self.appearance.fonts;
        let (same_family, same_size, same_weight) = (
            fonts.family.as_ref() == family,
            fonts.size == points,
            fonts.weight == weight,
        );
        if !same_family {
            self.set_display_option(FONT_FAMILY, family.into(), cx);
        }
        if !same_size {
            self.set_display_option(FONT_SIZE, points.into(), cx);
        }
        if !same_weight {
            self.set_display_option(FONT_WEIGHT, weight.into(), cx);
        }
        cx.notify();
    }

    fn apply_font(&mut self, cx: &mut Context<Self>) {
        let (family, points, weight) = (
            self.dialogs.family.clone(),
            self.dialogs.points,
            self.dialogs.weight,
        );
        self.use_font(family, points, weight, cx);
    }

    fn choose_family(&mut self, family: &str, cx: &mut Context<Self>) {
        family.clone_into(&mut self.dialogs.family);
        // as `FontWeightWidget::setFamily`: the weight closest to normal
        self.dialogs.weight = weights_of(family)
            .iter()
            .copied()
            .min_by_key(|weight| weight.abs_diff(400))
            .unwrap_or(400);
        cx.notify();
    }

    fn confirm_color(&mut self, cx: &mut Context<Self>) {
        let name = Value::from(saved_name(self.dialogs.color));
        match self.dialogs.target {
            ColorTarget::Line => self.put(LINE_COLOR, name, cx),
            ColorTarget::Highlight => self.set_highlight_color(name, cx),
        }
    }

    /// One of the dialogs' boxes changed, or only blinked.
    fn dialog_typed(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        if self.dialogs.search.typed(input, cx).is_some() {
            self.dialogs
                .family_scroll
                .set_offset(point(px(0.0), px(0.0)));
        } else if let Some(text) = self.dialogs.size.typed(input, cx) {
            match text.trim().parse() {
                Ok(points) if (1..=200).contains(&points) => self.dialogs.points = points,
                _ => return,
            }
        } else if let Some(text) = self.dialogs.hex.typed(input, cx) {
            let Some(color) = parse_typed(&text) else {
                return;
            };
            self.dialogs.set_rgba(color);
        } else {
            let mut color = self.dialogs.color;
            let channels = self.dialogs.channels.iter_mut().zip(&mut color);
            let mut changed = false;
            for (entry, part) in channels {
                if let Some(typed) = entry
                    .typed(input, cx)
                    .and_then(|text| text.trim().parse().ok())
                {
                    *part = typed;
                    changed = true;
                }
            }
            if !changed {
                return;
            }
            self.dialogs.set_rgba(color);
        }
        cx.notify();
    }

    /// Writes the chosen values into the boxes. A box that is being typed in is left alone,
    /// unless `force` says that the value was chosen elsewhere.
    pub(super) fn show_dialog_values(
        &mut self,
        kind: PopupKind,
        force: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialogs = &mut self.dialogs;
        let mut entries = Vec::new();
        match kind {
            PopupKind::FontPicker => {
                entries.push((&mut dialogs.size, dialogs.points.to_string()));
            }
            PopupKind::ColorPicker => {
                let [r, g, b, a] = dialogs.color;
                entries.push((&mut dialogs.hex, format!("#{r:02x}{g:02x}{b:02x}{a:02x}")));
                let parts = dialogs.color.map(|part| part.to_string());
                entries.extend(dialogs.channels.iter_mut().zip(parts));
            }
            _ => {}
        }
        for (entry, text) in entries {
            if force || !entry.input.read(cx).focus_handle.is_focused(window) {
                entry.show(text, window, cx);
            }
        }
    }

    pub(super) fn input_box(&self, input: &Entity<TextInput>, cx: &Context<Self>) -> Div {
        let handle = input.read(cx).focus_handle.clone();
        let ring = super::settings::ring(self.scaled(1.0), 0x53_a0_ed);
        self.input_frame(input.clone())
            .track_focus(&handle)
            .focus(move |style| style.shadow(ring.clone()))
    }

    /// An input box with a button that empties it once it holds text (`setClearButtonEnabled`).
    pub(super) fn clearable_box(
        &self,
        id: &'static str,
        input: &Entity<TextInput>,
        cx: &mut Context<Self>,
    ) -> Div {
        let filled = !input.read(cx).content.is_empty();
        let clear = filled.then(|| {
            let input = input.clone();
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(self.scaled(22.0))
                .cursor_default()
                .child(img("buttons/clearSearch.png").size(self.scaled(16.0)))
                .on_click(cx.listener(move |_, _: &ClickEvent, window, cx| {
                    input.update(cx, |input, cx| input.set_text("", window, cx));
                }))
        });
        self.input_box(input, cx).children(clear)
    }

    pub(super) fn input_frame(&self, contents: impl IntoElement) -> Div {
        self.sunken(RING).child(
            div()
                .flex_1()
                .min_w_0()
                .px(self.scaled(5.0))
                .child(contents),
        )
    }

    /// A box for a number with the arrows of a `QSpinBox`.
    fn spin_box(
        &self,
        id: usize,
        input: &Entity<TextInput>,
        (value, (min, max)): (i32, (i32, i32)),
        step: fn(&mut Self, usize, i32, &mut Context<Self>),
        cx: &Context<Self>,
    ) -> Div {
        let arrows = [(1, SCROLL_UP), (-1, SCROLL_DOWN)].map(|(by, glyph)| {
            let pixel = self.scaled(1.0);
            let enabled = if by > 0 { value < max } else { value > min };
            let color = if enabled { 0xc0_c0_c0 } else { 0x89_89_89 };
            let triangle = canvas(
                |_, _, _| (),
                move |bounds, (), window, _| {
                    paint_glyph(window, bounds.origin, pixel, &glyph, color);
                },
            )
            .w(pixel * 8.0)
            .h(pixel * 4.0);
            let half = div()
                .id((if by > 0 { "up" } else { "down" }, id))
                .flex()
                .flex_1()
                .justify_center();
            // the triangles lean to the middle of the button
            let half = if by > 0 {
                half.items_end().pb(self.scaled(3.0))
            } else {
                half.items_start().pt(self.scaled(3.0))
            };
            half.child(triangle)
                .when(enabled, |half| {
                    half.cursor_pointer()
                        .hover(|style| style.bg(rgb(0x66_66_66)))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    step(this, id, by, cx);
                    this.show_dialog_values(spin_owner(id), true, window, cx);
                    cx.notify();
                }))
        });
        let button = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.scaled(13.0))
            .h_full()
            .bg(face())
            .border_1()
            .border_color(bevel())
            .rounded_r(self.scaled(2.0))
            .children(arrows);
        self.input_box(input, cx)
            // the arrow keys step a `QSpinBox` too
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                let by = match event.keystroke.key.as_str() {
                    "up" if value < max => 1,
                    "down" if value > min => -1,
                    _ => return,
                };
                if event.keystroke.modifiers.modified() {
                    return;
                }
                step(this, id, by, cx);
                this.show_dialog_values(spin_owner(id), true, window, cx);
                cx.stop_propagation();
                cx.notify();
            }))
            .child(div().flex_none().w(self.scaled(1.0)).h_full().bg(rgb(RING)))
            .child(button)
    }

    fn dialog_row(&self, id: impl Into<gpui::ElementId>, chosen: bool) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .h(self.scaled(19.0))
            .px(self.scaled(3.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .cursor_pointer()
            .when(chosen, |row| row.bg(rgb(SELECTED)))
    }

    /// The body of "Pick Font".
    pub(super) fn font_dialog_body(&self, cx: &mut Context<Self>) -> Div {
        let dialogs = &self.dialogs;
        let query = dialogs.search.seen.to_lowercase();
        let names: Vec<&'static str> = families()
            .iter()
            .map(|(name, _)| name.as_str())
            .filter(|name| name.to_lowercase().contains(&query))
            .collect();
        let family_rows = families()
            .iter()
            .enumerate()
            .filter(|(_, (name, _))| name.to_lowercase().contains(&query))
            .map(|(index, (name, _))| {
                self.dialog_row(("family", index), *name == dialogs.family)
                    .child(SharedString::from(name.as_str()))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.choose_family(name, cx);
                    }))
            })
            .collect::<Vec<_>>();
        let sizes = SIZES.iter().map(|&points| {
            self.dialog_row(
                ("size", points.unsigned_abs() as usize),
                points == dialogs.points,
            )
            .child(points.to_string())
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.dialogs.points = points;
                this.show_dialog_values(PopupKind::FontPicker, true, window, cx);
                cx.notify();
            }))
        });
        let weights = weights_of(&dialogs.family).iter().map(|&weight| {
            self.dialog_row(
                ("weight", weight.unsigned_abs() as usize),
                weight == dialogs.weight,
            )
            .child(weight.to_string())
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.dialogs.weight = weight;
                cx.notify();
            }))
        });
        let list = |id: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .bg(rgb(0x2d_2d_2d))
        };
        let step: fn(&mut Self, usize, i32, &mut Context<Self>) = |this, _, by, _| {
            let (min, max) = SIZE_LIMITS;
            this.dialogs.points = (this.dialogs.points + by).clamp(min, max);
        };

        let families_column = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(self.scaled(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(self.scaled(6.0))
                    .child("Font")
                    .child(self.input_box(&dialogs.search.input, cx).flex_1().min_w_0()),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        self.tab_stop(list("font-families"))
                            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                                let chosen =
                                    names.iter().position(|name| *name == this.dialogs.family);
                                let Some(row) = stepped(&event.keystroke, chosen, names.len())
                                else {
                                    return;
                                };
                                this.choose_family(names[row], cx);
                                this.dialogs.family_scroll.scroll_to_item(row);
                                cx.stop_propagation();
                            }))
                            .flex_1()
                            .min_w_0()
                            .track_scroll(&dialogs.family_scroll)
                            .children(family_rows),
                    )
                    .child(self.scrollbar(&dialogs.family_scroll, &dialogs.family_drag, 19.0)),
            );
        let side_column = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.scaled(158.0))
            .gap(self.scaled(6.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child("Size")
                    .child(
                        self.spin_box(
                            CHANNELS.len(),
                            &dialogs.size.input,
                            (dialogs.points, SIZE_LIMITS),
                            step,
                            cx,
                        )
                        .w(self.scaled(74.0)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        self.tab_stop(list("font-sizes"))
                            .debug_selector(|| "font-sizes".to_owned())
                            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                                let chosen = SIZES.iter().position(|&s| s == this.dialogs.points);
                                let Some(row) = stepped(&event.keystroke, chosen, SIZES.len())
                                else {
                                    return;
                                };
                                this.dialogs.points = SIZES[row];
                                this.dialogs.size_scroll.scroll_to_item(row);
                                this.show_dialog_values(PopupKind::FontPicker, true, window, cx);
                                cx.stop_propagation();
                                cx.notify();
                            }))
                            .flex_1()
                            .min_w_0()
                            .track_scroll(&dialogs.size_scroll)
                            .children(sizes),
                    )
                    .child(self.scrollbar(&dialogs.size_scroll, &dialogs.size_drag, 19.0)),
            )
            .child("Weight")
            .child(
                self.tab_stop(list("font-weights"))
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        let weights = weights_of(&this.dialogs.family);
                        let chosen = weights.iter().position(|&w| w == this.dialogs.weight);
                        let Some(row) = stepped(&event.keystroke, chosen, weights.len()) else {
                            return;
                        };
                        this.dialogs.weight = weights[row];
                        cx.stop_propagation();
                        cx.notify();
                    }))
                    .flex_1()
                    .min_h_0()
                    .children(weights),
            );
        let preview = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(self.scaled(if cfg!(windows) { 61.0 } else { 62.0 }))
            .overflow_hidden()
            .bg(rgb(0x2d_2d_2d))
            .child(
                div()
                    .whitespace_nowrap()
                    .font_family(dialogs.family.clone())
                    .font_weight(FontWeight(dialogs.weight as f32))
                    .text_size(px(dialogs.points as f32 * PX_PER_POINT))
                    .line_height(px(dialogs.points as f32 * PX_PER_POINT * 1.35))
                    .child("The quick brown fox jumps over the lazy dog"),
            );
        let apply = self
            .settings_button("font-apply", "Apply", true)
            .when(cfg!(windows), |button| {
                button.min_w(self.scaled(80.0)).py(self.scaled(3.0))
            })
            .border_color(rgb(DEFAULT_EDGE))
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.apply_font(cx)));
        let accept = self
            .dialog_button("font-ok", "Ok", "buttons/dialog-ok.svg")
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.apply_font(cx);
                this.dialogs.revert = None;
                window.remove_window();
            }));
        let cancel = self
            .dialog_button("font-cancel", "Cancel", "buttons/dialog-cancel.svg")
            .on_click(|_, window, _| window.remove_window());

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(self.scaled(8.0))
            .p(self.scaled(10.0))
            .when(cfg!(windows), |body| {
                body.pt(self.scaled(11.0)).pb(self.scaled(12.0))
            })
            .bg(rgb(0x0016_1616))
            .text_color(rgb(0xff_ff_ff))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(self.scaled(8.0))
                    .child(families_column)
                    .child(side_column),
            )
            .child("Preview")
            .child(preview)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(self.scaled(8.0))
                    .when(cfg!(windows), |buttons| buttons.mt(self.scaled(-4.0)))
                    .child(apply)
                    .child(div().flex_1())
                    .child(accept)
                    .child(cancel),
            )
    }

    /// What the two pickers have chosen: the colour, the size and the weight.
    #[cfg(test)]
    pub(super) fn picked(&self) -> ([u8; 4], i32, i32) {
        (self.dialogs.color, self.dialogs.points, self.dialogs.weight)
    }

    /// The colours of the enabled highlights, without repeats.
    fn recent_colors(&self) -> Vec<[u8; 4]> {
        let mut colors = Vec::new();
        for row in self.rows(super::tables::HIGHLIGHTS) {
            let shown = serde_json::from_value::<SavedHighlight>(row.clone())
                .ok()
                .and_then(|saved| saved.shown_color());
            if let Some(color) = shown.map(|color| [color.r, color.g, color.b, color.a])
                && !colors.contains(&color)
            {
                colors.push(color);
            }
        }
        colors.truncate(15);
        colors
    }

    /// Five colour buttons to a row.
    fn color_grid(&self, id: &'static str, colors: &[[u8; 4]], cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .gap(self.scaled(6.0))
            .children(colors.iter().enumerate().map(|(index, &color)| {
                self.tab_stop(div().id((id, index)))
                    .debug_selector(move || format!("{id}-color-{index}"))
                    .w(self.scaled(40.0))
                    .h(self.scaled(30.0))
                    .cursor_pointer()
                    .child(color_face(color))
                    .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                        this.dialogs.set_rgba(color);
                        this.show_dialog_values(PopupKind::ColorPicker, true, window, cx);
                        cx.notify();
                    }))
            }))
    }

    /// The saturation and value square, or one of the sliders, which follows the mouse.
    fn color_area(&self, part: Part, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let dialogs = &self.dialogs;
        let (color, hsv, held) = (dialogs.color, dialogs.hsv, dialogs.held.clone());
        let chat = cx.entity();
        let radius = SLIDER / 2.0;
        let height = if part == Part::Shade { CANVAS } else { SLIDER };
        canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let [r, g, b, a] = color;
                let [hue, saturation, value] = hsv;
                // the sliders' marker stays inside their rounded ends
                let inset = if part == Part::Shade { 0.0 } else { radius };
                let start = bounds.left() + px(inset);
                let length = bounds.size.width - px(inset * 2.0);
                let middle = bounds.top() + bounds.size.height / 2.0;
                match part {
                    Part::Shade => {
                        let [fr, fg, fb] = from_hsv([hue, 1.0, 1.0]);
                        let full = u32::from_be_bytes([fr, fg, fb, 0xff]);
                        window.paint_quad(fill(bounds, across(0xffff_ffff, full)));
                        let shade = linear_gradient(
                            180.0,
                            linear_color_stop(rgba(0x0000_0000), 0.0),
                            linear_color_stop(rgba(0x0000_00ff), 1.0),
                        );
                        window.paint_quad(fill(bounds, shade));
                        let center = point(
                            start + length * saturation,
                            bounds.top() + bounds.size.height * (1.0 - value),
                        );
                        let edge = if value >= 0.5 {
                            0x0032_3232
                        } else {
                            0xc8_c8_c8
                        };
                        marker(window, center, 6.0, [r, g, b], edge);
                    }
                    Part::Hue => {
                        const STOPS: [u32; 7] = [
                            0xff00_00ff,
                            0xffff_00ff,
                            0x00ff_00ff,
                            0x00ff_ffff,
                            0x0000_ffff,
                            0xff00_ffff,
                            0xff00_00ff,
                        ];
                        let step = length / 6.0;
                        let mut from = start;
                        for pair in STOPS.windows(2) {
                            if let [low, high] = *pair {
                                let area = Bounds::new(
                                    point(from, bounds.top()),
                                    size(step, bounds.size.height),
                                );
                                window.paint_quad(fill(area, across(low, high)));
                            }
                            from += step;
                        }
                        for x in [bounds.left(), start + length] {
                            let cap = size(px(radius), bounds.size.height);
                            let area = Bounds::new(point(x, bounds.top()), cap);
                            fill_within(window, area, bounds, px(radius), rgb(0xff_00_00));
                        }
                        let center = point(start + length * (hue / 360.0), middle);
                        marker(window, center, radius, from_hsv([hue, 1.0, 1.0]), 0);
                    }
                    Part::Alpha => {
                        checkerboard(window, bounds, px(radius), px(radius));
                        let clear = u32::from_be_bytes([r, g, b, 0]);
                        let solid = u32::from_be_bytes([r, g, b, 0xff]);
                        let between = Bounds::new(
                            point(start, bounds.top()),
                            size(length, bounds.size.height),
                        );
                        window.paint_quad(fill(between, across(clear, solid)));
                        let cap = size(px(radius), bounds.size.height);
                        let end = Bounds::new(point(start + length, bounds.top()), cap);
                        fill_within(window, end, bounds, px(radius), rgba(solid));
                        let center = point(start + length * (f32::from(a) / 255.0), middle);
                        marker(window, center, radius, [r, g, b], 0);
                    }
                }

                let update = move |at: Point<Pixels>, window: &mut Window, cx: &mut gpui::App| {
                    chat.update(cx, |this, cx| {
                        let dialogs = &mut this.dialogs;
                        let x = fraction(at.x, start, length);
                        match part {
                            Part::Shade => {
                                let y = fraction(at.y, bounds.top(), bounds.size.height);
                                dialogs.set_hsv([dialogs.hsv[0], x, 1.0 - y]);
                            }
                            Part::Hue => {
                                let [_, saturation, value] = dialogs.hsv;
                                dialogs.set_hsv([x * 359.0, saturation, value]);
                            }
                            Part::Alpha => {
                                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                                let alpha = (x * 255.0).round() as u8;
                                dialogs.color[3] = alpha;
                            }
                        }
                        this.show_dialog_values(PopupKind::ColorPicker, true, window, cx);
                        cx.notify();
                    });
                };
                window.on_mouse_event({
                    let (held, update) = (held.clone(), update.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Left
                            && bounds.contains(&event.position)
                        {
                            held.set(Some(part));
                            update(event.position, window, cx);
                        }
                    }
                });
                window.on_mouse_event({
                    let held = held.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble || held.get() != Some(part) {
                            return;
                        }
                        if event.pressed_button == Some(MouseButton::Left) {
                            update(event.position, window, cx);
                        } else {
                            held.set(None);
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, _, _, _| held.set(None));
            },
        )
        .flex_none()
        .w(self.scaled(CANVAS))
        .h(self.scaled(height))
    }

    /// The body of the colour picker.
    pub(super) fn color_dialog_body(&self, cx: &mut Context<Self>) -> Div {
        let step: fn(&mut Self, usize, i32, &mut Context<Self>) = |this, channel, by, _| {
            let mut color = this.dialogs.color;
            if let Some(part) = color.get_mut(channel) {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let next = (i32::from(*part) + by).clamp(0, 255) as u8;
                *part = next;
            }
            this.dialogs.set_rgba(color);
        };
        let channels = CHANNELS
            .into_iter()
            .enumerate()
            .zip(&self.dialogs.channels)
            .map(|((index, name), entry)| {
                let part = self.dialogs.color.get(index).copied().unwrap_or(0);
                let range = (i32::from(part), (0, 255));
                div()
                    .flex()
                    .items_center()
                    .child(div().w(self.scaled(48.0)).child(name))
                    .child(
                        self.spin_box(index, &entry.input, range, step, cx)
                            .flex_1()
                            .min_w_0(),
                    )
            })
            .collect::<Vec<_>>();
        let presets = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.scaled(if cfg!(windows) { 224.0 } else { 226.0 }))
            .gap(self.scaled(6.0))
            .child("Recently used")
            .child(
                self.color_grid("recent", &self.recent_colors(), cx)
                    .when(cfg!(windows), |grid| grid.mt(self.scaled(2.0))),
            )
            .child(
                div()
                    .mt(self.scaled(if cfg!(windows) { 8.0 } else { 10.0 }))
                    .child("Default colors"),
            )
            .child(
                self.color_grid("default", &DEFAULT_COLORS.map(u32::to_be_bytes), cx)
                    .when(cfg!(windows), |grid| grid.mt(self.scaled(3.0))),
            )
            .child(div().flex_1())
            .child("Selected")
            .child(
                div()
                    .h(self.scaled(30.0))
                    .child(color_face(self.dialogs.color)),
            );
        let fields = div()
            .flex()
            .flex_col()
            .px(self.scaled(9.0))
            .pt(self.scaled(11.0))
            .gap(self.scaled(9.0))
            .children(channels)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(div().w(self.scaled(48.0)).child("Hex:"))
                    .child(
                        self.input_box(&self.dialogs.hex.input, cx)
                            .flex_1()
                            .min_w_0(),
                    ),
            );
        let controls = div()
            .flex()
            .flex_col()
            .flex_none()
            .w(self.scaled(CANVAS))
            // ColorInput's layout leaves a bottom margin below its last field.
            .when(cfg!(windows), |controls| controls.pb(self.scaled(10.0)))
            .gap(self.scaled(6.0))
            .child(self.color_area(Part::Shade, cx))
            .child(self.color_area(Part::Hue, cx))
            .child(self.color_area(Part::Alpha, cx))
            .child(fields);
        let accept = self
            .dialog_button("color-ok", "OK", "buttons/dialog-ok.svg")
            .border_color(rgb(DEFAULT_EDGE))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.confirm_color(cx);
                window.remove_window();
            }));
        let cancel = self
            .dialog_button("color-cancel", "Cancel", "buttons/dialog-cancel.svg")
            .on_click(|_, window, _| window.remove_window());

        div()
            .size_full()
            .flex()
            .flex_col()
            // QDialogButtonBox uses the outer layout margin; the picker content
            // has its own ten-pixel margin inside that layout.
            .px(self.scaled(if cfg!(windows) { 9.0 } else { 20.0 }))
            .pt(self.scaled(18.0))
            .pb(self.scaled(10.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .when(cfg!(windows), |body| {
                        body.pl(self.scaled(10.0)).pr(self.scaled(9.0))
                    })
                    .child(presets)
                    .child(controls),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(self.scaled(8.0))
                    .child(accept)
                    .child(cancel),
            )
    }
}

#[cfg(test)]
mod hex_tests {
    use super::parse_typed;

    /// `tests/src/ColorInput.cpp`.
    #[test]
    fn parses_short_hex() {
        assert_eq!(parse_typed("#2468"), Some([0x22, 0x44, 0x66, 0x88]));
        assert_eq!(parse_typed("#246"), Some([0x22, 0x44, 0x66, 0xff]));
        assert_eq!(parse_typed("#+46"), None);
    }
}

#[cfg(test)]
mod tests {
    use super::named_weights;

    #[test]
    fn a_variable_font_names_its_weights() {
        // one "wght" axis at byte 16 and two instances, at 300 and 700
        let mut table = vec![0, 1, 0, 0, 0, 16, 0, 2, 0, 1, 0, 20, 0, 2, 0, 8];
        table.extend(*b"wght");
        table.extend([0; 16]);
        for weight in [300_u16, 700] {
            table.extend([1, 0, 0, 0]);
            table.extend(weight.to_be_bytes());
            table.extend([0, 0]);
        }
        assert_eq!(named_weights(&table), [300, 700]);
        assert!(named_weights(&table[..10]).is_empty());
    }
}
