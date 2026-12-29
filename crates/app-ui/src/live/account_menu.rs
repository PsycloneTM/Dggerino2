// SPDX-License-Identifier: MIT
//! The menu that opens below the user's name in the title bar (`AccountSwitchPopup.cpp`). How
//! it is opened and closed is shared with the other menus (see `menus`).

use gpui::prelude::*;
use gpui::{
    Bounds, ClickEvent, Context, Div, MouseButton, Pixels, SharedString, Stateful, Window, div,
    linear_color_stop, linear_gradient, px, rgb,
};

use super::{
    ChatWindow,
    chrome::Menu,
    menus::MenuKind,
    popup::PopupKind,
    settings::{Page, bevel, ring},
};

/// `setScaleIndependentSize`, for the width and the height.
pub(super) const SIZE: f32 = 200.0;
/// How far left of the name it starts (`WindowManager::showAccountSelectPopup`).
pub(super) const LEFT_OF_NAME: f32 = 30.0;
/// The margins of a window's layout in Fusion.
const MARGIN: f32 = 11.0;

/// The pages of the `MicroNotebook`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum AccountTab {
    #[default]
    Twitch,
    Kick,
    Dgg,
}

const TABS: [(&str, AccountTab); 3] = [
    ("Twitch", AccountTab::Twitch),
    ("Kick", AccountTab::Kick),
    ("Dgg", AccountTab::Dgg),
];

impl ChatWindow {
    /// Opens the menu for the name whose label is at `label`.
    pub(super) fn open_account_menu(
        &mut self,
        label: Bounds<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let mut corner = label.bottom_left();
        corner.x -= px(LEFT_OF_NAME);
        // `QRect::bottomLeft` is the last pixel inside
        corner.y -= px(1.0);
        self.open_menu(MenuKind::Account, corner, window, cx);
    }

    /// Does what a click in the menu, or in the box about an update, asks for in the window that
    /// it was opened from.
    pub(super) fn act_from_account_menu(
        &mut self,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(Menu::List { owner, .. }) = self.menu else {
            return;
        };
        let chat = cx.entity();
        cx.defer(move |cx| {
            // fails if that window is gone
            let _ = owner.update(cx, |_, window, cx| {
                chat.update(cx, |this, cx| run(this, window, cx));
            });
        });
    }

    /// A line of the list. The caller adds what a click does.
    fn account_line(&self, name: String, selected: bool) -> Stateful<Div> {
        let hover = self.color("splits.header.focusedBackground");
        let selector = format!("account {name}");
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(|| selector)
            .h(self.scaled(16.0))
            .pl(self.scaled(3.0))
            .whitespace_nowrap()
            .when(selected, |row| row.bg(self.color("accent")))
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .child(name)
    }

    fn account_lines(&self, tab: AccountTab, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let anonymous = " - anonymous - ".to_owned();
        match tab {
            AccountTab::Twitch => return self.twitch_account_lines(anonymous, cx),
            AccountTab::Kick => return self.kick_account_lines(&anonymous, cx),
            AccountTab::Dgg => {}
        }
        let current = self.accounts.current().username().to_owned();
        let mut accounts = vec![(String::new(), anonymous)];
        accounts.extend(self.accounts.accounts().iter().map(|account| {
            (
                account.username().to_owned(),
                account.display_name().to_owned(),
            )
        }));
        accounts
            .into_iter()
            .map(|(name, shown)| {
                let selected = name == current;
                self.account_line(shown, selected).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        if this.accounts.current().username() == name {
                            return;
                        }
                        let name = name.clone();
                        this.act_from_account_menu(cx, move |this, window, cx| {
                            this.switch_account(&name, window, cx);
                        });
                    },
                ))
            })
            .collect()
    }

    fn kick_account_lines(&self, anonymous: &str, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let current = self.kick_accounts.current();
        let current = current.map_or_else(String::new, |account| account.username.clone());
        let names = self.kick_accounts.list.iter().map(|a| a.username.clone());
        std::iter::once(String::new())
            .chain(names)
            .map(|name| {
                let shown = if name.is_empty() { anonymous } else { &name };
                self.account_line(shown.to_owned(), name == current)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        let name = name.clone();
                        this.act_from_account_menu(cx, move |this, _, cx| {
                            this.switch_kick_account(&name, cx);
                        });
                    }))
            })
            .collect()
    }

    fn twitch_account_lines(
        &self,
        anonymous: String,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let current = self.twitch_name();
        let accounts = self
            .twitch_accounts()
            .into_iter()
            .map(|name| (name.clone(), name));
        let nobody = (String::new(), anonymous);
        std::iter::once(nobody)
            .chain(accounts)
            .map(|(name, shown)| {
                let selected = name == current || (name.is_empty() && current == "anonymous");
                self.account_line(shown, selected).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        this.change_twitch_accounts(cx, |accounts| accounts.set_current(&name));
                    },
                ))
            })
            .collect()
    }

    /// A sunken `QFrame` line: dark, light and dark again.
    fn account_tab_lines(&self) -> [Div; 3] {
        [0x23_23_23, 0x78_78_78, 0x11_11_11].map(|color| div().flex_none().bg(rgb(color)))
    }

    /// The tabs and the line below them.
    fn account_tabs(&self, open: AccountTab, cx: &mut Context<Self>) -> [Div; 2] {
        let one = self.scaled(1.0);
        let mut bar = div()
            .flex()
            .flex_none()
            .h(self.scaled(32.0))
            .px(self.scaled(10.0))
            .pt(self.scaled(10.0));
        for (name, tab) in TABS {
            if tab != TABS[0].1 {
                let line = self.account_tab_lines().map(|line| line.w(one));
                bar = bar.child(div().flex().flex_none().px(self.scaled(7.0)).children(line));
            }
            let selected = tab == open;
            let background = if selected {
                "tabs.selected.backgrounds.regular"
            } else {
                "tabs.regular.backgrounds.regular"
            };
            let line = self.color("tabs.selected.line.regular");
            bar = bar.child(
                div()
                    .id(name)
                    .debug_selector(|| format!("accounts-{name}"))
                    .relative()
                    .flex_1()
                    .flex()
                    .justify_center()
                    .px(self.scaled(6.0))
                    .pt(self.scaled(3.0))
                    .bg(self.color(background))
                    .when(selected, |button| {
                        button.child(div().absolute().top(one).left_0().right_0().h(one).bg(line))
                    })
                    .child(name)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.account_tab = tab;
                        cx.notify();
                    })),
            );
        }
        let line = self.account_tab_lines().map(|line| line.h(one));
        [bar, div().flex_none().children(line)]
    }

    /// The whole menu, with its corner at this place.
    pub(super) fn account_panel(
        &self,
        (left, top): (Pixels, Pixels),
        cx: &mut Context<Self>,
    ) -> Div {
        // Without accounts of the other sites there is only the page of Twitch.
        let several = !self.accounts.accounts().is_empty() || !self.kick_accounts.list.is_empty();
        let open = if several {
            self.account_tab
        } else {
            AccountTab::Twitch
        };
        let tabs = several.then(|| self.account_tabs(open, cx));
        let button = |top: u32, bottom: u32| {
            linear_gradient(
                180.0,
                linear_color_stop(rgb(top), 0.0),
                linear_color_stop(rgb(bottom), 1.0),
            )
        };
        let manage = div()
            .id("manage")
            .debug_selector(|| "manage-accounts".to_owned())
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            // the dark line round it is part of its size
            .m(self.scaled(1.0))
            .h(self.scaled(22.0))
            .border_1()
            .border_color(bevel())
            .rounded(self.scaled(2.0))
            .shadow(ring(self.scaled(1.0), 0x1a_1a_1a))
            .bg(button(0x36_36_36, 0x2e_2e_2e))
            .hover(move |style| style.bg(button(0x5c_5c_5c, 0x4c_4c_4c)))
            .child("Manage Accounts")
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                this.act_from_account_menu(cx, |this, _, cx| {
                    this.menu = None;
                    this.settings_page = Page::Accounts;
                    this.open_popup(PopupKind::Settings, cx);
                    cx.notify();
                });
            }));
        div()
            .absolute()
            .left(left)
            .top(top)
            .size(self.scaled(SIZE))
            .flex()
            .flex_col()
            // the border is inside the margin
            .p(self.scaled(MARGIN) - px(1.0))
            .bg(self.color("window.background"))
            .border_1()
            .border_color(rgb(0x99_99_99))
            .text_color(self.color("window.text"))
            .font_family(crate::fonts::DEFAULT_FAMILY)
            .text_size(self.scaled(12.0))
            .line_height(self.scaled(16.0))
            .occlude()
            // A click inside keeps it open.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .children(tabs.into_iter().flatten())
            .child(
                div()
                    .id("accounts")
                    .flex_1()
                    .min_h_0()
                    .mb(self.scaled(6.0))
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(rgb(0x23_23_23))
                    .bg(self.color("splits.header.background"))
                    .children(self.account_lines(open, cx)),
            )
            .child(manage)
    }
}
