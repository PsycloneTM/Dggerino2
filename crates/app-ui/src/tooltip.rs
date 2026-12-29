// SPDX-License-Identifier: MIT
//! The tooltip of emotes and badges (`TooltipWidget`). On Windows it is a window of its own
//! that follows the pointer beyond the edge of the chat and takes no clicks. There is one for
//! the application, as there is one pointer; it is hidden when unused, as opening a window
//! takes longer than a hover should. Elsewhere, and if the window can't be opened, the chat
//! draws the same box itself.

use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use chat_images::Bitmap;
use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, EntityId, Font, Global, LineFragment, Pixels, Point,
    ShapedLine, Size, TextAlign, TextRun, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, canvas, fill, point, px, rgb, rgba, size,
};

use crate::images::RenderCache;

const OWN_WINDOW: bool = cfg!(all(windows, not(test)));

/// How far the box is from the pointer, to the right and down.
const DISTANCE: f32 = 16.0;
const MARGIN_X: f32 = 10.0;
const MARGIN_Y: f32 = 5.0;
/// Between entries, and between the columns of the grid.
const ENTRY_GAP: f32 = 10.0;
const COLUMN_GAP: f32 = 8.0;
/// Between a picture and its text.
const TEXT_GAP: f32 = 6.0;
const COLUMNS: usize = 3;

/// A picture with its text below it.
#[derive(Clone, Default)]
pub(crate) struct Entry {
    /// The frame to show and the room for it, in pixels of the screen.
    pub(crate) picture: Option<(Arc<Bitmap>, Size<f32>)>,
    pub(crate) lines: Vec<Line>,
    /// The lines start at the left, instead of being in the middle.
    pub(crate) left: bool,
    /// Long lines are broken (`setWordWrap`).
    pub(crate) wraps: bool,
}

impl Entry {
    pub(crate) fn new(picture: Option<(Arc<Bitmap>, Size<f32>)>, lines: Vec<String>) -> Self {
        Self {
            picture,
            lines: lines.into_iter().map(Line::from).collect(),
            ..Self::default()
        }
    }
}

/// A line of text, parts of which may be bold.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) text: String,
    pub(crate) bold: Vec<Range<usize>>,
}

impl From<String> for Line {
    fn from(text: String) -> Self {
        Self {
            text,
            bold: Vec::new(),
        }
    }
}

impl Line {
    fn part(&self, range: Range<usize>) -> Self {
        let bold = self.bold.iter().filter_map(|bold| {
            let (start, end) = (bold.start.max(range.start), bold.end.min(range.end));
            (start < end).then(|| start - range.start..end - range.start)
        });
        Self {
            bold: bold.collect(),
            text: self.text[range].to_owned(),
        }
    }

    fn runs(&self, font: &Font) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let mut at = 0;
        let mut push = |to: usize, font: Font| {
            if to > at {
                runs.push(TextRun {
                    len: to - at,
                    font,
                    color: rgb(0xff_ff_ff).into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                });
                at = to;
            }
        };
        for bold in &self.bold {
            push(bold.start, font.clone());
            push(bold.end, font.clone().bold());
        }
        push(self.text.len(), font.clone());
        runs
    }
}

/// What the tooltip shows.
#[derive(Clone)]
pub(crate) struct Tip {
    pub(crate) entries: Vec<Entry>,
    pub(crate) font: Font,
    pub(crate) font_size: f32,
}

/// Where each entry goes, by the layouts of `TooltipWidget`: below each other, or with more
/// than two in a grid under the first. Returns the size of the box with its margins.
fn arrange(sizes: &[Size<f32>]) -> (Size<f32>, Vec<Point<f32>>) {
    let mut places = Vec::with_capacity(sizes.len());
    let Some((first, rest)) = sizes.split_first() else {
        return (size(0.0, 0.0), places);
    };
    let (inner, high) = if sizes.len() > 2 {
        let mut columns = [0.0_f32; COLUMNS];
        for (index, each) in rest.iter().enumerate() {
            let column = &mut columns[index % COLUMNS];
            *column = column.max(each.width);
        }
        let used = rest.len().min(COLUMNS);
        let gaps = COLUMN_GAP * (used - 1) as f32;
        let missing = first.width - columns.iter().sum::<f32>() - gaps;
        for column in &mut columns[..used] {
            *column += missing.max(0.0) / used as f32;
        }
        let inner = columns.iter().sum::<f32>() + gaps;
        places.push(point((inner - first.width) / 2.0, 0.0));
        let mut y = first.height;
        for row in rest.chunks(COLUMNS) {
            y += ENTRY_GAP;
            let high = row.iter().fold(0.0_f32, |high, each| high.max(each.height));
            let mut x = 0.0;
            for (each, column) in row.iter().zip(columns) {
                places.push(point(
                    x + (column - each.width) / 2.0,
                    y + high - each.height,
                ));
                x += column + COLUMN_GAP;
            }
            y += high;
        }
        (inner, y)
    } else {
        let inner = sizes
            .iter()
            .fold(0.0_f32, |wide, each| wide.max(each.width));
        let mut y = 0.0;
        for each in sizes {
            places.push(point((inner - each.width) / 2.0, y));
            y += each.height + ENTRY_GAP;
        }
        (inner, y - ENTRY_GAP)
    };
    for place in &mut places {
        *place = point(place.x + MARGIN_X, place.y + MARGIN_Y);
    }
    (size(inner + MARGIN_X * 2.0, high + MARGIN_Y * 2.0), places)
}

/// The largest size of this shape that fits into `room` (`Qt::KeepAspectRatio`).
pub(crate) fn fitted(width: f32, height: f32, room: Size<f32>) -> Size<f32> {
    if width <= 0.0 || height <= 0.0 {
        return size(0.0, 0.0);
    }
    let factor = (room.width / width).min(room.height / height);
    size(width * factor, height * factor)
}

/// The corner of a box of `size` for a pointer at `pointer`, kept inside `area`
/// (`applyBounds`): in the corner at the bottom right it goes above the pointer.
pub(crate) fn beside(
    pointer: Point<f32>,
    size: Size<f32>,
    area: Bounds<f32>,
    distance: f32,
) -> Point<f32> {
    let (right, bottom) = (
        area.origin.x + area.size.width,
        area.origin.y + area.size.height,
    );
    let mut x = (pointer.x + distance).max(area.origin.x);
    let mut y = (pointer.y + distance).max(area.origin.y);
    let stick_right = x + size.width > right;
    let stick_bottom = y + size.height > bottom;
    if stick_right {
        x = right - size.width;
    }
    if stick_bottom {
        y = bottom - size.height;
    }
    if stick_right && stick_bottom {
        y = pointer.y - size.height - distance;
    }
    point(x, y)
}

impl Tip {
    /// The lines broken as a `QLabel` breaks them: after about 80 letters, or sooner if the text
    /// is short.
    fn wrapped(&self, lines: &[Line], window: &Window) -> Vec<Line> {
        let system = window.text_system();
        let width = |line: &Line| {
            let runs = line.runs(&self.font);
            let shaped =
                system.shape_line(line.text.clone().into(), px(self.font_size), &runs, None);
            f32::from(shaped.width())
        };
        let mut wrapper = system.line_wrapper(self.font.clone(), px(self.font_size));
        let mut broken = |limit: f32| {
            let mut broken = Vec::new();
            for line in lines {
                let fragments = [LineFragment::text(&line.text)];
                let breaks = wrapper.wrap_line(&fragments, px(limit), Default::default());
                let mut start = 0;
                let ends = breaks.map(|end| end.ix).chain([line.text.len()]);
                for end in ends.collect::<Vec<_>>() {
                    broken.push(line.part(start..end));
                    start = end;
                }
            }
            let widest = broken.iter().map(width).fold(0.0, f32::max);
            (broken, widest)
        };
        let full = 80.0 * width(&"x".to_owned().into());
        let (mut shown, mut widest) = broken(full);
        for (lines, part) in [(4, 2.0), (2, 4.0)] {
            if shown.len() < lines && widest > full / part {
                (shown, widest) = broken(full / part);
            }
        }
        shown
    }

    fn shape(&self, window: &Window) -> Vec<(Size<f32>, Vec<ShapedLine>)> {
        let scale = window.scale_factor();
        self.entries
            .iter()
            .map(|entry| {
                let lines = if entry.wraps {
                    self.wrapped(&entry.lines, window)
                } else {
                    entry.lines.clone()
                };
                let lines: Vec<_> = lines
                    .into_iter()
                    .map(|line| {
                        let runs = line.runs(&self.font);
                        window.text_system().shape_line(
                            line.text.into(),
                            px(self.font_size),
                            &runs,
                            None,
                        )
                    })
                    .collect();
                let mut wide = 0.0_f32;
                let mut high = 0.0;
                for line in &lines {
                    wide = wide.max(f32::from(line.width()));
                    high += line_height(line);
                }
                if let Some((_, room)) = &entry.picture {
                    wide = wide.max(room.width / scale);
                    high += room.height / scale;
                    if !lines.is_empty() {
                        high += TEXT_GAP;
                    }
                }
                (size(wide, high), lines)
            })
            .collect()
    }

    /// The size of the whole box.
    pub(crate) fn size(&self, window: &Window) -> Size<f32> {
        let sizes: Vec<_> = self.shape(window).iter().map(|(size, _)| *size).collect();
        let (whole, _) = arrange(&sizes);
        size(whole.width.ceil(), whole.height.ceil())
    }

    pub(crate) fn paint(
        &self,
        origin: Point<Pixels>,
        rendered: &mut RenderCache,
        window: &mut Window,
        cx: &mut App,
    ) {
        let scale = window.scale_factor();
        let shaped = self.shape(window);
        let sizes: Vec<_> = shaped.iter().map(|(size, _)| *size).collect();
        let (whole, places) = arrange(&sizes);
        let area = Bounds::new(
            origin,
            size(px(whole.width.ceil()), px(whole.height.ceil())),
        );
        window.paint_quad(fill(area, rgba(0x00_00_00_cc)));
        for ((entry, (each, lines)), place) in self.entries.iter().zip(shaped).zip(places) {
            let left = origin.x + px(place.x);
            let mut top = origin.y + px(place.y);
            if let Some((bitmap, room)) = &entry.picture {
                let shown = fitted(bitmap.width() as f32, bitmap.height() as f32, *room);
                let at = point(
                    left + px((each.width - shown.width / scale) / 2.0),
                    top + px((room.height - shown.height) / scale / 2.0),
                );
                let area = Bounds::new(at, size(px(shown.width / scale), px(shown.height / scale)));
                if let Some(data) = rendered.get(bitmap.clone())
                    && let Err(error) =
                        window.paint_image(area, area, Default::default(), data, 0, false)
                {
                    tracing::warn!(%error, "could not paint an image");
                }
                top += px(room.height / scale + TEXT_GAP);
            }
            for line in lines {
                let high = px(line_height(&line));
                let space = px(each.width) - line.width();
                let at = point(left + space * if entry.left { 0.0 } else { 0.5 }, top);
                if let Err(error) = line.paint(at, high, TextAlign::Left, None, window, cx) {
                    tracing::warn!(%error, "could not paint text");
                }
                top += high;
            }
        }
    }
}

fn line_height(line: &ShapedLine) -> f32 {
    f32::from(line.ascent + line.descent).ceil()
}

struct TipWindow {
    tip: Rc<Tip>,
    rendered: RenderCache,
}

impl Render for TipWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                this.update(cx, |this, cx| {
                    let tip = this.tip.clone();
                    tip.paint(bounds.origin, &mut this.rendered, window, cx);
                    this.rendered.sweep(window);
                });
            },
        )
        .size_full()
    }
}

/// What is shown, and for which view.
struct Shown {
    view: EntityId,
    window: AnyWindowHandle,
    tip: Rc<Tip>,
    /// In pixels of the screen.
    size: Size<f32>,
    scale: f32,
    /// The view was painted since its window was last drawn anew.
    painted: bool,
}

#[derive(Default)]
struct Tooltip {
    shown: Option<Shown>,
    window: Option<(WindowHandle<TipWindow>, isize)>,
    opening: bool,
    failed: bool,
    /// The window will be moved, shown or hidden soon.
    placing: bool,
}

impl Global for Tooltip {}

/// Whether the tooltip is a window; if not, the view has to paint it.
pub(crate) fn own_window(cx: &mut App) -> bool {
    OWN_WINDOW && !cx.default_global::<Tooltip>().failed
}

/// Shows `tip` for `view` beside the pointer, or changes what is shown.
pub(crate) fn show(view: EntityId, tip: Tip, window: &Window, cx: &mut App) {
    let scale = window.scale_factor();
    let logical = tip.size(window);
    let tip = Rc::new(tip);
    let state = cx.default_global::<Tooltip>();
    state.shown = Some(Shown {
        view,
        window: window.window_handle(),
        tip: tip.clone(),
        size: size(logical.width * scale, logical.height * scale),
        scale,
        painted: true,
    });
    if let Some((handle, _)) = state.window {
        cx.defer(move |cx| {
            let updated = handle.update(cx, |this, _, cx| {
                this.tip = tip;
                cx.notify();
            });
            if updated.is_err() {
                cx.default_global::<Tooltip>().window = None;
            }
        });
        place(cx);
    } else if !state.opening {
        state.opening = true;
        cx.defer(open);
    }
}

/// Hides the tooltip if it is that of `view`.
pub(crate) fn hide(view: EntityId, cx: &mut App) {
    hide_if(cx, |shown| shown.view == view);
}

fn hide_if(cx: &mut App, wanted: impl Fn(&Shown) -> bool) {
    let state = cx.default_global::<Tooltip>();
    if state.shown.as_ref().is_some_and(wanted) {
        state.shown = None;
        place(cx);
    }
}

/// Moves the tooltip to the pointer.
pub(crate) fn follow(view: EntityId, cx: &mut App) {
    let state = cx.default_global::<Tooltip>();
    if state.shown.as_ref().is_some_and(|shown| shown.view == view) {
        place(cx);
    }
}

/// For a window that is drawn anew: hides the tooltip unless its view is still there, as after
/// changing to another tab with the keyboard.
pub(crate) fn window_drawn(window: &Window, cx: &mut App) {
    let handle = window.window_handle();
    let state = cx.default_global::<Tooltip>();
    let Some(shown) = state.shown.as_mut().filter(|shown| shown.window == handle) else {
        return;
    };
    shown.painted = false;
    window.on_next_frame(move |_, cx| {
        hide_if(cx, |shown| shown.window == handle && !shown.painted);
    });
}

fn open(cx: &mut App) {
    let state = cx.default_global::<Tooltip>();
    let Some(shown) = &state.shown else {
        state.opening = false;
        return;
    };
    let tip = shown.tip.clone();
    // Hidden at first: it is shown once it is in place.
    let options = WindowOptions {
        titlebar: None,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.0), px(0.0)),
            size(
                px(shown.size.width / shown.scale),
                px(shown.size.height / shown.scale),
            ),
        ))),
        kind: WindowKind::PopUp,
        focus: false,
        show: false,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("com.chatterino.chatterino".to_owned()),
        ..Default::default()
    };
    let (found, native) = tokio::sync::oneshot::channel();
    let opened = cx.open_window(options, move |window, cx| {
        // the receiver waits below
        let _ = found.send(crate::owned::native_handle(window));
        cx.new(|_| TipWindow {
            tip,
            rendered: RenderCache::default(),
        })
    });
    cx.on_window_closed(|cx, id| hide_if(cx, |shown| shown.window.window_id() == id))
        .detach();
    cx.spawn(async move |cx| {
        let handle = match opened.await {
            Ok(handle) => Some(handle),
            Err(error) => {
                tracing::error!(%error, "could not open a window for tooltips");
                None
            }
        };
        let native = native.await.ok().flatten();
        if let Some(native) = native {
            crate::owned::as_menu(native);
            crate::owned::let_clicks_through(native);
        }
        cx.update(|cx| {
            let state = cx.default_global::<Tooltip>();
            state.opening = false;
            match (handle, native) {
                (Some(handle), Some(native)) => {
                    state.window = Some((handle, native));
                    // it may have changed since
                    if let Some(tip) = state.shown.as_ref().map(|shown| shown.tip.clone()) {
                        // fails only if the window is gone already
                        let _ = handle.update(cx, |this, _, cx| {
                            this.tip = tip;
                            cx.notify();
                        });
                    }
                    place(cx);
                }
                // the views paint it from now on
                _ => state.failed = true,
            }
        });
    })
    .detach();
}

/// Brings the window in step with the state. Later: the calls send messages to the window,
/// which GPUI can't take during an update.
fn place(cx: &mut App) {
    let state = cx.default_global::<Tooltip>();
    if state.placing || state.window.is_none() {
        return;
    }
    state.placing = true;
    cx.spawn(async move |cx| {
        let wanted = cx.update(|cx| {
            let state = cx.default_global::<Tooltip>();
            state.placing = false;
            let shown = state.shown.as_ref().map(|shown| (shown.size, shown.scale));
            state.window.map(|(_, native)| (native, shown))
        });
        match wanted {
            Some((native, Some((size, scale)))) => {
                crate::owned::show_at_pointer(native, size, DISTANCE * scale);
            }
            Some((native, None)) => crate::owned::hide(native),
            None => {}
        }
    })
    .detach();
}

/// Where a view that paints `tip` itself puts it.
pub(crate) fn corner_in(
    tip: &Tip,
    pointer: Point<Pixels>,
    area: Bounds<Pixels>,
    window: &Window,
) -> Point<Pixels> {
    let at = beside(
        pointer.map(f32::from),
        tip.size(window),
        area.map(f32::from),
        DISTANCE,
    );
    // the start of the text stays in sight in a small view
    point(px(at.x).max(area.left()), px(at.y).max(area.top()))
}

#[cfg(test)]
mod tests {
    use super::{arrange, beside, fitted};
    use gpui::{Bounds, point, size};

    #[test]
    fn it_follows_the_pointer_and_stays_on_the_screen() {
        let screen = Bounds::new(point(0.0, 0.0), size(1000.0, 800.0));
        let tip = size(100.0, 50.0);
        let at = |x, y| beside(point(x, y), tip, screen, 16.0);
        assert_eq!(at(10.0, 20.0), point(26.0, 36.0));
        assert_eq!(at(950.0, 20.0), point(900.0, 36.0));
        assert_eq!(at(10.0, 790.0), point(26.0, 750.0));
        // in the corner it would cover the pointer, so it goes above
        assert_eq!(at(950.0, 790.0), point(900.0, 724.0));
    }

    #[test]
    fn up_to_two_entries_are_below_each_other() {
        let (whole, places) = arrange(&[size(100.0, 40.0), size(60.0, 20.0)]);
        assert_eq!(whole, size(120.0, 80.0));
        assert_eq!(places, [point(10.0, 5.0), point(30.0, 55.0)]);
    }

    #[test]
    fn more_entries_make_a_grid_under_the_first() {
        let small = size(20.0, 20.0);
        let (whole, places) = arrange(&[size(100.0, 40.0), small, size(20.0, 30.0), small, small]);
        assert_eq!(whole, size(120.0, 120.0));
        assert_eq!(places[0], point(10.0, 5.0));
        // in line at the bottom of their row
        assert_eq!(places[1].y, 65.0);
        assert_eq!(places[2].y, 55.0);
        assert_eq!(places[4].y, 95.0);
    }

    #[test]
    fn pictures_keep_their_shape() {
        assert_eq!(fitted(50.0, 100.0, size(80.0, 80.0)), size(40.0, 80.0));
    }
}
