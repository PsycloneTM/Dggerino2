// SPDX-License-Identifier: MIT
//! "Add new account": the Dgg tab of `LoginDialog.cpp` (`DggLoginPage.cpp`), in a window of its
//! own. The other tabs come with their sites (WP-403, WP-501).

use dgg::{DggAccountData, is_plausible_login_key};
use gpui::prelude::*;
use gpui::{
    ClickEvent, Context, Div, Entity, Window, div, linear_color_stop, linear_gradient, rgb,
};

use super::{ChatWindow, Command, popup::PopupKind, settings_input_style};
use crate::input::{self, TextInput};

const IMPLAUSIBLE: &str = "That doesn't look like a login key. Copy the whole key from the \
                           developer page, without spaces.";
const INTERRUPTED: &str = "The check was interrupted. Press Add user to try again.";
/// The colour of a failure.
const ERROR: u32 = 0xd9_53_4f;
/// `QPalette::Link` on the tab.
const LINK: u32 = 0x2a_82_da;

/// The line below the button.
enum Status {
    Checking,
    Failed(String),
}

/// The state of the window.
pub(super) struct Login {
    key: Entity<TextInput>,
    status: Option<Status>,
    /// Counts the checks, so that only the answer to the running one is taken.
    attempt: u64,
}

impl Login {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let key = input::new("", "Login key", "Login key", settings_input_style(), cx);
        key.update(cx, |key, _| key.set_masked());
        // the button depends on the text
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        Self {
            key,
            status: None,
            attempt: 0,
        }
    }

    pub(super) fn key_input(&self) -> Entity<TextInput> {
        self.key.clone()
    }

    fn checking(&self) -> bool {
        matches!(self.status, Some(Status::Checking))
    }

    /// Forgets the running check: its answer comes too late.
    pub(super) fn forget(&mut self) {
        self.attempt += 1;
        self.status = None;
    }

    /// The connection that would have brought the answer is gone.
    pub(super) fn interrupted(&mut self) {
        if self.checking() {
            self.forget();
            self.status = Some(Status::Failed(INTERRUPTED.to_owned()));
        }
    }
}

impl ChatWindow {
    /// Checks the typed key with the site (`DggLoginPage::verify`).
    pub(super) fn verify_login(&mut self, cx: &mut Context<Self>) {
        if self.login.checking() {
            return;
        }
        let key = self.login.key.read(cx).content.trim().to_owned();
        if key.is_empty() {
            return;
        }
        if is_plausible_login_key(&key) {
            self.login.attempt += 1;
            let attempt = self.login.attempt;
            let sent = self.typed.send(Command::Login { key, attempt });
            self.login.status = Some(if sent.is_ok() {
                Status::Checking
            } else {
                Status::Failed(INTERRUPTED.to_owned())
            });
        } else {
            self.login.status = Some(Status::Failed(IMPLAUSIBLE.to_owned()));
        }
        cx.notify();
    }

    /// What the site said about the key of `attempt` (`DggLoginPage::finish`).
    pub(super) fn login_answered(
        &mut self,
        attempt: u64,
        answer: Result<DggAccountData, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if attempt != self.login.attempt || !self.login.checking() {
            return;
        }
        match answer {
            Ok(data) => {
                self.login.forget();
                self.close_popup(PopupKind::Login, cx);
                self.logged_in(&data, window, cx);
            }
            Err(error) => self.login.status = Some(Status::Failed(error)),
        }
        cx.notify();
    }

    pub(super) fn login_body(&self, cx: &mut Context<Self>) -> Div {
        let login = &self.login;
        let enabled = !login.checking() && !login.key.read(cx).content.trim().is_empty();
        let link = div()
            .id("developer-page")
            .text_color(rgb(LINK))
            .underline()
            .cursor_pointer()
            .child("destiny.gg/profile/developer")
            .on_click(|_, _, cx| cx.open_url(dgg::site::site_url("/profile/developer").as_str()));
        let status = login.status.as_ref().map(|status| match status {
            Status::Checking => div().child("Checking the key..."),
            Status::Failed(error) => div().text_color(rgb(ERROR)).child(error.clone()),
        });
        let page = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .p(self.scaled(9.0))
            .bg(linear_gradient(
                180.0,
                linear_color_stop(rgb(0x59_59_59), 0.0),
                linear_color_stop(rgb(0x56_56_56), 1.0),
            ))
            .border_1()
            .border_color(rgb(0x6a_6a_6a))
            .line_height(self.scaled(19.0))
            .child(
                div()
                    .flex()
                    .child("1. Open\u{a0}")
                    .child(link)
                    .child("\u{a0}and log in"),
            )
            .child("2. Under \"Dgg App Connections\", press Create Login Key")
            .child("3. Show the key, copy it and paste it below")
            .child("4. Press Add user. You only have to do this once.")
            .child(div().pt(self.scaled(19.0)).child(
                "The key is saved in Dggerino's settings file, like the tokens of other \
                 accounts. Anyone who has it can chat as you; if it leaks, remove it on the \
                 developer page.",
            ))
            .child(
                self.input_box(&login.key)
                    .flex_none()
                    .mt(self.scaled(7.0))
                    .when(login.checking(), |key| key.opacity(0.5)),
            )
            .child(
                self.settings_button("login-add", "Add user", enabled)
                    .mt(self.scaled(8.0))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.verify_login(cx))),
            )
            .child(div().pt(self.scaled(6.0)).children(status));
        // the C++ dialog's tabs; only destiny.gg's accounts are ported
        let tabs = ["Basic", "Advanced", "Kick", "Dgg"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let open = name == "Dgg";
                self.fusion_tab(name, index == 0, open)
                    .when(!open, |tab| tab.text_color(rgb(0x7f_7f_7f)))
            });
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(self.scaled(12.0))
            .bg(rgb(0x11_11_11))
            .text_color(rgb(0xff_ff_ff))
            .child(
                div()
                    .flex()
                    .flex_col_reverse()
                    .flex_1()
                    .min_h_0()
                    .child(page)
                    .child(div().flex().flex_none().items_end().children(tabs)),
            )
            .child(
                div().flex().justify_end().pt(self.scaled(9.0)).child(
                    self.settings_button("login-close", "Close", true)
                        .on_click(|_, window, _| window.remove_window()),
                ),
            )
    }
}
