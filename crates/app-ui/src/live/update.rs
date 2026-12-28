// SPDX-License-Identifier: MIT
//! The button that stands in the title bar while there is an update (`initUpdateButton`), and
//! what it asks (`UpdateDialog`).

use std::path::PathBuf;

use app_core::{
    SettingsStore,
    version::{Build, build},
};
use gpui::prelude::*;
use gpui::{ClickEvent, Context, Div, Stateful, Window};
use tokio::sync::oneshot;

use super::ChatWindow;
use crate::updates::{self, Offer};

/// `betaUpdates`
pub(super) const BETAS: &str = "/misc/beta";
const TITLE: &str = "Dggerino Update";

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
            if let Some(directory) = directory {
                updates::delete_old_files(&directory);
            }
            let saved = || {
                let store = SettingsStore::load(&settings?).ok()?;
                store.value(BETAS)?.as_bool()
            };
            updates::check(betas.or_else(saved).unwrap_or(false)).await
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
    pub(super) fn update_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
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
        Some(
            div_button(self.scaled(3.0))
                .debug_selector(|| "update".to_owned())
                .child(crate::icons::sharp_svg(icon, self.scaled(24.0)))
                .child(super::ripple::ripple(self.appearance.theme.is_light()))
                .hover(move |style| style.bg(hover))
                .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                    this.menu = None;
                    this.ask_update(window, cx);
                })),
        )
    }

    fn ask_update(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (question, yes, page, installer) = match self.update_state.clone() {
            None => return,
            Some(UpdateState::Downloading) => {
                let text = "Downloading updates.\n\nDggerino will restart automatically when the \
                            download is done.";
                self.tell(TITLE, text, window, cx);
                return;
            }
            Some(UpdateState::Failed(reason, page)) => {
                let question = format!("{reason}\n\nDo you want to open the download page?");
                (question, "Yes", page, None)
            }
            Some(UpdateState::Available(offer)) => {
                let installer = offer.installer.filter(|_| updates::is_installed());
                let (what, yes) = if installer.is_some() {
                    ("download and install it?", "Install")
                } else {
                    ("head to GitHub to download the new update?", "Yes")
                };
                let question = format!(
                    "An update ({}) is available.\n\nDo you want to {what}",
                    offer.version
                );
                (question, yes, offer.page, installer)
            }
        };
        let answer = self.ask(TITLE, &question, [yes, "Dismiss"], window, cx);
        cx.spawn(async move |this, cx| {
            let Ok(chosen) = answer.await else {
                return;
            };
            let _ = this.update(cx, |this: &mut Self, cx| {
                match (chosen, installer, this.update_directory()) {
                    (0, Some(installer), Some(directory)) => {
                        this.install_update(installer, directory, page, cx);
                    }
                    (0, ..) => cx.open_url(&page),
                    // the button goes until the next start
                    _ => this.update_state = None,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn install_update(
        &mut self,
        installer: updates::Installer,
        directory: PathBuf,
        page: String,
        cx: &mut Context<Self>,
    ) {
        self.update_state = Some(UpdateState::Downloading);
        let done = away(async move || updates::install(&installer, &directory).await);
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update(cx, |this: &mut Self, cx| match result {
                // the installer waits for the program's file
                Ok(()) => cx.quit(),
                Err(reason) => {
                    this.update_state = Some(UpdateState::Failed(reason, page));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn div_button(padding: gpui::Pixels) -> Stateful<Div> {
    gpui::div()
        .id("update")
        .relative()
        .occlude()
        .flex_none()
        .cursor_pointer()
        .p(padding)
}
