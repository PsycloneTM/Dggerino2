// SPDX-License-Identifier: MIT
//! The debug commands that are about the application
//! (`src/controllers/commands/builtin/chatterino/Debugging.cpp`). Owner: WP-409.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use app_core::{SettingsStore, logging};
use chat_images::image::{free_all_images, free_old_images};
use chat_model::color::{MessageColor, Rgba};
use chat_model::message::Message;
use gpui::Context;

use super::{ChatWindow, is_dark, lists};
use crate::{appearance::theme_key, channel_view::ChannelView, theme::Theme};

/// Every how many milliseconds the theme is read again (`AUTO_RELOAD_INTERVAL_MS`).
const RELOAD_MS: u64 = 500;
const LOG_TO_FILE: &str = "CHATTERINO_LOG_TO_FILE";
/// Whether `main` opens a console. Qt reads this variable in the C++ app.
const CONSOLE: &str = "QT_WIN_DEBUG_CONSOLE";
const LOG_RULES: &str = "RUST_LOG";

/// A path without quotes around it (`dequoteFilePath`).
fn dequoted(path: &str) -> &str {
    let inner = path
        .strip_prefix('"')
        .and_then(|path| path.strip_suffix('"'));
    inner.filter(|path| !path.is_empty()).unwrap_or(path)
}

/// The rules for a program that is to log more (`setUpEnvironmentForLogging`), or `None` to
/// leave those of this one.
fn rules_for(words: &[String]) -> Option<OsString> {
    if !words.is_empty() {
        return Some(words.join(",").into());
    }
    std::env::var_os(LOG_RULES)
        .is_none()
        .then(|| "debug".into())
}

impl ChatWindow {
    pub(super) fn run_debug(&mut self, name: &str, words: &[String], cx: &mut Context<Self>) {
        match name {
            "c2-set-logging-rules" => self.set_logging_rules(words, cx),
            "c2-theme-autoreload" => self.toggle_theme_reload(cx),
            "debug-args" => {
                let arguments: Vec<_> = std::env::args_os()
                    .map(|argument| argument.to_string_lossy().into_owned())
                    .collect();
                self.notice(&arguments.join(" "), cx);
            }
            "debug-env" => {
                for line in environment() {
                    self.notice(&line, cx);
                }
            }
            "debug-force-image-gc" => free_old_images(),
            "debug-force-image-unload" => {
                free_all_images();
                cx.notify();
            }
            "debug-force-layout-channel-views" | "debug-increment-image-generation" => {
                self.change_views(cx, ChannelView::relayout);
            }
            "debug-invalidate-buffers" => self.change_views(cx, |_, cx| cx.notify()),
            "debug-test" => self.run_debug_test(words, cx),
            "debug-relaunch-with-console" => {
                let console = (CONSOLE, Some("new".into()));
                self.relaunch([(LOG_RULES, rules_for(words)), console], cx);
            }
            "debug-disable-logfile" => {
                // closing it can't fail
                let _ = logging::log_to(None);
                self.notice("Logging to file disabled", cx);
            }
            "debug-enable-logfile" => self.log_to_file(words, cx),
            "debug-relaunch-with-logfile" if words.is_empty() => {
                self.notice("Usage: /debug-relaunch-with-logfile <path-to-logfile>", cx);
            }
            "debug-relaunch-with-logfile" => {
                let file = (LOG_TO_FILE, Some(words.join(" ").into()));
                self.relaunch([(LOG_RULES, rules_for(&[])), file], cx);
            }
            // without a Twitch chat there are no subscriptions
            _ => {}
        }
    }

    fn change_views(
        &self,
        cx: &mut Context<Self>,
        change: impl Fn(&mut super::BannerView, &mut Context<super::BannerView>),
    ) {
        let chats = self.chat_views();
        let others = [&self.search_view, &self.card_view, &self.emote_view];
        for view in chats.iter().chain(others) {
            view.update(cx, &change);
        }
    }

    fn set_logging_rules(&mut self, words: &[String], cx: &mut Context<Self>) {
        if words.is_empty() {
            return self.notice(
                "Usage: /c2-set-logging-rules <rules...>. To enable debug logging for everything, \
                 use 'debug'. For the format on the rules, see https://docs.rs/tracing-subscriber/\
                 latest/tracing_subscriber/filter/struct.EnvFilter.html#directives",
                cx,
            );
        }
        let rules = words.join(",");
        let text = match logging::set_rules(&rules) {
            Ok(()) => format!("Updated filter rules to '{rules}'."),
            Err(error) => format!("Could not update the filter rules: {error}"),
        };
        self.notice(&text, cx);
    }

    fn toggle_theme_reload(&mut self, cx: &mut Context<Self>) {
        if self.theme_reload.take().is_some() {
            return self.notice("Disabled theme auto reloading.", cx);
        }
        self.theme_reload = Some(cx.spawn(async move |this, cx| {
            loop {
                let wait = Duration::from_millis(RELOAD_MS);
                cx.background_executor().timer(wait).await;
                if this.update(cx, Self::reload_theme).is_err() {
                    return;
                }
            }
        }));
        self.notice(&format!("Auto reloading theme every {RELOAD_MS} ms."), cx);
    }

    fn reload_theme(&mut self, cx: &mut Context<Self>) {
        let Some(file) = &self.settings_file else {
            return;
        };
        let themes = file.parent().and_then(Path::parent);
        let (Some(root), Ok(settings)) = (themes, SettingsStore::load(file)) else {
            return;
        };
        let key = theme_key(&settings, is_dark(cx.window_appearance()));
        self.appearance.theme = Theme::load(&key, &root.join("Themes"));
        self.apply_theme(cx);
    }

    fn run_debug_test(&mut self, words: &[String], cx: &mut Context<Self>) {
        let command = words.first().map_or("", String::as_str);
        match command {
            "update-check" => {
                self.check_for_updates(None, cx);
                self.notice("checking for updates", cx);
            }
            "desktop-notify" => {
                let text = if self.test_live_toast() {
                    "debug-test sent desktop notification"
                } else {
                    "The /debug-test desktop-notify command only works in Twitch channels."
                };
                self.notice(text, cx);
            }
            "save-settings" => {
                self.notice("requesting settings save", cx);
                // changes are saved at once, so only the layout is left
                self.save_layout();
                let result = if self.settings_file.is_some() {
                    "setting save success"
                } else {
                    "setting save skipped"
                };
                self.notice(result, cx);
            }
            _ => self.notice(&format!("debug-test called with command: '{command}'"), cx),
        }
    }

    fn log_to_file(&mut self, words: &[String], cx: &mut Context<Self>) {
        if words.is_empty() {
            return self.notice("Usage: /debug-enable-logfile <path-to-logfile>", cx);
        }
        let words = words.join(" ");
        let path = Path::new(dequoted(&words));
        let Err(error) = logging::log_to(Some(path)) else {
            return self.notice("Logging to file enabled", cx);
        };
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let text = format!(
            "Unable to open log file '{}'. Error reported by the system was: {error} (Hint: Do \
             not quote the file path even if it contains spaces)",
            path.display()
        );
        let red = MessageColor::Custom(Rgba::new(230, 30, 30, 255));
        let mut message = Message::new();
        message.timestamp_ms = jiff::Timestamp::now().as_millisecond();
        message.elements.push(lists::text_element(&text, red));
        self.push_message(Arc::new(message), cx);
    }

    /// Starts the program again with these variables, and ends this one (`restartChatterino`).
    fn relaunch<const N: usize>(
        &mut self,
        variables: [(&str, Option<OsString>); N],
        cx: &mut Context<Self>,
    ) {
        self.save_layout();
        let started = std::env::current_exe().and_then(|program| {
            let mut command = std::process::Command::new(program);
            command.args(std::env::args_os().skip(1));
            for (name, value) in variables {
                if let Some(value) = value {
                    command.env(name, value);
                }
            }
            command.spawn()
        });
        match started {
            Ok(_) => cx.quit(),
            Err(error) => {
                tracing::warn!(%error, "could not start the program again");
                self.notice("Failed to start process.", cx);
            }
        }
    }
}

/// What `/debug-env` lists.
fn environment() -> [String; 6] {
    let read = |name: &str, default: &str| {
        let value = std::env::var(name).ok().filter(|value| !value.is_empty());
        value.unwrap_or_else(|| default.to_owned())
    };
    let secure = read("CHATTERINO2_TWITCH_SERVER_SECURE", "1");
    let secure = !matches!(secure.to_lowercase().as_str(), "0" | "false");
    [
        format!(
            "recentMessagesApiUrl: {}",
            read(
                "CHATTERINO2_RECENT_MESSAGES_URL",
                twitch_chat::history::DEFAULT_URL
            )
        ),
        format!(
            "linkResolverUrl: {}",
            read(
                "CHATTERINO2_LINK_RESOLVER_URL",
                emote_providers::links::API_URL
            )
        ),
        format!("proxyUrl: {}", read("CHATTERINO2_PROXY_URL", "N/A")),
        format!(
            "twitchServerHost: {}",
            read("CHATTERINO2_TWITCH_SERVER_HOST", "irc.chat.twitch.tv")
        ),
        format!(
            "twitchServerPort: {}",
            read("CHATTERINO2_TWITCH_SERVER_PORT", "443")
        ),
        format!("twitchServerSecure: {}", u8::from(secure)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_lose_their_quotes() {
        assert_eq!(dequoted("\"C:\\a b.txt\""), "C:\\a b.txt");
        assert_eq!(dequoted("\""), "\"");
        assert_eq!(dequoted("\"\""), "\"\"");
        assert_eq!(dequoted("a.txt"), "a.txt");
    }

    #[test]
    fn typed_rules_come_first() {
        let words = ["a=debug".to_owned(), "info".to_owned()];
        assert_eq!(rules_for(&words), Some("a=debug,info".into()));
    }
}
