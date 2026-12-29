//! Answering a message of a Twitch chat (`SplitInput::setReply`): the line starts with `@` and
//! the name, which is not sent.

use gpui::{ClickEvent, Context, Div, Entity, Window, div, prelude::*};

use super::{ChatWindow, panes::Pane};
use crate::{channel_view::ReplyTo, input::TextInput};

/// Whether `text` still begins with the `@` of the one answered.
fn keeps(text: &str, name: &str) -> bool {
    text.strip_prefix('@')
        .and_then(|rest| rest.strip_prefix(name))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// `text` with the `@` of the new target in front, in place of the old one's.
fn prefixed(text: &str, old: Option<&str>, new: Option<&str>) -> String {
    let mut text = text.trim();
    if let Some(old) = old {
        let rest = text
            .strip_prefix('@')
            .and_then(|rest| rest.strip_prefix(old));
        text = rest.unwrap_or(text).trim();
    }
    let Some(new) = new else {
        return text.to_owned();
    };
    // "@Streamer" must not leave "Fan" of "@StreamerFan" behind
    let rest = text
        .strip_prefix('@')
        .and_then(|rest| rest.strip_prefix(new));
    match rest {
        Some("") => text = "",
        Some(rest) => text = rest.strip_prefix([' ', ',']).unwrap_or(text),
        None => {}
    }
    if text.is_empty() {
        format!("@{new} ")
    } else if text.starts_with(' ') {
        format!("@{new}{text} ")
    } else {
        format!("@{new} {text} ")
    }
}

/// What is sent of a line that answers `name`: all but the `@name`.
pub(super) fn without_prefix(line: &str, name: &str) -> String {
    let rest: String = line.chars().skip(name.chars().count() + 1).collect();
    rest.strip_prefix(' ').unwrap_or(&rest).to_owned()
}

impl ChatWindow {
    fn pane_of(&mut self, input: &Entity<TextInput>) -> Option<&mut Pane> {
        self.all_panes_mut().find(|pane| pane.input == *input)
    }

    /// Who the selected split is answering.
    pub(super) fn reply_of_selected(&self) -> Option<ReplyTo> {
        let pane = self.all_panes().find(|pane| pane.input == self.input);
        pane.and_then(|pane| pane.reply.clone())
    }

    /// Makes the next line of the selected split answer `target`, or nothing.
    pub(super) fn set_reply(
        &mut self,
        target: Option<ReplyTo>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = self.input.clone();
        let Some(pane) = self.pane_of(&input) else {
            return;
        };
        let old = std::mem::replace(&mut pane.reply, target.clone());
        if old.is_some() || target.is_some() {
            let text = prefixed(
                &input.read(cx).content,
                old.as_ref().map(|old| &*old.name),
                target.as_ref().map(|new| &*new.name),
            );
            input.update(cx, |input, cx| input.set_text(&text, window, cx));
        }
        if target.is_some() {
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
        }
        cx.notify();
    }

    /// Without its `@name` a line answers nobody.
    pub(super) fn check_reply(&mut self, input: &Entity<TextInput>, cx: &mut Context<Self>) {
        let content = input.read(cx).content.clone();
        if let Some(pane) = self.pane_of(input)
            && let Some(reply) = &pane.reply
            && !keeps(&content, &reply.name)
        {
            pane.reply = None;
            cx.notify();
        }
    }

    /// The hotkey "selectReplyTarget".
    pub(super) fn select_reply_target(
        &mut self,
        older: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.reply_of_selected().map(|reply| reply.key);
        let found = self
            .view
            .update(cx, |view, cx| view.reply_target(current, older, cx));
        if let Some(target) = found {
            let ended = target.is_none();
            self.set_reply(target, window, cx);
            if ended {
                self.view
                    .update(cx, |view, cx| view.scroll_to_end(false, cx));
            }
        }
    }

    /// The line above the input box that says who is answered, with a button to stop.
    pub(super) fn reply_bar(&self, pane: &Pane, cx: &mut Context<Self>) -> Option<Div> {
        let reply = pane.reply.as_ref()?;
        let view = pane.view.clone();
        let input = pane.input.clone();
        let cancel = div()
            .id("cancel-reply")
            .debug_selector(|| "cancel-reply".to_owned())
            .flex_none()
            .px(self.scaled(6.0))
            .cursor_pointer()
            .child("\u{d7}")
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.activate(view.clone(), input.clone(), window, cx);
                this.set_reply(None, window, cx);
            }));
        Some(
            div()
                .flex()
                .items_start()
                .px(self.scaled(4.0))
                .bg(self.color("splits.input.background"))
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .child(div().child(format!("Replying to @{}", reply.name)))
                        .child(div().truncate().child(reply.text.clone())),
                )
                .child(cancel),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_in_front() {
        assert_eq!(prefixed("", None, Some("a")), "@a ");
        assert_eq!(prefixed("hi", None, Some("a")), "@a hi ");
        assert_eq!(prefixed("@a hi ", Some("a"), Some("b")), "@b hi ");
        assert_eq!(prefixed("@a, hi", None, Some("a")), "@a hi ");
        assert_eq!(prefixed("@abc hi", None, Some("a")), "@a @abc hi ");
        assert_eq!(prefixed("@a ", Some("a"), None), "");
        assert!(keeps("@a hi", "a"));
        assert!(!keeps("@ab", "a"));
        assert_eq!(without_prefix("@a hi there", "a"), "hi there");
    }
}
