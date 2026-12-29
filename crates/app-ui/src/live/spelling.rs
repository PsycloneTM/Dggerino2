// SPDX-License-Identifier: MIT
//! Chat spelling preferences and corrections from src/widgets/splits/SplitInput.cpp.
use super::{ChatWindow, Saved, pages, panes::Pane, tabs, twitch_names};
use gpui::{Context, Pixels, Point, SharedString};
use platform::spelling::{self, Dictionary};
use serde_json::Value;
use std::{ops::Range, path::PathBuf};

#[derive(Default)]
pub(super) struct State {
    pub(super) directory: PathBuf,
    pub(super) name: String,
    pub(super) available: Vec<PathBuf>,
    pub(super) status: Option<String>,
    pub(super) suggestions: Option<(SharedString, Range<usize>, Vec<String>)>,
    enabled: bool,
    count: i64,
    generation: u64,
    dictionary: Option<Dictionary>,
}

impl State {
    pub(super) fn new(saved: Option<&Saved>) -> Self {
        let value = |path: &str| {
            saved
                .and_then(|s| s.settings.value(path))
                .unwrap_or_default()
        };
        Self {
            directory: saved
                .and_then(|s| s.themes.parent())
                .map(|p| p.join("Dictionaries"))
                .unwrap_or_default(),
            name: value(pages::DICTIONARY)
                .as_str()
                .unwrap_or_default()
                .to_owned(),
            enabled: value(pages::SPELLING).as_bool().unwrap_or(false),
            count: value(pages::SUGGESTIONS).as_i64().unwrap_or(-1),
            ..Self::default()
        }
    }

    pub(super) fn changed(&mut self, path: &str, value: &Value, cx: &mut Context<ChatWindow>) {
        match path {
            pages::DICTIONARY => {
                self.name = value.as_str().unwrap_or_default().to_owned();
                self.refresh(cx);
            }
            pages::SPELLING => self.enabled = value.as_bool().unwrap_or(false),
            pages::SUGGESTIONS => self.count = value.as_i64().unwrap_or(-1),
            _ => {}
        }
    }

    pub(super) fn refresh(&mut self, cx: &mut Context<ChatWindow>) {
        let dir = self.directory.clone();
        if dir.as_os_str().is_empty() {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.dictionary = None;
        self.status = Some("Loading dictionaries…".into());
        let name = self.name.clone();
        let task = cx.background_executor().spawn(async move {
            let available = spelling::discover(&dir);
            let loaded = (!name.is_empty()).then(|| spelling::load(&dir, name.as_ref()));
            (available, loaded)
        });
        cx.spawn(async move |this, cx| {
            let (available, loaded) = task.await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.spelling;
                if state.generation != generation {
                    return;
                }
                state.available = available;
                state.status = None;
                match loaded {
                    Some(Ok(dict)) => state.dictionary = Some(dict),
                    Some(Err(reason)) => {
                        state.status = Some(format!("Could not load {}. {reason}", state.name))
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl ChatWindow {
    pub(super) fn spelling_enabled(&self) -> bool {
        tabs::indexed(self.selected_root().cloned())
            .1
            .get(self.selected_split())
            .and_then(|s| s.spell_check)
            .unwrap_or(self.spelling.enabled)
    }

    pub(super) fn toggle_spelling(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let index = self.selected_split();
        let enabled = !self.spelling_enabled();
        self.change_tabs(cx, |tabs| {
            let Some(content) = tabs.content_mut(tab) else {
                return;
            };
            let (tree, mut splits) = tabs::indexed(content.root.take());
            if let Some(split) = splits.get_mut(index) {
                split.spell_check = Some(enabled);
            }
            content.root = tree.to_layout(|&i| splits[i].clone());
        });
    }

    fn checked_words(&self, text: &str, pane: &Pane) -> Vec<Range<usize>> {
        let chat = pane.twitch.as_ref().map(|twitch| &twitch.chat);
        let kick = pane.source.kick_slug();
        let mut commands: Vec<_> = self
            .commands()
            .list()
            .iter()
            .map(|c| c.name.clone())
            .collect();
        if let Some(first) = text.split_whitespace().next()
            && if chat.is_some() || kick.is_some() {
                twitch_names::is_command(first)
            } else {
                chat_rules::builtins::run(&[first], None).is_some()
            }
        {
            commands.push(first.to_owned());
        }
        chat_rules::spelling::words(text, &commands, |s| {
            if let Some(chat) = chat {
                return self.is_twitch_name(chat, s);
            }
            if let Some(slug) = kick {
                return self.is_kick_name(slug, s);
            }
            self.emotes.iter().any(|e| e.name == s)
                || self.users.iter().any(|u| u.nick.eq_ignore_ascii_case(s))
        })
    }

    pub(super) fn check_input(&self, pane: &Pane, enabled: Option<bool>, cx: &mut Context<Self>) {
        let entity = &pane.input;
        let input = entity.read(cx);
        let Some(dict) = self
            .spelling
            .dictionary
            .as_ref()
            .filter(|_| enabled.unwrap_or(self.spelling.enabled))
        else {
            if input.spelling.is_some() {
                entity.update(cx, |i, cx| {
                    i.spelling = None;
                    cx.notify();
                });
            }
            return;
        };
        let generation = self.spelling.generation;
        if input
            .spelling
            .as_ref()
            .is_some_and(|(draft, g, _)| *g == generation && *draft == input.content)
        {
            return;
        }
        let text = input.content.clone();
        let errors = self
            .checked_words(&text, pane)
            .into_iter()
            .filter(|r| !dict.contains(&text[r.clone()]))
            .collect();
        entity.update(cx, |input, cx| {
            input.spelling = Some((text, generation, errors));
            cx.notify();
        });
    }

    pub(super) fn prepare_suggestions(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.spelling.suggestions = None;
        let Some(dict) = &self.spelling.dictionary else {
            return;
        };
        if self.spelling.count == 0 {
            return;
        }
        let input = self.input.read(cx);
        let cursor = input.index_for_mouse_position(position);
        let text = input.content.clone();
        let Some(pane) = self.pane_of(self.view.entity_id()) else {
            return;
        };
        let words = self.checked_words(&text, pane);
        if let Some(range) = chat_rules::spelling::at(&words, cursor) {
            let mut choices = dict.suggest(&text[range.clone()]).words;
            choices.truncate(usize::try_from(self.spelling.count).unwrap_or(usize::MAX));
            self.spelling.suggestions = Some((text, range, choices));
        }
    }
}
