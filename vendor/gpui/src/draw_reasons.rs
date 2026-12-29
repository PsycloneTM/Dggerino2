//! What windows are drawn for, to find draws that aren't needed.
//!
//! Off until [`record_draw_reasons`] is called, and kept for the thread GPUI
//! runs on, across all of its windows.

use std::{
    cell::{Cell, RefCell},
    fmt,
    panic::Location,
};

/// What asked for a draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawReason {
    /// A name given with [`with_draw_reason`].
    Named(&'static str),
    /// The code that called `notify` or `refresh`.
    At(&'static Location<'static>),
}

impl fmt::Display for DrawReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => f.write_str(name),
            Self::At(at) => {
                let file = at.file().rsplit(['/', '\\']).next().unwrap_or_default();
                write!(f, "{file}:{}", at.line())
            }
        }
    }
}

#[derive(Default)]
struct Reasons {
    /// Since the last draw.
    waiting: Vec<DrawReason>,
    /// The draws so far, by all that asked for them.
    draws: Vec<(Vec<DrawReason>, u32)>,
}

thread_local! {
    static REASONS: RefCell<Option<Reasons>> = const { RefCell::new(None) };
    static NAME: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Starts to record why windows are drawn.
pub fn record_draw_reasons() {
    REASONS.with_borrow_mut(|reasons| {
        reasons.get_or_insert_default();
    });
}

/// The draws since the last call: what each was for, and how many there were. A
/// draw without a reason was asked for by the platform or by GPUI itself.
pub fn take_draw_reasons() -> Vec<(Vec<DrawReason>, u32)> {
    REASONS.with_borrow_mut(|reasons| {
        let reasons = reasons.as_mut();
        reasons.map_or_else(Vec::new, |reasons| std::mem::take(&mut reasons.draws))
    })
}

/// Names what `f` asks draws for.
pub fn with_draw_reason<R>(name: &'static str, f: impl FnOnce() -> R) -> R {
    let outer = NAME.replace(Some(name));
    let result = f();
    NAME.set(outer);
    result
}

/// `at` asked for a draw.
pub(crate) fn note(at: &'static Location<'static>) {
    REASONS.with_borrow_mut(|reasons| {
        let Some(reasons) = reasons else {
            return;
        };
        let reason = NAME.get().map_or(DrawReason::At(at), DrawReason::Named);
        if !reasons.waiting.contains(&reason) {
            reasons.waiting.push(reason);
        }
    });
}

/// A window is being drawn.
pub(crate) fn drawn() {
    REASONS.with_borrow_mut(|reasons| {
        let Some(reasons) = reasons else {
            return;
        };
        let why = std::mem::take(&mut reasons.waiting);
        match reasons.draws.iter_mut().find(|(known, _)| *known == why) {
            Some((_, count)) => *count += 1,
            None => reasons.draws.push((why, 1)),
        }
    });
}
