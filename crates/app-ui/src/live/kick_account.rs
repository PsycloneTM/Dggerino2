// SPDX-License-Identifier: MIT
//! Kick accounts in the window: the Kick tab of "Add new account" (`KickLoginPage`), the
//! accounts kept below `/kickAccounts`, and sending as one of them.

use std::path::Path;

use app_core::SettingsStore;
use gpui::prelude::*;
use gpui::{ClickEvent, ClipboardItem, Context, Entity, Task, div, rgb};
use kick::account::{Account, Endpoints, Method, REDIRECT_URI};
use kick::worker::{self, Command, Event};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::{ChatWindow, NetworkClient, popup::PopupKind, settings_input_style};
use crate::input::{self, TextInput};

const ROOT: &str = "/kickAccounts";
const CURRENT: &str = "/kickAccounts/current";

/// The accounts, the sign-in page and the thread that talks to Kick.
pub(super) struct KickAccounts {
    pub(super) list: Vec<Account>,
    /// The name of the one in use, empty for none.
    current: String,
    /// Whether the user's own application is chosen instead of the proxy.
    own: bool,
    client_id: Entity<TextInput>,
    client_secret: Entity<TextInput>,
    /// The page of the running sign-in.
    page: Option<String>,
    /// What to say below the button.
    status: Option<String>,
    worker: Option<(UnboundedSender<Command>, Task<()>)>,
}

/// Reads the accounts of `settings` and the name of the one in use.
pub(super) fn load(settings: Option<&SettingsStore>) -> (Vec<Account>, String) {
    let root = settings.and_then(|settings| settings.value(ROOT));
    let Some(Value::Object(entries)) = root else {
        return Default::default();
    };
    let current = entries.get("current").and_then(Value::as_str);
    let list: Vec<Account> = entries
        .iter()
        .filter(|(key, _)| *key != "current")
        .filter_map(|(_, entry)| Account::from_settings(entry))
        .collect();
    let current = current.unwrap_or_default().to_lowercase();
    (list, current)
}

/// Writes `account` and, if given, the name of the one in use; `gone` is taken out.
fn save(file: &Path, account: Option<&Account>, gone: Option<&str>, current: &str) {
    let result = SettingsStore::load(file).and_then(|settings| {
        if let Some(account) = account {
            for (field, value) in account.to_settings() {
                settings.set_value(&format!("{ROOT}/{}/{field}", account.key()), value)?;
            }
        }
        if let Some(key) = gone {
            settings.remove(&format!("{ROOT}/{key}"))?;
        }
        settings.set_value(CURRENT, json!(current))?;
        settings.save()
    });
    if let Err(error) = result {
        tracing::warn!(%error, "could not save the Kick accounts");
    }
}

fn field(placeholder: &'static str, cx: &mut Context<ChatWindow>) -> Entity<TextInput> {
    input::new("", placeholder, placeholder, settings_input_style(), cx)
}

impl KickAccounts {
    pub(super) fn new(
        (list, current): (Vec<Account>, String),
        cx: &mut Context<ChatWindow>,
    ) -> Self {
        let client_secret = field("Client secret", cx);
        client_secret.update(cx, |input, _| input.set_masked());
        Self {
            list,
            current,
            own: false,
            client_id: field("Client ID", cx),
            client_secret,
            page: None,
            status: None,
            worker: None,
        }
    }

    /// Takes the place of the thread.
    #[cfg(test)]
    pub(super) fn set_worker(&mut self, commands: UnboundedSender<Command>) {
        self.worker = Some((commands, Task::ready(())));
    }

    pub(super) fn current(&self) -> Option<&Account> {
        self.list
            .iter()
            .find(|account| account.username == self.current)
    }
}

/// Starts the thread that signs in and sends. The interaction tests never go online.
fn start(cx: &mut Context<ChatWindow>) -> (UnboundedSender<Command>, Task<()>) {
    let (commands, received) = unbounded_channel();
    let (report, mut events) = unbounded_channel();
    if !cfg!(test) {
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            let (Ok(runtime), Ok(network)) = (runtime, NetworkClient::new()) else {
                tracing::warn!("could not start the Kick account thread");
                return;
            };
            let report = move |event| {
                // fails only once the window is gone
                let _ = report.send(event);
            };
            runtime.block_on(worker::run(network, Endpoints::default(), received, report));
        });
    }
    let task = cx.spawn(async move |this, cx| {
        while let Some(event) = events.recv().await {
            let applied = this.update(cx, |this: &mut ChatWindow, cx| {
                this.kick_account_event(event, cx);
            });
            if applied.is_err() {
                break;
            }
        }
    });
    (commands, task)
}

impl ChatWindow {
    /// Hands `command` to the account thread. False if it is gone.
    pub(super) fn ask_kick_account(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        let (commands, _) = self.kick_accounts.worker.get_or_insert_with(|| start(cx));
        commands.send(command).is_ok()
    }

    pub(super) fn kick_account_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Open(page) => {
                cx.open_url(page.as_str());
                self.kick_accounts.page = Some(page.into());
            }
            Event::SignedIn(Ok(account)) => {
                let name = account.username.clone();
                let accounts = &mut self.kick_accounts;
                accounts.list.retain(|a| a.user_id != account.user_id);
                accounts.list.push((*account).clone());
                accounts.page = None;
                accounts.status = None;
                for input in [&accounts.client_id, &accounts.client_secret] {
                    input.update(cx, |input, _| input.wipe());
                }
                accounts.current.clone_from(&name);
                if let Some(file) = &self.settings_file {
                    save(file, Some(&account), None, &name);
                }
                self.close_popup(PopupKind::Login, cx);
                self.kick_account_changed(cx);
            }
            Event::SignedIn(Err(error)) => {
                self.kick_accounts.page = None;
                self.kick_accounts.status = Some(error);
            }
            Event::Renewed(account) => {
                let accounts = &mut self.kick_accounts;
                // not if it was removed meanwhile
                let Some(kept) = accounts
                    .list
                    .iter_mut()
                    .find(|a| a.user_id == account.user_id)
                else {
                    return;
                };
                *kept = (*account).clone();
                if let Some(file) = &self.settings_file {
                    save(file, Some(&account), None, &accounts.current);
                }
            }
            Event::Failed { slug, reason } => self.kick_notice(&slug, &reason, cx),
        }
        cx.notify();
    }

    /// Makes `name` the Kick account in use (empty: none).
    pub(super) fn switch_kick_account(&mut self, name: &str, cx: &mut Context<Self>) {
        name.clone_into(&mut self.kick_accounts.current);
        if let Some(file) = &self.settings_file {
            save(file, None, None, name);
        }
        self.kick_account_changed(cx);
    }

    /// Forgets the Kick account `name`.
    pub(super) fn remove_kick_account(&mut self, name: &str, cx: &mut Context<Self>) {
        let accounts = &mut self.kick_accounts;
        let Some(at) = accounts.list.iter().position(|a| a.username == name) else {
            return;
        };
        let gone = accounts.list.remove(at);
        if accounts.current == name {
            accounts.current.clear();
        }
        if let Some(file) = &self.settings_file {
            save(file, None, Some(&gone.key()), &accounts.current);
        }
        self.kick_account_changed(cx);
    }

    /// Another Kick account is in use, which the input boxes of Kick splits name.
    fn kick_account_changed(&mut self, cx: &mut Context<Self>) {
        let hint = super::panes::placeholder(&self.kick_name());
        let kick = |pane: &super::panes::Pane| pane.source.kick_slug().is_some();
        for input in self.inputs_of(|pane| kick(pane) && pane.multi.is_none()) {
            input.update(cx, |input, cx| input.set_placeholder(hint.clone(), cx));
        }
        self.hint_combined(cx);
        self.refresh_filters(cx);
    }

    /// The name of the user's Kick account, `anonymous` without one.
    pub(super) fn kick_name(&self) -> String {
        let account = self.kick_accounts.current();
        account.map_or_else(
            || "anonymous".to_owned(),
            |account| account.username.clone(),
        )
    }

    /// The "Start" button of the Kick tab.
    pub(super) fn sign_in_to_kick(&mut self, cx: &mut Context<Self>) {
        let method = if self.kick_accounts.own {
            let text = |input: &Entity<TextInput>| input.read(cx).content.trim().to_owned();
            let client_id = text(&self.kick_accounts.client_id);
            let client_secret = text(&self.kick_accounts.client_secret);
            if client_id.is_empty() || client_secret.is_empty() {
                return;
            }
            Method::Own {
                client_id,
                client_secret,
            }
        } else {
            Method::Proxy
        };
        self.kick_accounts.page = None;
        self.kick_accounts.status = Some("Waiting for the browser...".to_owned());
        self.ask_kick_account(Command::SignIn(method), cx);
        cx.notify();
    }

    fn cancel_kick_sign_in(&mut self, cx: &mut Context<Self>) {
        self.kick_accounts.page = None;
        self.kick_accounts.status = None;
        self.ask_kick_account(Command::Cancel, cx);
        cx.notify();
    }

    /// The contents of the Kick tab (`KickLoginPage`).
    pub(super) fn kick_login_fields(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let accounts = &self.kick_accounts;
        let choice = |id: &'static str, label: &'static str, own: bool| {
            self.settings_button(id, label, true)
                .flex_1()
                .h(self.scaled(25.0))
                .when(accounts.own == own, |button| {
                    button.border_color(rgb(0x2a_82_da))
                })
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    this.kick_accounts.own = own;
                    cx.notify();
                }))
        };
        let mut parts = vec![
            div()
                .flex()
                .gap(self.scaled(6.0))
                .child(choice("kick-proxy-method", "Public proxy", false))
                .child(choice("kick-own-method", "Own application", true))
                .into_any_element(),
        ];
        if accounts.own {
            parts.push(
                div()
                    .child(format!(
                        "Kick has no sign-in for programs like this one without the secret of \
                         a developer application. Make one at kick.com/settings/developer and \
                         add the redirect URL {REDIRECT_URI}. The secret and the tokens are \
                         saved in Dggerino's settings file."
                    ))
                    .into_any_element(),
            );
            for input in [&accounts.client_id, &accounts.client_secret] {
                let frame = self.input_frame(div().child(input.clone()));
                parts.push(frame.flex_none().into_any_element());
            }
        } else {
            parts.push(self.kick_proxy_note().into_any_element());
        }
        // the page may be opened again by hand while its answer is waited for
        let row = if let Some(page) = accounts.page.clone() {
            let copy = self
                .settings_button("kick-copy", "Copy URL", true)
                .flex_1()
                .h(self.scaled(25.0))
                .on_click(move |_, _, cx| {
                    crate::clipboard::write(cx, ClipboardItem::new_string(page.clone()));
                });
            let cancel = self
                .settings_button("kick-cancel", "Cancel", true)
                .flex_1()
                .h(self.scaled(25.0))
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.cancel_kick_sign_in(cx)));
            div().child(copy).child(cancel)
        } else {
            div().child(
                self.settings_button("kick-start", "Start", true)
                    .flex_1()
                    .h(self.scaled(25.0))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.sign_in_to_kick(cx))),
            )
        };
        parts.push(row.flex().gap(self.scaled(6.0)).into_any_element());
        if let Some(status) = &accounts.status {
            parts.push(div().child(status.clone()).into_any_element());
        }
        parts
    }
}
