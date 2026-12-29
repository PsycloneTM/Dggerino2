// SPDX-License-Identifier: MIT
//! A connection to Twitch's IRC server that reconnects by itself. Ported from
//! `src/providers/irc/IrcConnection2.{hpp,cpp}` and `TwitchIrcServer::initializeConnection`.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use chat_net::{NetworkStream, StreamConnector};
use chat_util::backoff::ExponentialBackoff;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};

use crate::IrcMessage;

/// The user name for connections without an account.
pub const ANONYMOUS_USERNAME: &str = "justinfan64537";

const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the IRC server is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IrcServerAddress {
    /// Host name (`CHATTERINO2_TWITCH_SERVER_HOST`).
    pub host: String,
    /// Port (`CHATTERINO2_TWITCH_SERVER_PORT`).
    pub port: u16,
    /// Whether to use TLS (`CHATTERINO2_TWITCH_SERVER_SECURE`).
    pub secure: bool,
}

impl Default for IrcServerAddress {
    fn default() -> Self {
        Self {
            host: "irc.chat.twitch.tv".to_owned(),
            port: 443,
            secure: true,
        }
    }
}

/// What a connection is used for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionType {
    /// Joins channels and receives their messages.
    Read,
    /// Sends messages.
    Write,
}

/// The user to log in as.
#[derive(Clone, PartialEq, Eq)]
pub struct IrcLogin {
    username: String,
    password: Option<String>,
}

impl IrcLogin {
    /// Logs in without an account.
    pub fn anonymous() -> Self {
        Self {
            username: ANONYMOUS_USERNAME.to_owned(),
            password: None,
        }
    }

    /// Logs in with an OAuth token, with or without its `oauth:` prefix.
    pub fn account(username: impl Into<String>, token: &str) -> Self {
        let token = token.strip_prefix("oauth:").unwrap_or(token);
        Self {
            username: username.into(),
            password: Some(format!("oauth:{token}")),
        }
    }
}

impl fmt::Debug for IrcLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IrcLogin")
            .field("username", &self.username)
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

/// Everything needed to open a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionSettings {
    /// The server.
    pub server: IrcServerAddress,
    /// What the connection is for.
    pub kind: ConnectionType,
    /// The user.
    pub login: IrcLogin,
}

impl ConnectionSettings {
    /// The lines that log in.
    fn registration(&self) -> String {
        let membership = match self.kind {
            // Enables JOIN, PART and NAMES.
            ConnectionType::Read => " twitch.tv/membership",
            ConnectionType::Write => "",
        };
        let user = one_line(&self.login.username);
        let password = self
            .login
            .password
            .as_deref()
            .map(|password| format!("PASS {}\r\n", one_line(password)))
            .unwrap_or_default();
        format!(
            "CAP REQ :twitch.tv/tags twitch.tv/commands{membership}\r\n\
             {password}NICK {user}\r\nUSER {user} 0 * :{user}\r\n"
        )
    }
}

/// Something that happened on a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionEvent {
    /// The server accepted the login. Channels can be joined now.
    Connected,
    /// The connection ended after [`ConnectionEvent::Connected`], for whatever reason.
    Disconnected,
    /// The connection failed or ended without being asked to. A reconnect is already scheduled.
    Lost {
        /// The server stopped answering.
        timed_out: bool,
    },
    /// The connection is still healthy.
    Heartbeat,
    /// The server sent a message.
    Message(IrcMessage),
    /// The connection broke before this line from [`IrcConnection::send_raw`] was known to be
    /// written. It isn't sent again, as part of it may have arrived.
    Unsent(String),
}

/// Delays of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionTiming {
    /// How often to check that the server still answers.
    pub ping_interval: Duration,
    /// The first reconnect delay. It doubles up to 16 times this.
    pub reconnect_delay: Duration,
    /// How long connecting and logging in may take.
    pub connect_timeout: Duration,
}

impl Default for ConnectionTiming {
    fn default() -> Self {
        Self {
            ping_interval: Duration::from_secs(5),
            reconnect_delay: Duration::from_secs(1),
            connect_timeout: Duration::from_secs(30),
        }
    }
}

enum Command {
    Open(Box<ConnectionSettings>),
    Close,
    Send(String),
}

/// Handle to a connection task. Dropping it closes the connection.
#[derive(Debug)]
pub struct IrcConnection {
    commands: mpsc::UnboundedSender<Command>,
    connected: Arc<AtomicBool>,
}

impl IrcConnection {
    /// Starts the task, which waits for [`IrcConnection::open`]. Needs a Tokio runtime.
    ///
    /// `version` is the app version sent in pings.
    pub fn spawn(
        connector: StreamConnector,
        timing: ConnectionTiming,
        version: &str,
    ) -> (Self, mpsc::UnboundedReceiver<ConnectionEvent>) {
        let (commands, command_rx) = mpsc::unbounded_channel();
        let (events, event_rx) = mpsc::unbounded_channel();
        let connected = Arc::new(AtomicBool::new(false));
        let task = Task {
            connector,
            timing,
            ping_payload: format!("chatterino/{version}"),
            commands: command_rx,
            events,
            connected: connected.clone(),
            backoff: ExponentialBackoff::new(timing.reconnect_delay),
        };
        tokio::spawn(task.run());
        (
            Self {
                commands,
                connected,
            },
            event_rx,
        )
    }

    /// Connects now. An open connection is closed first, and a scheduled reconnect is replaced.
    pub fn open(&self, settings: ConnectionSettings) {
        // Sending fails only if the runtime is shutting down.
        let _ = self.commands.send(Command::Open(Box::new(settings)));
    }

    /// Disconnects and stays disconnected until [`IrcConnection::open`].
    pub fn close(&self) {
        let _ = self.commands.send(Command::Close);
    }

    /// Whether the server has accepted the login.
    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    /// Sends one line. Returns `false` and drops it if not connected. If the connection breaks
    /// before the line is written, [`ConnectionEvent::Unsent`] follows. Line breaks become spaces,
    /// so text can't smuggle in a second command.
    pub fn send_raw(&self, line: &str) -> bool {
        self.is_connected() && self.commands.send(Command::Send(one_line(line))).is_ok()
    }
}

fn one_line(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
}

/// Why a session ended.
enum End {
    /// Another connection was asked for.
    Reopen(Box<ConnectionSettings>),
    /// It was asked to close.
    Closed,
    /// The handle is gone.
    Dropped,
    Lost {
        timed_out: bool,
    },
}

struct Task {
    connector: StreamConnector,
    timing: ConnectionTiming,
    ping_payload: String,
    commands: mpsc::UnboundedReceiver<Command>,
    events: mpsc::UnboundedSender<ConnectionEvent>,
    connected: Arc<AtomicBool>,
    /// 1, 2, 4, 8 and then always 16 times the first delay.
    backoff: ExponentialBackoff<5>,
}

impl Task {
    async fn run(mut self) {
        let mut target: Option<Box<ConnectionSettings>> = None;
        let mut delay = None;
        loop {
            let end = match (&target, delay.take()) {
                (None, _) => wait_for_control(&mut self.commands, &self.events).await,
                (Some(settings), None) => {
                    let settings = settings.clone();
                    self.session(&settings).await
                }
                (Some(_), Some(delay)) => tokio::select! {
                    end = wait_for_control(&mut self.commands, &self.events) => end,
                    () = tokio::time::sleep(delay) => continue,
                },
            };
            if self.connected.swap(false, Ordering::AcqRel) {
                self.emit(ConnectionEvent::Disconnected);
            }
            match end {
                End::Reopen(settings) => target = Some(settings),
                End::Closed => target = None,
                End::Dropped => return,
                End::Lost { timed_out } => {
                    let next = self.backoff.next_delay();
                    tracing::debug!(timed_out, delay = ?next, "connection lost, reconnecting");
                    delay = Some(next);
                    self.emit(ConnectionEvent::Lost { timed_out });
                }
            }
        }
    }

    fn emit(&self, event: ConnectionEvent) {
        // Nobody may be listening any more, for example while the app closes.
        let _ = self.events.send(event);
    }

    /// Connects, logs in and handles the connection until it ends.
    async fn session(&mut self, settings: &ConnectionSettings) -> End {
        let deadline = Instant::now() + self.timing.connect_timeout;
        let server = &settings.server;
        tracing::debug!(host = server.host, kind = ?settings.kind, "connecting");
        let connecting = self
            .connector
            .connect(&server.host, server.port, server.secure);
        let stream = tokio::select! {
            end = wait_for_control(&mut self.commands, &self.events) => return end,
            result = tokio::time::timeout_at(deadline, connecting) => match result {
                Ok(Ok(stream)) => stream,
                Ok(Err(error)) => {
                    tracing::debug!(%error, "connection error");
                    return End::Lost { timed_out: false };
                }
                Err(_) => return End::Lost { timed_out: false },
            },
        };

        let (read, mut write) = tokio::io::split(stream);
        let end = self.talk(settings, read, &mut write, deadline).await;
        if !matches!(end, End::Lost { .. }) {
            let _ = tokio::time::timeout(Duration::from_secs(1), write.shutdown()).await;
        }
        end
    }

    async fn talk(
        &mut self,
        settings: &ConnectionSettings,
        read: ReadHalf<Box<dyn NetworkStream>>,
        write: &mut WriteHalf<Box<dyn NetworkStream>>,
        deadline: Instant,
    ) -> End {
        const LOST: End = End::Lost { timed_out: false };

        if !write_text(write, &settings.registration()).await {
            return LOST;
        }

        let mut read = BufReader::new(read);
        let mut line = Vec::new();
        let mut registered = false;
        let mut received_recently = false;
        let mut waiting_for_pong = false;
        let mut last_ping = SystemTime::now();
        let mut ping = tokio::time::interval(self.timing.ping_interval);
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                command = self.commands.recv() => match command {
                    None => return End::Dropped,
                    Some(Command::Close) => return End::Closed,
                    Some(Command::Open(settings)) => return End::Reopen(settings),
                    Some(Command::Send(text)) => {
                        if !registered {
                            self.emit(ConnectionEvent::Unsent(text));
                        } else if !write_text(write, &format!("{text}\r\n")).await {
                            self.emit(ConnectionEvent::Unsent(text));
                            return LOST;
                        }
                    }
                },
                // Cancel safe: a partly read line stays in `line`.
                result = read.read_until(b'\n', &mut line) => {
                    if !matches!(result, Ok(1..)) {
                        return LOST;
                    }
                    let parsed = IrcMessage::parse(&String::from_utf8_lossy(&line));
                    line.clear();
                    let Ok(message) = parsed else { continue };
                    received_recently = true;

                    let reply = match message.command.as_str() {
                        "PING" => Some(format!("PONG :{}\r\n", message.param(0))),
                        "CAP" if !registered && matches!(message.param(1), "ACK" | "NAK") => {
                            Some("CAP END\r\n".to_owned())
                        }
                        "001" if !registered => {
                            registered = true;
                            ping.reset();
                            last_ping = SystemTime::now();
                            self.connected.store(true, Ordering::Release);
                            self.emit(ConnectionEvent::Connected);
                            None
                        }
                        // MOTD: the login worked, so the next reconnect may be quick again.
                        "372" => {
                            self.backoff.reset();
                            None
                        }
                        "PONG" if message.params.last() == Some(&self.ping_payload) => {
                            waiting_for_pong = false;
                            None
                        }
                        _ => None,
                    };
                    self.emit(ConnectionEvent::Message(message));
                    if let Some(reply) = reply && !write_text(write, &reply).await {
                        return LOST;
                    }
                }
                () = tokio::time::sleep_until(deadline), if !registered => return LOST,
                _ = ping.tick(), if registered => {
                    if received_recently {
                        received_recently = false;
                        waiting_for_pong = false;
                        // A late check means that the computer slept, so the connection may be dead.
                        let now = SystemTime::now();
                        let elapsed = now.duration_since(last_ping).unwrap_or_default();
                        if elapsed < 3 * self.timing.ping_interval {
                            self.emit(ConnectionEvent::Heartbeat);
                        }
                        last_ping = now;
                    } else if waiting_for_pong {
                        return End::Lost { timed_out: true };
                    } else {
                        let text = format!("PING {}\r\n", self.ping_payload);
                        if !write_text(write, &text).await {
                            return LOST;
                        }
                        waiting_for_pong = true;
                    }
                }
            }
        }
    }
}

/// Waits for anything but a line to send, which is given back while there is no connection.
async fn wait_for_control(
    commands: &mut mpsc::UnboundedReceiver<Command>,
    events: &mpsc::UnboundedSender<ConnectionEvent>,
) -> End {
    loop {
        match commands.recv().await {
            None => return End::Dropped,
            Some(Command::Close) => return End::Closed,
            Some(Command::Open(settings)) => return End::Reopen(settings),
            Some(Command::Send(text)) => {
                // Fails only if nobody listens any more.
                let _ = events.send(ConnectionEvent::Unsent(text));
            }
        }
    }
}

/// Writes text; `false` means that the connection is broken.
async fn write_text(write: &mut WriteHalf<Box<dyn NetworkStream>>, text: &str) -> bool {
    let writing = async {
        write.write_all(text.as_bytes()).await?;
        write.flush().await
    };
    matches!(
        tokio::time::timeout(WRITE_TIMEOUT, writing).await,
        Ok(Ok(()))
    )
}
