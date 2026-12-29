// SPDX-License-Identifier: MIT
//! The connection to Kick's chat: looks channels up, keeps one socket for all their chatrooms,
//! and connects again when it drops (`KickChatServer`, `KickPusherManager`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use chat_net::{
    NetworkClient, WebSocketHandle, WebSocketListener, WebSocketOptions, WebSocketPool,
};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;
use url::Url;

use crate::api::{self, ChannelInfo};
use crate::socket::{self, Frame};

/// How long the server may stay quiet before it is pinged (`MAX_HEARTBEAT_INTERVAL`).
const HEARTBEAT: Duration = Duration::from_secs(20);
/// How often channels are looked up again, for their streams.
const REFRESH: Duration = Duration::from_secs(60);
/// The longest wait before connecting again.
const MAX_RETRY: Duration = Duration::from_secs(30);

/// What the application asks of the connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Show this channel's chat.
    Join(String),
    /// Stop showing it.
    Leave(String),
}

/// What the connection reports. `slug` is the one of [`Command::Join`].
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The channel was looked up. Sent again as it is looked up again.
    Found {
        /// The channel asked for.
        slug: String,
        /// What it is.
        info: ChannelInfo,
    },
    /// Its messages now arrive.
    Joined {
        /// The channel.
        slug: String,
    },
    /// The channel could not be looked up.
    NotFound {
        /// The channel.
        slug: String,
        /// Why, for the user.
        reason: String,
    },
    /// Something happened in its chat: `ChatMessageEvent`, `UserBannedEvent`, ...
    Chat {
        /// The channel.
        slug: String,
        /// The event's name.
        name: String,
        /// Its contents.
        data: Value,
    },
    /// The socket closed; it is being opened again.
    Lost,
}

/// Where Kick is.
#[derive(Debug, Clone)]
pub struct Config {
    /// The chat socket.
    pub socket: Url,
    /// The address of the channel descriptions, without a trailing `/`.
    pub channels: String,
}

impl Config {
    /// kick.com.
    ///
    /// # Errors
    /// Never, as long as [`socket::URL`] is an address.
    pub fn kick() -> Result<Self, url::ParseError> {
        Ok(Self {
            socket: Url::parse(socket::URL)?,
            channels: api::CHANNELS.to_owned(),
        })
    }
}

enum Socket {
    Open,
    Text(Vec<u8>),
    Closed,
}

/// Passes on what one socket does, marked with its number so that an old one is not heard.
struct Listener {
    number: u64,
    sender: UnboundedSender<(u64, Socket)>,
}

impl WebSocketListener for Listener {
    fn on_open(&self) {
        let _ = self.sender.send((self.number, Socket::Open));
    }

    fn on_text_message(&self, data: &[u8]) {
        let _ = self.sender.send((self.number, Socket::Text(data.to_vec())));
    }

    fn on_binary_message(&self, _data: &[u8]) {}

    fn on_close(&self) {
        let _ = self.sender.send((self.number, Socket::Closed));
    }
}

/// A channel somebody wants to see.
#[derive(Default)]
struct Wanted {
    /// `None` until it has been looked up.
    chatroom_id: Option<u64>,
}

async fn look_up(network: NetworkClient, url: String) -> Result<ChannelInfo, String> {
    let result = network.get(&url).await.map_err(|error| error.to_string())?;
    if !result.is_success() {
        return Err(match result.status() {
            Some(404) => "No such Kick channel.".to_owned(),
            Some(status) => format!("kick.com answered {status}."),
            None => "kick.com could not be reached.".to_owned(),
        });
    }
    let text = String::from_utf8_lossy(result.get_data());
    api::parse_channel(&text).map_err(|error| format!("Unexpected answer from kick.com: {error}"))
}

fn send(handle: Option<&WebSocketHandle>, frame: &str) {
    // a socket that can't take it is closing, and the next one subscribes again
    if let Some(handle) = handle {
        let _ = handle.send_text(frame.as_bytes());
    }
}

/// Looks `slug` up on a task of its own.
fn ask(
    network: &NetworkClient,
    channels: &str,
    slug: String,
    answered: &UnboundedSender<(String, Result<ChannelInfo, String>)>,
) {
    let network = network.clone();
    let url = format!("{channels}/{}", api::clean_slug(&slug));
    let answered = answered.clone();
    tokio::spawn(async move {
        let answer = look_up(network, url).await;
        let _ = answered.send((slug, answer));
    });
}

/// Serves `commands` until their sender is dropped. There is a socket only while a channel that
/// was found is wanted. Must run on a Tokio runtime.
pub async fn run(
    config: Config,
    network: NetworkClient,
    mut commands: UnboundedReceiver<Command>,
    report: impl Fn(Event) + Send,
) {
    let pool = WebSocketPool::new("kick");
    let (heard, mut socket_events) = unbounded_channel();
    let (answered, mut answers) = unbounded_channel();
    let mut wanted: HashMap<String, Wanted> = HashMap::new();
    let mut handle: Option<WebSocketHandle> = None;
    let mut number = 0;
    let mut open = false;
    let mut retry = Duration::from_secs(1);
    let mut retry_at: Option<Instant> = None;
    let mut heard_at = Instant::now();
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    let mut refresh = tokio::time::interval_at(Instant::now() + REFRESH, REFRESH);
    loop {
        let needed = wanted.values().any(|wanted| wanted.chatroom_id.is_some());
        if !needed {
            if let Some(handle) = handle.take() {
                handle.close();
            }
            open = false;
            retry_at = None;
        } else if handle.is_none() && retry_at.is_none_or(|at| at <= Instant::now()) {
            number += 1;
            retry_at = None;
            heard_at = Instant::now();
            let listener = Arc::new(Listener {
                number,
                sender: heard.clone(),
            });
            let options = WebSocketOptions {
                url: config.socket.clone(),
                headers: Vec::new(),
            };
            handle = Some(pool.create_socket(options, listener));
        }
        let wake = retry_at.unwrap_or_else(|| Instant::now() + HEARTBEAT);
        tokio::select! {
            command = commands.recv() => match command {
                None => break,
                Some(Command::Join(slug)) => {
                    if !wanted.contains_key(&slug) {
                        wanted.insert(slug.clone(), Wanted::default());
                        ask(&network, &config.channels, slug, &answered);
                    }
                }
                Some(Command::Leave(slug)) => {
                    let room = wanted.remove(&slug).and_then(|wanted| wanted.chatroom_id);
                    if let Some(room) = room.filter(|_| open) {
                        send(handle.as_ref(), &socket::unsubscribe(&socket::chatroom_channel(room)));
                    }
                }
            },
            Some((slug, answer)) = answers.recv() => {
                // it may have been left while it was looked up
                let Some(channel) = wanted.get_mut(&slug) else { continue };
                match answer {
                    // looked up again, for its stream
                    Ok(info) if channel.chatroom_id.is_some() => {
                        report(Event::Found { slug, info });
                    }
                    // the chat goes on without
                    Err(_) if channel.chatroom_id.is_some() => {}
                    Ok(info) => {
                        channel.chatroom_id = Some(info.chatroom_id);
                        if open {
                            let frame = socket::subscribe(&socket::chatroom_channel(info.chatroom_id));
                            send(handle.as_ref(), &frame);
                        }
                        report(Event::Found { slug, info });
                    }
                    Err(reason) => {
                        // forgotten, so that asking again looks it up again
                        wanted.remove(&slug);
                        report(Event::NotFound { slug, reason });
                    }
                }
            }
            Some((from, event)) = socket_events.recv() => {
                if from != number || handle.is_none() {
                    continue;
                }
                match event {
                    Socket::Open => {
                        open = true;
                        heard_at = Instant::now();
                        for room in wanted.values().filter_map(|wanted| wanted.chatroom_id) {
                            let frame = socket::subscribe(&socket::chatroom_channel(room));
                            send(handle.as_ref(), &frame);
                        }
                    }
                    Socket::Text(data) => {
                        heard_at = Instant::now();
                        let slug_of = |id: u64| {
                            wanted
                                .iter()
                                .find(|(_, wanted)| wanted.chatroom_id == Some(id))
                                .map(|(slug, _)| slug.clone())
                        };
                        match socket::parse(&String::from_utf8_lossy(&data)) {
                            Frame::Joined { chatroom_id } => {
                                retry = Duration::from_secs(1);
                                if let Some(slug) = slug_of(chatroom_id) {
                                    report(Event::Joined { slug });
                                }
                            }
                            Frame::Event { id, name, data } => {
                                if let Some(slug) = slug_of(id) {
                                    report(Event::Chat { slug, name, data });
                                }
                            }
                            _ => {}
                        }
                    }
                    Socket::Closed => {
                        handle = None;
                        open = false;
                        retry_at = Some(Instant::now() + retry);
                        retry = (retry * 2).min(MAX_RETRY);
                        report(Event::Lost);
                    }
                }
            }
            _ = heartbeat.tick(), if open => {
                // a ping went unanswered for longer than the server may take
                if heard_at.elapsed() > HEARTBEAT * 2 {
                    if let Some(old) = handle.take() {
                        old.close();
                    }
                    open = false;
                    report(Event::Lost);
                } else {
                    send(handle.as_ref(), socket::PING);
                }
            }
            () = tokio::time::sleep_until(wake), if retry_at.is_some() => {}
            _ = refresh.tick() => {
                for (slug, channel) in &wanted {
                    if channel.chatroom_id.is_some() {
                        ask(&network, &config.channels, slug.clone(), &answered);
                    }
                }
            }
        }
    }
    if let Some(handle) = handle {
        handle.close();
    }
}
