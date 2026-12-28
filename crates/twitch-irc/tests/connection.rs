// SPDX-License-Identifier: MIT
//! The IRC connection against a local server.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use chat_net::StreamConnector;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedReceiver;
use twitch_irc::connection::{
    ConnectionEvent, ConnectionSettings, ConnectionTiming, ConnectionType, IrcConnection, IrcLogin,
    IrcServerAddress,
};

const LONG: Duration = Duration::from_secs(20);

fn timing() -> ConnectionTiming {
    ConnectionTiming {
        // Long enough that no test sees a ping unless it asks for one.
        ping_interval: LONG,
        reconnect_delay: Duration::from_millis(20),
        connect_timeout: LONG,
    }
}

struct Server(TcpListener);

impl Server {
    async fn new() -> Self {
        Self(TcpListener::bind("127.0.0.1:0").await.unwrap())
    }

    fn settings(&self, kind: ConnectionType, login: IrcLogin) -> ConnectionSettings {
        ConnectionSettings {
            server: IrcServerAddress {
                host: "127.0.0.1".to_owned(),
                port: self.0.local_addr().unwrap().port(),
                secure: false,
            },
            kind,
            login,
        }
    }

    fn anonymous(&self) -> ConnectionSettings {
        self.settings(ConnectionType::Read, IrcLogin::anonymous())
    }

    async fn accept(&self) -> Client {
        let accepted = tokio::time::timeout(LONG, self.0.accept()).await;
        Client(BufReader::new(accepted.unwrap().unwrap().0))
    }

    /// Accepts a client and lets it log in.
    async fn accept_login(&self) -> Client {
        let mut client = self.accept().await;
        while !client.line().await.starts_with("USER ") {}
        client.send(":tmi.twitch.tv 001 me :Welcome, GLHF!").await;
        client
    }
}

struct Client(BufReader<TcpStream>);

impl Client {
    async fn line(&mut self) -> String {
        let mut line = String::new();
        tokio::time::timeout(LONG, self.0.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        line.trim_end().to_owned()
    }

    async fn send(&mut self, line: &str) {
        let line = format!("{line}\r\n");
        self.0.get_mut().write_all(line.as_bytes()).await.unwrap();
    }
}

/// The next event that is not a message.
async fn state(events: &mut UnboundedReceiver<ConnectionEvent>) -> ConnectionEvent {
    loop {
        let event = tokio::time::timeout(LONG, events.recv()).await;
        match event.unwrap().unwrap() {
            ConnectionEvent::Message(_) => {}
            event => return event,
        }
    }
}

const LOST: ConnectionEvent = ConnectionEvent::Lost { timed_out: false };

#[tokio::test]
async fn logs_in_and_exchanges_messages() {
    let server = Server::new().await;
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), timing(), "1.0");
    assert!(!connection.send_raw("JOIN #early"));
    connection.open(server.settings(ConnectionType::Write, IrcLogin::account("me", "secret")));

    let mut client = server.accept().await;
    assert_eq!(
        client.line().await,
        "CAP REQ :twitch.tv/tags twitch.tv/commands"
    );
    assert_eq!(client.line().await, "PASS oauth:secret");
    assert_eq!(client.line().await, "NICK me");
    assert_eq!(client.line().await, "USER me 0 * :me");
    client
        .send(":tmi.twitch.tv CAP * ACK :twitch.tv/tags twitch.tv/commands")
        .await;
    assert_eq!(client.line().await, "CAP END");
    assert!(!connection.is_connected());
    client.send(":tmi.twitch.tv 001 me :Welcome, GLHF!").await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
    assert!(connection.is_connected());

    client.send("PING :tmi.twitch.tv").await;
    assert_eq!(client.line().await, "PONG :tmi.twitch.tv");

    assert!(connection.send_raw("PRIVMSG #c :hi\r\nQUIT"));
    assert_eq!(client.line().await, "PRIVMSG #c :hi  QUIT");

    client.send(":a!a@a PRIVMSG #c :hey 😂").await;
    loop {
        if let ConnectionEvent::Message(message) = events.recv().await.unwrap()
            && message.command == "PRIVMSG"
        {
            assert_eq!(message.content(), "hey 😂");
            break;
        }
    }

    connection.close();
    assert_eq!(state(&mut events).await, ConnectionEvent::Disconnected);
    assert!(!connection.is_connected());
    assert_eq!(client.line().await, "");
}

#[tokio::test]
async fn anonymous_read_connection() {
    let server = Server::new().await;
    let (connection, _events) = IrcConnection::spawn(StreamConnector::direct(), timing(), "1.0");
    connection.open(server.anonymous());
    let mut client = server.accept().await;
    assert_eq!(
        client.line().await,
        "CAP REQ :twitch.tv/tags twitch.tv/commands twitch.tv/membership"
    );
    assert_eq!(client.line().await, "NICK justinfan64537");
}

#[tokio::test]
async fn reconnects_after_losing_the_connection() {
    let server = Server::new().await;
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), timing(), "1.0");
    connection.open(server.anonymous());

    drop(server.accept_login().await);
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
    assert_eq!(state(&mut events).await, ConnectionEvent::Disconnected);
    assert_eq!(state(&mut events).await, LOST);

    // Never logged in, so it was never "connected".
    drop(server.accept().await);
    assert_eq!(state(&mut events).await, LOST);

    let _client = server.accept_login().await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
}

#[tokio::test]
async fn close_cancels_a_scheduled_reconnect() {
    let server = Server::new().await;
    let slow = ConnectionTiming {
        reconnect_delay: Duration::from_millis(300),
        ..timing()
    };
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), slow, "1.0");
    connection.open(server.anonymous());
    drop(server.accept().await);
    assert_eq!(state(&mut events).await, LOST);
    connection.close();
    let again = tokio::time::timeout(Duration::from_millis(900), server.0.accept()).await;
    assert!(again.is_err());
}

#[tokio::test]
async fn open_replaces_the_connection() {
    let server = Server::new().await;
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), timing(), "1.0");
    connection.open(server.anonymous());
    let mut first = server.accept_login().await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);

    connection.open(server.anonymous());
    let _second = server.accept_login().await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Disconnected);
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
    assert_eq!(first.line().await, "");
}

#[tokio::test]
async fn pings_a_quiet_server_and_gives_up_without_an_answer() {
    let server = Server::new().await;
    let quick = ConnectionTiming {
        ping_interval: Duration::from_millis(200),
        ..timing()
    };
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), quick, "1.0");
    connection.open(server.anonymous());
    let mut client = server.accept_login().await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
    // The welcome message counts as a sign of life.
    assert_eq!(state(&mut events).await, ConnectionEvent::Heartbeat);

    assert_eq!(client.line().await, "PING chatterino/1.0");
    client
        .send(":tmi.twitch.tv PONG tmi.twitch.tv :chatterino/1.0")
        .await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Heartbeat);

    assert_eq!(client.line().await, "PING chatterino/1.0");
    assert_eq!(state(&mut events).await, ConnectionEvent::Disconnected);
    assert_eq!(
        state(&mut events).await,
        ConnectionEvent::Lost { timed_out: true }
    );
}

#[tokio::test]
async fn gives_up_on_a_login_without_an_answer() {
    let server = Server::new().await;
    let quick = ConnectionTiming {
        connect_timeout: Duration::from_millis(200),
        ..timing()
    };
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), quick, "1.0");
    connection.open(server.anonymous());
    let _silent = server.accept().await;
    assert_eq!(state(&mut events).await, LOST);
}

#[tokio::test]
async fn dropping_the_handle_disconnects() {
    let server = Server::new().await;
    let (connection, mut events) = IrcConnection::spawn(StreamConnector::direct(), timing(), "1.0");
    connection.open(server.anonymous());
    let mut client = server.accept_login().await;
    assert_eq!(state(&mut events).await, ConnectionEvent::Connected);
    drop(connection);
    assert_eq!(client.line().await, "");
    assert_eq!(state(&mut events).await, ConnectionEvent::Disconnected);
}

#[test]
fn token_is_not_in_debug_output() {
    let login = IrcLogin::account("me", "oauth:secret");
    assert_eq!(login, IrcLogin::account("me", "secret"));
    assert!(!format!("{login:?}").contains("secret"));
}
