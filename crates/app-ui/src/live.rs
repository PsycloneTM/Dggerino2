// SPDX-License-Identifier: MIT
//! The destiny.gg chat window: the live chat in a [`ChannelView`] above an input box.
//!
//! First part of WP-204. The chat server runs on its own thread with a Tokio runtime and
//! talks to the window over two queues. Emotes are shown as their names until images load.

use std::sync::Arc;

use chat_model::{
    channel::{ChannelEvent, ChannelMessages},
    color::MessageColor,
    element::{MessageElement, TimeOfDay},
    element_flags::MessageElementFlags as Flags,
    emote::{Emote, EmotePtr},
    font_style::FontStyle,
    message::Message,
    message_sink::{ModerationMessages, TimeoutStackStyle},
};
use chat_net::NetworkClient;
use dgg::{
    DggAccount, DggChatHost, DggChatServer, VERIFY_TIMEOUT,
    assets::{BadgeAsset, EmoteAsset},
    builder::{
        chat::{ChatHost, Highlight, HighlightArgs},
        combo::{ImageFactory, LineImage},
        words::{EmoteFactory, WordPart},
    },
    socket::DggWebSocketConfig,
    verify_login_key,
};
use gpui::prelude::*;
use gpui::{
    App, Bounds, Context, Entity, KeyDownEvent, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, rgb, size,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::{
    channel_view::{ChannelView, NoImages},
    input,
    theme::Theme,
};

/// Messages kept in the channel and in the view.
const SCROLLBACK: usize = 1000;

type ChatMessage = Arc<Message<(), ()>>;

/// What the chat thread tells the window.
enum Update {
    Add(ChatMessage),
    Replace {
        previous: ChatMessage,
        replacement: ChatMessage,
    },
    OpenUrl(String),
    Quit,
}

struct Messages;

impl ModerationMessages<(), ()> for Messages {
    fn timeout_stack_style(&self) -> TimeoutStackStyle {
        TimeoutStackStyle::DontStackBeyondUserMessage
    }

    fn timeout_message(&self, original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
        self.system_message(&original.message_text)
    }

    fn clear_chat_message(&self, original: &Message<(), ()>, _count: u32) -> Message<(), ()> {
        self.system_message(&original.message_text)
    }
}

impl ChannelMessages<(), ()> for Messages {
    fn system_message(&self, contents: &str) -> Message<(), ()> {
        let mut message = Message::new();
        message.message_text = contents.to_owned();
        message.elements.push(MessageElement::text(
            contents,
            Flags::TEXT,
            MessageColor::System,
            FontStyle::ChatMedium,
        ));
        message
    }
}

/// Emotes and images are only their names for now.
struct Names;

impl EmoteFactory<()> for Names {
    fn emote(&self, asset: &Arc<EmoteAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.clone(), ()))
    }

    fn badge(&self, asset: &Arc<BadgeAsset>) -> EmotePtr<()> {
        Arc::new(Emote::new(asset.name.clone(), ()))
    }

    fn split_emoji<'a>(&self, text: &'a str) -> Vec<WordPart<'a, ()>> {
        if text.is_empty() {
            Vec::new()
        } else {
            vec![WordPart::Text(text)]
        }
    }
}

impl ImageFactory<()> for Names {
    fn image(&self, _image: &LineImage) {}
}

struct Host {
    updates: UnboundedSender<Update>,
}

impl ChatHost<(), ()> for Host {
    fn time_of_day(&self, timestamp_ms: i64) -> TimeOfDay {
        let Ok(timestamp) = jiff::Timestamp::from_millisecond(timestamp_ms) else {
            return TimeOfDay::default();
        };
        let local = timestamp.to_zoned(jiff::tz::TimeZone::system());
        TimeOfDay {
            hour: local.hour().unsigned_abs(),
            minute: local.minute().unsigned_abs(),
            second: local.second().unsigned_abs(),
        }
    }

    fn nickname(&self, _nick: &str) -> Option<String> {
        None
    }

    fn check_highlights(
        &self,
        _message: &Message<(), ()>,
        _args: HighlightArgs,
    ) -> Option<Highlight> {
        None
    }
}

impl DggChatHost<(), ()> for Host {
    fn open_url(&self, url: &str) {
        // The window is gone only while shutting down.
        let _ = self.updates.send(Update::OpenUrl(url.to_owned()));
    }

    fn quit(&self) {
        let _ = self.updates.send(Update::Quit);
    }
}

fn notice(updates: &UnboundedSender<Update>, text: &str) {
    let _ = updates.send(Update::Add(Arc::new(Messages.system_message(text))));
}

/// The account of `DGG_LOGIN_KEY`, or the guest if there is none or it doesn't work.
async fn account(updates: &UnboundedSender<Update>) -> DggAccount {
    let key = std::env::var("DGG_LOGIN_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        notice(updates, "Reading as a guest. Set DGG_LOGIN_KEY to send.");
        return DggAccount::anonymous();
    }
    match verify_login_key(DggWebSocketConfig::default(), &key, VERIFY_TIMEOUT).await {
        Ok(data) => DggAccount::new(&data),
        Err(error) => {
            notice(updates, &format!("{error} Reading as a guest."));
            DggAccount::anonymous()
        }
    }
}

/// Runs the chat server until the window drops its end of `typed`.
async fn serve(mut typed: UnboundedReceiver<String>, updates: UnboundedSender<Update>) {
    let network = match NetworkClient::new() {
        Ok(network) => network,
        Err(error) => {
            notice(&updates, &format!("Could not set up HTTP: {error}"));
            return;
        }
    };
    let server = DggChatServer::new(
        SCROLLBACK,
        Arc::new(Messages),
        Arc::new(account(&updates).await),
        network,
        Arc::new(Names),
        Arc::new(Host {
            updates: updates.clone(),
        }),
    );
    let added = updates.clone();
    server.channel().channel().subscribe(move |event| {
        let update = match event {
            ChannelEvent::MessageAppended { message, .. } => Update::Add(message.clone()),
            ChannelEvent::MessageReplaced {
                previous,
                replacement,
                ..
            } => Update::Replace {
                previous: previous.clone(),
                replacement: replacement.clone(),
            },
            _ => return,
        };
        let _ = added.send(update);
    });
    let (socket, live_socket) = server.start();
    while let Some(line) = typed.recv().await {
        if line.trim() == "/reconnect" {
            server.channel().reconnect();
        } else {
            server.channel().send_message(&line);
        }
    }
    socket.stop();
    live_socket.stop();
}

fn connect(typed: UnboundedReceiver<String>, updates: UnboundedSender<Update>) {
    std::thread::spawn(move || {
        match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(serve(typed, updates)),
            Err(error) => notice(&updates, &format!("Could not start the chat: {error}")),
        }
    });
}

struct ChatWindow {
    view: Entity<ChannelView<(), ()>>,
    input: Entity<input::TextInput>,
    typed: UnboundedSender<String>,
}

impl ChatWindow {
    fn apply(&mut self, update: Update, cx: &mut Context<Self>) {
        match update {
            Update::Add(message) => self.view.update(cx, |view, cx| view.push(message, cx)),
            Update::Replace {
                previous,
                replacement,
            } => self
                .view
                .update(cx, |view, cx| view.replace(&previous, replacement, cx)),
            Update::OpenUrl(url) => {
                if url.starts_with("https://") {
                    cx.open_url(&url);
                }
            }
            Update::Quit => cx.quit(),
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "enter" {
            return;
        }
        let text = self.input.read(cx).content.clone();
        // Kept in the box if the chat thread is gone.
        if !text.is_empty() && self.typed.send(text.to_string()).is_ok() {
            self.input.update(cx, |input, cx| input.reset(window, cx));
        }
    }
}

impl Render for ChatWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x19_1919))
            .text_color(rgb(0xdd_dddd))
            .text_size(px(14.0))
            .line_height(px(18.0))
            .child(div().flex_1().overflow_hidden().child(self.view.clone()))
            .child(
                div()
                    .px_2()
                    .py(px(4.0))
                    .border_t_1()
                    .border_color(rgb(0x3c_3c3c))
                    .on_key_down(cx.listener(Self::key_down))
                    .child(self.input.clone()),
            )
    }
}

/// Opens the chat window, connects to destiny.gg and returns when the application quits.
pub fn run_chat() {
    gpui_platform::application().run(|cx: &mut App| {
        input::bind(cx);
        let bounds = Bounds::centered(None, size(px(500.0), px(700.0)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Dggerino".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let input = input::new("", "Send a message", "Chat message", cx);
            let focus = input.read(cx).focus_handle.clone();
            window.focus(&focus, cx);
            cx.new(|cx| {
                let view = cx.new(|_| {
                    let mut view = ChannelView::<(), ()>::new(
                        SCROLLBACK,
                        Theme::built_in("Dark"),
                        Box::new(NoImages),
                    );
                    view.set_flags(
                        Flags::TIMESTAMP
                            | Flags::USERNAME
                            | Flags::TEXT
                            | Flags::EMOTE_TEXT
                            | Flags::EMOJI_TEXT
                            | Flags::ALWAYS_SHOW,
                    );
                    view
                });
                let (typed, typed_lines) = unbounded_channel();
                let (updates, mut received) = unbounded_channel();
                connect(typed_lines, updates);
                cx.spawn(async move |this, cx| {
                    while let Some(update) = received.recv().await {
                        let applied = this.update(cx, |this: &mut ChatWindow, cx| {
                            this.apply(update, cx);
                        });
                        if applied.is_err() {
                            break;
                        }
                    }
                })
                .detach();
                ChatWindow { view, input, typed }
            })
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                tracing::error!(%error, "could not open the chat window");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
