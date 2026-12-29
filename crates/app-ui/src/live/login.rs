// SPDX-License-Identifier: MIT
//! "Add new account": `LoginDialog.cpp`, whose Basic and Advanced tabs add Twitch accounts and
//! whose Dgg tab is `DggLoginPage.cpp`. The Kick tab looks as it does there, but can't add
//! accounts before Kick is ported (WP-501), so its controls are greyed.

use dgg::{DggAccountData, is_plausible_login_key};
use gpui::prelude::*;
use gpui::{
    ClickEvent, ClipboardItem, Context, Div, Entity, HighlightStyle, InteractiveText, Stateful,
    StyledText, UnderlineStyle, Window, div, px, rgb,
};
use twitch_chat::accounts::TwitchAccount;

use super::{ChatWindow, Command, popup::PopupKind, settings_input_style};
use crate::input::{self, TextInput};

const IMPLAUSIBLE: &str = "That doesn't look like a login key. Copy the whole key from the \
                           developer page, without spaces.";
const INTERRUPTED: &str = "The check was interrupted. Press Add user to try again.";
/// The colour of a failure.
const ERROR: u32 = 0xd9_53_4f;
/// `QPalette::Link` on the tab.
const LINK: u32 = 0x2a_82_da;

/// `QPalette::Disabled` text.
const GREYED: u32 = 0x7f_7f_7f;
const NOT_YET: &str = "Kick accounts can't be added yet.";
/// Where Twitch logins are made.
const CLIENT_LOGIN: &str = "https://chatterino.com/client_login";
/// The public proxy that `KickLoginPage.cpp` offers.
const KICK_PROXY: &str = "c7-auth.nerixyz.de";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tab {
    Basic,
    Advanced,
    Kick,
    Dgg,
}

const TABS: [(&str, Tab); 4] = [
    ("Basic", Tab::Basic),
    ("Advanced", Tab::Advanced),
    ("Kick", Tab::Kick),
    ("Dgg", Tab::Dgg),
];

/// The line below the button.
enum Status {
    Checking,
    Failed(String),
}

/// The state of the window.
pub(super) struct Login {
    tab: Tab,
    key: Entity<TextInput>,
    /// The Advanced tab's username, user ID, client ID and OAuth token.
    twitch: [Entity<TextInput>; 4],
    status: Option<Status>,
    /// Counts the checks, so that only the answer to the running one is taken.
    attempt: u64,
}

impl Login {
    pub(super) fn new(cx: &mut Context<ChatWindow>) -> Self {
        let style = input::InputStyle {
            placeholder: rgb(GREYED),
            ..settings_input_style()
        };
        let key = input::new("", "Login key", "Login key", style, cx);
        key.update(cx, |key, _| key.set_masked());
        // the button depends on the text
        cx.observe(&key, |_, _, cx| cx.notify()).detach();
        let twitch = ["Username", "User ID", "Client ID", "OAuth token"].map(|name| {
            let field = input::new("", "", name, settings_input_style(), cx);
            cx.observe(&field, |_, _, cx| cx.notify()).detach();
            field
        });
        twitch[3].update(cx, |token, _| token.set_masked());
        Self {
            tab: Tab::Dgg,
            key,
            twitch,
            status: None,
            attempt: 0,
        }
    }

    pub(super) fn key_input(&self) -> Entity<TextInput> {
        self.key.clone()
    }

    pub(super) fn twitch_inputs(&self) -> [Entity<TextInput>; 4] {
        self.twitch.clone()
    }

    #[cfg(test)]
    pub(super) fn open_advanced(&mut self) {
        self.tab = Tab::Advanced;
    }

    #[cfg(test)]
    pub(super) fn has_status(&self) -> bool {
        self.status.is_some()
    }

    /// Before the window opens. The C++ starts at "Basic"; this is the tab that works.
    pub(super) fn open(&mut self) {
        self.forget();
        self.tab = Tab::Dgg;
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
        // Enter reaches this from every tab
        if self.login.tab == Tab::Advanced {
            self.add_typed_twitch_account(cx);
            return;
        }
        if self.login.checking() || self.login.tab != Tab::Dgg {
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

    /// "Add user" of the Advanced tab.
    fn add_typed_twitch_account(&mut self, cx: &mut Context<Self>) {
        let [username, user_id, client_id, oauth_token] = self
            .login
            .twitch_inputs()
            .map(|input| input.read(cx).content.trim().to_owned());
        // "Add user" does nothing before all four are filled in
        if [&username, &user_id, &client_id, &oauth_token]
            .iter()
            .any(|value| value.is_empty())
        {
            return;
        }
        let account = TwitchAccount {
            username,
            user_id,
            client_id,
            oauth_token,
        };
        self.finish_twitch_login(account, cx);
    }

    /// "Paste login info": takes what the login page copied, and clears the clipboard so that
    /// the token isn't pasted anywhere by accident.
    fn paste_twitch_login(&mut self, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
        let account = TwitchAccount::from_login_info(text.unwrap_or_default().trim());
        self.finish_twitch_login(account, cx);
    }

    fn finish_twitch_login(&mut self, account: TwitchAccount, cx: &mut Context<Self>) {
        match self.add_twitch_account(account) {
            Ok(()) => {
                self.login.forget();
                self.close_popup(PopupKind::Login, cx);
                self.twitch_accounts_changed(cx);
            }
            Err(error) => self.login.status = Some(Status::Failed(error)),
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
        let open = self.login.tab;
        let page = match open {
            Tab::Basic => self.basic_page(cx),
            Tab::Advanced => self.advanced_page(cx),
            Tab::Kick => self.kick_page(),
            Tab::Dgg => self.dgg_page(cx),
        };
        let tabs = TABS.into_iter().enumerate().map(|(index, (name, tab))| {
            self.fusion_tab(name, index == 0, tab == open)
                .debug_selector(|| format!("login-{name}"))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.login.tab = tab;
                    // what one tab said doesn't concern another
                    if !this.login.checking() {
                        this.login.status = None;
                    }
                    cx.notify();
                }))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(self.scaled(12.0))
            .bg(rgb(0x0016_1616))
            .text_color(rgb(0xff_ff_ff))
            .line_height(self.scaled(19.0))
            .child(self.tab_frame(tabs, page))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .pt(self.scaled(8.0))
                    .child(
                        div()
                            .text_color(rgb(GREYED))
                            .children((open == Tab::Kick).then_some(NOT_YET)),
                    )
                    .child(
                        self.settings_button("login-close", "Close", true)
                            .h(self.scaled(25.0))
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }

    /// A page with the margins and spacing of a Qt layout.
    fn login_page(&self) -> Div {
        div()
            .p(self.scaled(9.0))
            .gap(self.scaled(6.0))
            .bg(rgb(0x56_56_56))
    }

    /// A button that fills its place in a layout. The dark line round it is part of its size.
    fn wide_button(&self, id: &'static str, label: &'static str, enabled: bool) -> Stateful<Div> {
        self.settings_button(id, label, enabled)
            .m(self.scaled(1.0))
            .h(self.scaled(25.0))
    }

    /// What the last try to add a Twitch account said.
    fn twitch_status(&self) -> Option<Div> {
        match &self.login.status {
            Some(Status::Failed(error)) => Some(div().text_color(rgb(ERROR)).child(error.clone())),
            _ => None,
        }
    }

    /// `BasicLoginWidget`, for Twitch.
    fn basic_page(&self, cx: &Context<Self>) -> Div {
        self.login_page()
            .justify_center()
            .child(
                div()
                    .flex()
                    .gap(self.scaled(6.0))
                    .child(
                        self.wide_button("twitch-browser", "Log in (Opens in browser)", true)
                            .w(self.scaled(171.0))
                            .px_0()
                            .on_click(|_, _, cx| cx.open_url(CLIENT_LOGIN)),
                    )
                    .child(
                        self.wide_button("twitch-paste", "Paste login info", true)
                            .flex_1()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.paste_twitch_login(cx);
                            })),
                    ),
            )
            .children(self.twitch_status())
    }

    /// `AdvancedLoginWidget`, for Twitch.
    fn advanced_page(&self, cx: &Context<Self>) -> Div {
        let steps = [
            "1. Fill in your username",
            "2. Fill in your user ID",
            "3. Fill in your client ID",
            "4. Fill in your OAuth token",
            "5. Press Add user",
        ];
        let inputs = self.login.twitch_inputs();
        let filled = inputs
            .iter()
            .all(|input| !input.read(cx).content.trim().is_empty());
        let names = ["Username", "User ID", "Client ID", "OAuth token"];
        let fields = names.into_iter().zip(inputs).map(|(name, input)| {
            div()
                .flex()
                .items_center()
                .child(div().flex_none().w(self.scaled(83.0)).child(name))
                .child(
                    self.input_frame(div().child(input))
                        .flex_1()
                        .m(self.scaled(1.0)),
                )
        });
        self.login_page()
            .child(div().flex_1().children(steps.map(|step| div().child(step))))
            .children(fields)
            .child(
                div()
                    .flex()
                    .gap(self.scaled(6.0))
                    .child(
                        self.wide_button("twitch-add", "Add user", filled)
                            .flex_1()
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.add_typed_twitch_account(cx);
                            })),
                    )
                    .child(
                        self.wide_button("twitch-clear", "Clear fields", true)
                            .flex_1()
                            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                                for input in this.login.twitch_inputs() {
                                    input.update(cx, |input, cx| input.reset(window, cx));
                                }
                            })),
                    ),
            )
            .children(self.twitch_status())
    }

    /// `KickLoginPage`, with the public proxy chosen.
    fn kick_page(&self) -> Div {
        let before = "Authentication will be done through ";
        let text = format!(
            "{before}{KICK_PROXY}. This proxy will not save your data.\nIt is required, because \
             Kick does not provide a suitable OAuth flow for local chat clients like Dggerino."
        );
        let link = before.len()..before.len() + KICK_PROXY.len();
        let look = HighlightStyle {
            color: Some(rgb(LINK).into()),
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                ..Default::default()
            }),
            ..Default::default()
        };
        let styled = StyledText::new(text).with_highlights([(link.clone(), look)]);
        self.login_page()
            // the C++ page is dark too, for the link
            .bg(rgb(0x11_11_11))
            .child(
                self.combo_box(format!("Public proxy ({KICK_PROXY})"), true)
                    .flex_none()
                    .m(self.scaled(1.0)),
            )
            .child(
                InteractiveText::new("kick-proxy", styled).on_click(vec![link], |_, _, cx| {
                    cx.open_url(&format!("https://{KICK_PROXY}"));
                }),
            )
            .child(
                self.wide_button("kick-start", "Start", false)
                    .mt(self.scaled(11.0)),
            )
    }

    /// `DggLoginPage`.
    fn dgg_page(&self, cx: &Context<Self>) -> Div {
        let login = &self.login;
        let enabled = !login.checking() && !login.key.read(cx).content.trim().is_empty();
        // the text of a `QLineEdit` is closer to its edge than in the other boxes
        let inset = |div: Div| div.mx(-self.scaled(3.0));
        // DggLoginPage::setBusy disables editing, including paste and IME input.
        let key_box = if login.checking() {
            let mask = "●".repeat(login.key.read(cx).content.chars().count());
            self.input_frame(inset(div().truncate().child(mask)))
                .opacity(0.5)
        } else {
            self.input_frame(inset(div().child(login.key.clone())))
        };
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
        let steps = div()
            // lines may end a little further right, so that they break where Qt's do
            .mr(-self.scaled(8.0))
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
            ));
        self.login_page()
            .child(steps)
            .child(key_box.flex_none().m(self.scaled(1.0)))
            .child(
                self.wide_button("login-add", "Add user", enabled)
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.verify_login(cx))),
            )
            .children(status)
    }
}
