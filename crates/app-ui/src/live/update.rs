// SPDX-License-Identifier: MIT
//! The button that stands in the title bar while there is an update (`initUpdateButton`), and
//! what it asks (`UpdateDialog`).

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use app_core::{
    SettingsStore,
    version::{Build, build},
};
use gpui::prelude::*;
use gpui::{
    Bounds, ClickEvent, Context, Div, MouseButton, Pixels, Stateful, Window, div,
    linear_color_stop, linear_gradient, px, rgb,
};
use tokio::sync::oneshot;

use super::{ChatWindow, menus::MenuKind};
use crate::updates::{self, Offer};

/// `betaUpdates`
pub(super) const BETAS: &str = "/misc/beta";
/// `setScaleIndependentWidth` and `setScaleIndependentHeight`
pub(super) const SIZE: (f32, f32) = (250.0, 150.0);
/// How far left of the button the box starts.
const LEFT_OF_BUTTON: f32 = 100.0;
const TITLE: &str = "Dggerino Update";

/// The program to start once this one has saved everything and quit.
static RESTART: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Starts the new version after an update, as this one was started.
pub(super) fn restart() {
    if let Some(program) = RESTART.get()
        && let Err(error) = std::process::Command::new(program)
            .args(std::env::args_os().skip(1))
            .spawn()
    {
        tracing::error!(%error, "could not start the new version");
    }
}

#[derive(Debug, Clone)]
pub(super) enum UpdateState {
    Available(Offer),
    Downloading,
    /// What went wrong, and the page to get it from by hand.
    Failed(&'static str, String),
}

/// Runs `work` on a thread of its own, as the network needs one that the windows don't.
fn away<T: Send + 'static, F: Future<Output = T>>(
    work: impl FnOnce() -> F + Send + 'static,
) -> oneshot::Receiver<T> {
    let (done, answer) = oneshot::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        match runtime {
            Ok(runtime) => {
                // fails only once the window is gone
                let _ = done.send(runtime.block_on(work()));
            }
            Err(error) => tracing::warn!(%error, "could not start the updater"),
        }
    });
    answer
}

impl ChatWindow {
    /// `Misc` beside `Settings`, where C++ puts the installer.
    fn update_directory(&self) -> Option<PathBuf> {
        let root = self.settings_file.as_ref()?.parent()?.parent()?;
        Some(root.join("Misc"))
    }

    /// Looks for an update, and shows the button if there is one (`Updates::checkForUpdates`).
    /// `betas` is the setting if it was just changed, and may not be in the file yet.
    pub(super) fn check_for_updates(&mut self, betas: Option<bool>, cx: &mut Context<Self>) {
        // nothing is newer than a build made by hand
        if build() == Build::Local || matches!(self.update_state, Some(UpdateState::Downloading)) {
            return;
        }
        let settings = self.settings_file.clone();
        let directory = self.update_directory();
        let offer = away(async move || {
            let saved = || {
                let store = SettingsStore::load(&settings?).ok()?;
                store.value(BETAS)?.as_bool()
            };
            let offer = updates::check(betas.or_else(saved).unwrap_or(false)).await;
            // last, as the program that was replaced may take a moment to end
            let program = std::env::current_exe().ok();
            updates::delete_old_files(directory.as_deref(), program.as_deref());
            offer
        });
        cx.spawn(async move |this, cx| {
            if let Ok(offer) = offer.await {
                let _ = this.update(cx, |this: &mut Self, cx| {
                    this.update_state = offer.map(UpdateState::Available);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The button between the account's name and the settings, while there is something to tell.
    pub(super) fn update_button(
        &self,
        (width, height): (f32, f32),
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let state = self.update_state.as_ref()?;
        let hover = self.hover_fill();
        let icon = if matches!(state, UpdateState::Failed(..)) {
            "buttons/updateError-darkMode.svg"
        } else {
            self.themed_icon(
                "buttons/update-darkMode.svg",
                "buttons/update-lightMode.svg",
            )
        };
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let button = place.clone();
        Some(
            div()
                .id("update")
                .debug_selector(|| "update".to_owned())
                .relative()
                .occlude()
                .flex_none()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .w(self.scaled(width))
                .h(self.scaled(height))
                // the padding of a `SvgButton` is 6 on each side
                .child(crate::icons::sharp_svg(icon, self.scaled(width - 12.0)))
                .child(super::ripple::ripple(self.appearance.theme.is_light()))
                .child(
                    gpui::canvas(move |bounds, _, _| place.set(bounds), |_, (), _, _| ())
                        .absolute()
                        .inset_0(),
                )
                .hover(move |style| style.bg(hover))
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    let mut corner = button.get().bottom_left();
                    corner.x -= this.scaled(LEFT_OF_BUTTON);
                    this.open_menu(MenuKind::Update, corner, window, cx);
                })),
        )
    }

    /// What the box says, and its first button if it has one.
    fn update_text(&self) -> (String, Option<&'static str>) {
        match &self.update_state {
            None => (String::new(), None),
            Some(UpdateState::Downloading) => {
                let text = "Downloading updates.\n\nDggerino will restart automatically when the \
                            download is done.";
                (text.to_owned(), None)
            }
            Some(UpdateState::Failed(reason, _)) => {
                // there is no room for the rest
                let reason = reason.split("\n\n").next().unwrap_or(reason);
                let text = format!("{reason}\n\nDo you want to open the download page?");
                (text, Some("Yes"))
            }
            Some(UpdateState::Available(offer)) => {
                let (what, yes) = if offer.way(self.update_directory()).is_some() {
                    ("download and install it?", "Install")
                } else {
                    ("head to GitHub to download the new update?", "Yes")
                };
                let version = &offer.version;
                let text = format!("An update ({version}) is available.\n\nDo you want to {what}");
                (text, Some(yes))
            }
        }
    }

    /// The box below the button (`UpdateDialog`).
    pub(super) fn update_panel(
        &self,
        (left, top): (Pixels, Pixels),
        cx: &mut Context<Self>,
    ) -> Div {
        let (text, yes) = self.update_text();
        let first = yes.map(|yes| {
            self.box_button("update-yes", yes, true)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.act_from_account_menu(cx, |this, window, cx| {
                        this.menu = None;
                        this.take_update(window, cx);
                        cx.notify();
                    });
                }))
        });
        let dismiss = self
            .box_button("update-dismiss", "Dismiss", false)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.act_from_account_menu(cx, |this, _, cx| {
                    this.menu = None;
                    // the button goes until the next start
                    if !matches!(this.update_state, Some(UpdateState::Downloading)) {
                        this.update_state = None;
                    }
                    cx.notify();
                });
            }));
        div()
            .absolute()
            .left(left)
            .top(top)
            .w(self.scaled(SIZE.0))
            .h(self.scaled(SIZE.1))
            .flex()
            .flex_col()
            .bg(self.color("window.background"))
            .border_1()
            .border_color(rgb(0x99_99_99))
            // the border is inside the margin of 11
            .p(self.scaled(11.0) - px(1.0))
            .text_color(self.color("window.text"))
            .font_family(crate::fonts::DEFAULT_FAMILY)
            .text_size(self.scaled(12.0))
            .line_height(self.scaled(16.0))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(self.scaled(8.0))
                    .mb(self.scaled(6.0))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .gap(self.scaled(6.0))
                    .children(first)
                    .child(dismiss),
            )
    }

    /// A Fusion button of 80 by 24. `chosen` is whether it is lit as the one Enter takes.
    fn box_button(&self, id: &'static str, label: &'static str, chosen: bool) -> Stateful<Div> {
        // as measured on the C++ box
        let (outer, inner, top, bottom) = if chosen {
            (0x53_a0_ed, 0x72_77_7c, 0x67_6c_73, 0x57_5c_62)
        } else {
            (0x0c_0c_0c, 0x6d_6d_6d, 0x61_61_61, 0x52_52_52)
        };
        div()
            .id(id)
            .debug_selector(move || id.to_owned())
            .w(self.scaled(80.0))
            .h(self.scaled(24.0))
            .border_1()
            .border_color(rgb(outer))
            .rounded(self.scaled(2.0))
            .child(
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(rgb(inner))
                    .rounded(self.scaled(1.0))
                    .bg(linear_gradient(
                        180.0,
                        linear_color_stop(rgb(top), 0.0),
                        linear_color_stop(rgb(bottom), 1.0),
                    ))
                    .text_color(gpui::white())
                    .child(label),
            )
    }

    /// The first button: installs the update, or opens the page to get it from.
    fn take_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.update_state.clone() {
            Some(UpdateState::Available(offer)) => match offer.way(self.update_directory()) {
                Some(way) => {
                    self.install_update(way, offer.page, cx);
                    let text = "Dggerino is downloading the update in the background and will \
                                restart once it is finished.";
                    self.tell(TITLE, text, window, cx);
                }
                None => cx.open_url(&offer.page),
            },
            Some(UpdateState::Failed(_, page)) => cx.open_url(&page),
            _ => {}
        }
    }

    fn install_update(&mut self, way: updates::Way, page: String, cx: &mut Context<Self>) {
        self.update_state = Some(UpdateState::Downloading);
        let done = away(async move || updates::install(&way).await);
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update(cx, |this: &mut Self, cx| match result {
                Ok(next) => {
                    if let Some(program) = next {
                        // fails only if an update was installed already
                        let _ = RESTART.set(program);
                    }
                    cx.quit();
                }
                Err(reason) => {
                    this.update_state = Some(UpdateState::Failed(reason, page));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
