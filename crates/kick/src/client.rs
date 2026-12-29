// SPDX-License-Identifier: MIT
//! The connection to Kick's chat: looks channels up, keeps one socket for all their chatrooms,
//! and connects again when it drops (`KickChatServer`, `KickPusherManager`).

use std::collections::{HashMap, HashSet};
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
use crate::socket::{self, Frame, Source};
use crate::user;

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
    /// Find out about a user, for their card.
    Describe {
        /// Comes back with every answer.
        card: u64,
        /// The user's name.
        user: String,
        /// The channel that the card is about.
        slug: String,
    },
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
    /// Kick refused the subscription that carries its messages.
    Refused {
        /// The channel.
        slug: String,
        /// Whether it is asked for again.
        retrying: bool,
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
    /// The emotes that everybody may use, as id and name.
    Emotes(Vec<(String, String)>),
    /// Something about the user of [`Command::Describe`].
    User {
        /// The number given there.
        card: u64,
        /// What was learned.
        fact: user::Fact,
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
    /// The list of emotes that everybody may use.
    pub emotes: String,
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
            emotes: api::EMOTES.to_owned(),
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
struct Wanted {
    /// Which join this is, so that an earlier one's lookup isn't taken for its own.
    join: u64,
    /// The chatroom and the channel; `None` until it has been looked up.
    ids: Option<(u64, u64)>,
}

/// A subscription still to be made on this socket: one the server refused, or one the socket
/// didn't take.
struct Refusal {
    /// The chatroom and channel it is for.
    ids: (u64, u64),
    /// The wait before the latest or next try, which doubles.
    wait: Duration,
    /// When to ask again; `None` while the answer is awaited, or for good.
    again_at: Option<Instant>,
    /// Asking again can't help.
    for_good: bool,
    /// Whether the server has refused it, rather than never heard it.
    said: bool,
}

/// Whether a refusal with this status stays one: a fault of the request, not of the moment.
fn for_good(status: Option<u64>) -> bool {
    status.is_some_and(|status| (400..500).contains(&status) && status != 408 && status != 429)
}

/// Describes the channel called `name`. `channels` is as in [`Config`].
pub(crate) async fn look_up(
    network: &NetworkClient,
    channels: &str,
    name: &str,
) -> Result<ChannelInfo, String> {
    let slug = api::clean_slug(name);
    let mut result = network
        .get(&format!("{channels}/{slug}"))
        .await
        .map_err(|error| error.to_string())?;
    // `some_user` may be found as `some-user` only (`autoSlugify`)
    if result.status() == Some(404) && slug.contains('_') {
        let url = format!("{channels}/{}", slug.replace('_', "-"));
        result = network.get(&url).await.map_err(|error| error.to_string())?;
    }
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

async fn emotes(network: NetworkClient, url: String) -> Option<Vec<(String, String)>> {
    let result = network.get(&url).await.ok()?;
    let list = result.is_success().then(|| result.get_data())?;
    api::parse_emotes(&String::from_utf8_lossy(list))
}

/// False if the socket didn't take it: it is closing, or too much is waiting to go out.
fn send(handle: Option<&WebSocketHandle>, frame: &str) -> bool {
    handle.is_some_and(|handle| handle.send_text(frame.as_bytes()).is_ok())
}

/// Asks for all of a chat. What the socket doesn't take is kept, to be asked for again.
fn ask_for(
    refused: &mut HashMap<String, Refusal>,
    ids: (u64, u64),
    now: Instant,
    mut send: impl FnMut(&str) -> bool,
) {
    for channel in socket::channels(ids.0, ids.1) {
        if !send(&socket::subscribe(&channel)) {
            let wait = Duration::from_secs(1);
            let again_at = Some(now + wait);
            let kept = Refusal {
                ids,
                wait,
                again_at,
                for_good: false,
                said: false,
            };
            refused.insert(channel, kept);
        }
    }
}

/// Asks again for what is due. One the socket doesn't take stays due, a little later.
fn ask_again(
    refused: &mut HashMap<String, Refusal>,
    now: Instant,
    mut send: impl FnMut(&str) -> bool,
) {
    for (channel, refusal) in refused {
        if refusal.again_at.is_some_and(|at| at <= now) {
            let sent = send(&socket::subscribe(channel));
            refusal.again_at = (!sent).then(|| now + Duration::from_secs(1));
        }
    }
}

fn subscribe(
    handle: Option<&WebSocketHandle>,
    refused: &mut HashMap<String, Refusal>,
    ids: (u64, u64),
) {
    ask_for(refused, ids, Instant::now(), |frame| send(handle, frame));
}

/// Looks `slug` up on a task of its own.
fn ask(
    network: &NetworkClient,
    channels: &str,
    slug: String,
    join: u64,
    answered: &UnboundedSender<(String, u64, Result<ChannelInfo, String>)>,
) {
    let network = network.clone();
    let channels = channels.to_owned();
    let answered = answered.clone();
    tokio::spawn(async move {
        let answer = look_up(&network, &channels, &slug).await;
        let _ = answered.send((slug, join, answer));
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
    let (listed, mut emote_lists) = unbounded_channel();
    let (learned, mut facts) = unbounded_channel();
    // by the name asked for: two names can be one channel, which is subscribed to once
    let mut wanted: HashMap<String, Wanted> = HashMap::new();
    // the chatrooms the server has acknowledged on this socket
    let mut joined: HashSet<u64> = HashSet::new();
    // counts the joins, to number them
    let mut joins = 0;
    // by the name of the socket channel it was refused for
    let mut refused: HashMap<String, Refusal> = HashMap::new();
    // asked for with the first channel, and again until there is an answer
    let (mut emotes_known, mut emotes_asked) = (false, false);
    let mut handle: Option<WebSocketHandle> = None;
    let mut number = 0;
    let mut open = false;
    let mut retry = Duration::from_secs(1);
    let mut retry_at: Option<Instant> = None;
    let mut heard_at = Instant::now();
    let mut heartbeat = tokio::time::interval(HEARTBEAT);
    let mut refresh = tokio::time::interval_at(Instant::now() + REFRESH, REFRESH);
    loop {
        let needed = wanted.values().any(|wanted| wanted.ids.is_some());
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
        let again_at = refused
            .values()
            .filter_map(|refusal| refusal.again_at)
            .min();
        tokio::select! {
            command = commands.recv() => match command {
                None => break,
                Some(Command::Join(slug)) => {
                    if !wanted.contains_key(&slug) {
                        joins += 1;
                        wanted.insert(slug.clone(), Wanted { join: joins, ids: None });
                        ask(&network, &config.channels, slug, joins, &answered);
                    }
                    if !emotes_known && !emotes_asked {
                        emotes_asked = true;
                        let list = emotes(network.clone(), config.emotes.clone());
                        let listed = listed.clone();
                        tokio::spawn(async move {
                            let _ = listed.send(list.await);
                        });
                    }
                }
                Some(Command::Describe { card, user, slug }) => {
                    let (network, channels) = (network.clone(), config.channels.clone());
                    let learned = learned.clone();
                    tokio::spawn(async move {
                        let tell = |fact| {
                            let _ = learned.send((card, fact));
                        };
                        user::describe(&network, &channels, &user, &slug, tell).await;
                    });
                }
                Some(Command::Leave(slug)) => {
                    let ids = wanted.remove(&slug).and_then(|wanted| wanted.ids);
                    // only the last name of a channel ends its subscription
                    let last = |ids: &(u64, u64)| !wanted.values().any(|other| other.ids == Some(*ids));
                    if let Some((chatroom, channel)) = ids.filter(last) {
                        joined.remove(&chatroom);
                        refused.retain(|_, refusal| refusal.ids != (chatroom, channel));
                        if open {
                            for channel in socket::channels(chatroom, channel) {
                                send(handle.as_ref(), &socket::unsubscribe(&channel));
                            }
                        }
                    }
                }
            },
            Some((card, fact)) = facts.recv() => report(Event::User { card, fact }),
            Some(list) = emote_lists.recv() => {
                emotes_asked = false;
                if let Some(list) = list {
                    emotes_known = true;
                    report(Event::Emotes(list));
                }
            }
            Some((slug, join, answer)) = answers.recv() => {
                // it may have been left while it was looked up, and even joined again
                let channel = wanted.get_mut(&slug).filter(|channel| channel.join == join);
                let Some(channel) = channel else { continue };
                match answer {
                    // looked up again, for its stream
                    Ok(info) if channel.ids.is_some() => {
                        report(Event::Found { slug, info });
                    }
                    // the chat goes on without
                    Err(_) if channel.ids.is_some() => {}
                    Ok(info) => {
                        let ids = (info.chatroom_id, info.channel_id);
                        channel.ids = Some(ids);
                        let first = wanted.values().filter(|other| other.ids == Some(ids)).count() == 1;
                        if open && first {
                            subscribe(handle.as_ref(), &mut refused, ids);
                        }
                        report(Event::Found { slug: slug.clone(), info });
                        if open
                            && let Some(refusal) = refused.get(&socket::chatroom_channel(ids.0))
                            && refusal.said
                        {
                            let retrying = !refusal.for_good;
                            report(Event::Refused { slug: slug.clone(), retrying });
                        }
                        // the server has answered for this chatroom under another name already
                        if open && joined.contains(&ids.0) {
                            report(Event::Joined { slug });
                        }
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
                        joined.clear();
                        refused.clear();
                        let ids = wanted.values().filter_map(|wanted| wanted.ids);
                        for ids in ids.collect::<HashSet<_>>() {
                            subscribe(handle.as_ref(), &mut refused, ids);
                        }
                    }
                    Socket::Text(data) => {
                        heard_at = Instant::now();
                        let slugs_of = |source: Source| {
                            wanted
                                .iter()
                                .filter(move |(_, wanted)| match (wanted.ids, source) {
                                    (Some((room, _)), Source::Chatroom(id)) => room == id,
                                    (Some((_, channel)), Source::Channel(id)) => channel == id,
                                    (None, _) => false,
                                })
                                .map(|(slug, _)| slug.clone())
                        };
                        match socket::parse(&String::from_utf8_lossy(&data)) {
                            Frame::Joined { chatroom_id } => {
                                retry = Duration::from_secs(1);
                                joined.insert(chatroom_id);
                                refused.remove(&socket::chatroom_channel(chatroom_id));
                                for slug in slugs_of(Source::Chatroom(chatroom_id)) {
                                    report(Event::Joined { slug });
                                }
                            }
                            Frame::Event { source, name, data } => {
                                for slug in slugs_of(source) {
                                    let (name, data) = (name.clone(), data.clone());
                                    report(Event::Chat { slug, name, data });
                                }
                            }
                            Frame::SubscriptionError { channel, status } => {
                                let ids = wanted.values().filter_map(|wanted| wanted.ids).find(
                                    |&(room, id)| socket::channels(room, id).contains(&channel),
                                );
                                // it may have been left in the meantime
                                let Some(ids) = ids else { continue };
                                let for_good = for_good(status);
                                let before = refused.get(&channel).filter(|before| before.said);
                                // said once, and again only if it has become hopeless
                                let news = before.is_none_or(|before| for_good && !before.for_good);
                                let wait = before.map_or(Duration::from_secs(1), |before| {
                                    (before.wait * 2).min(MAX_RETRY)
                                });
                                let messages = channel == socket::chatroom_channel(ids.0);
                                let again_at = (!for_good).then(|| Instant::now() + wait);
                                let kept = Refusal { ids, wait, again_at, for_good, said: true };
                                refused.insert(channel, kept);
                                // the chat is there without the other channels
                                if messages {
                                    joined.remove(&ids.0);
                                }
                                if messages && news {
                                    for slug in slugs_of(Source::Chatroom(ids.0)) {
                                        report(Event::Refused { slug, retrying: !for_good });
                                    }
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
            () = tokio::time::sleep_until(again_at.unwrap_or_else(Instant::now)),
                if open && again_at.is_some() =>
            {
                ask_again(&mut refused, Instant::now(), |frame| send(handle.as_ref(), frame));
            }
            _ = refresh.tick() => {
                for (slug, channel) in &wanted {
                    if channel.ids.is_some() {
                        ask(&network, &config.channels, slug.clone(), channel.join, &answered);
                    }
                }
            }
        }
    }
    if let Some(handle) = handle {
        handle.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_retry_the_socket_does_not_take_stays_due() {
        let now = Instant::now();
        let refusal = Refusal {
            ids: (22, 11),
            wait: Duration::from_secs(1),
            again_at: Some(now),
            for_good: false,
            said: true,
        };
        let mut refused = HashMap::from([("chatrooms.22.v2".to_owned(), refusal)]);
        ask_again(&mut refused, now, |_| false);
        let later = refused["chatrooms.22.v2"].again_at.expect("still due");
        assert!(later > now);

        let mut sent = Vec::new();
        ask_again(&mut refused, later, |frame| {
            sent.push(frame.to_owned());
            true
        });
        assert_eq!(sent, [socket::subscribe("chatrooms.22.v2")]);
        assert_eq!(refused["chatrooms.22.v2"].again_at, None);
    }

    #[test]
    fn a_first_subscription_the_socket_does_not_take_is_kept() {
        let now = Instant::now();
        let mut refused = HashMap::new();
        let mut room = 2;
        ask_for(&mut refused, (22, 11), now, |_| {
            let taken = room > 0;
            room -= i32::from(taken);
            taken
        });
        assert_eq!(refused.len(), 4);

        let mut sent = 0;
        ask_again(&mut refused, now + Duration::from_secs(1), |_| {
            sent += 1;
            true
        });
        assert_eq!(sent, 4);
        assert!(refused.values().all(|kept| kept.again_at.is_none()));
    }
}
