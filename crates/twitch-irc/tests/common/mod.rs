// SPDX-License-Identifier: MIT
//! A local IRC server for tests.
#![allow(dead_code, missing_docs)]

use std::io::ErrorKind;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use twitch_irc::connection::{
    ConnectionSettings, ConnectionTiming, ConnectionType, IrcLogin, IrcServerAddress,
};

pub const LONG: Duration = Duration::from_secs(20);

pub fn timing() -> ConnectionTiming {
    ConnectionTiming {
        // Long enough that no test sees a ping unless it asks for one.
        ping_interval: LONG,
        reconnect_delay: Duration::from_millis(20),
        connect_timeout: LONG,
    }
}

pub struct Server(pub TcpListener);

impl Server {
    pub async fn new() -> Self {
        Self(TcpListener::bind("127.0.0.1:0").await.unwrap())
    }

    pub fn address(&self) -> IrcServerAddress {
        IrcServerAddress {
            host: "127.0.0.1".to_owned(),
            port: self.0.local_addr().unwrap().port(),
            secure: false,
        }
    }

    pub fn settings(&self, kind: ConnectionType, login: IrcLogin) -> ConnectionSettings {
        ConnectionSettings {
            server: self.address(),
            kind,
            login,
        }
    }

    pub fn anonymous(&self) -> ConnectionSettings {
        self.settings(ConnectionType::Read, IrcLogin::anonymous())
    }

    pub async fn accept(&self) -> Client {
        let accepted = tokio::time::timeout(LONG, self.0.accept()).await;
        Client(BufReader::new(accepted.unwrap().unwrap().0))
    }

    /// Accepts a client and lets it log in.
    pub async fn accept_login(&self) -> Client {
        let mut client = self.accept().await;
        while !client.line().await.starts_with("USER ") {}
        client.send(":tmi.twitch.tv 001 me :Welcome, GLHF!").await;
        client
    }
}

pub struct Client(BufReader<TcpStream>);

impl Client {
    /// The next line, or an empty one if the client has hung up.
    pub async fn line(&mut self) -> String {
        let mut line = String::new();
        let read = tokio::time::timeout(LONG, self.0.read_line(&mut line)).await;
        let read = read.unwrap();
        // macOS says so if the client had not read everything
        if read
            .as_ref()
            .is_err_and(|error| error.kind() == ErrorKind::ConnectionReset)
        {
            return String::new();
        }
        read.unwrap();
        line.trim_end().to_owned()
    }

    pub async fn send(&mut self, line: &str) {
        let line = format!("{line}\r\n");
        self.0.get_mut().write_all(line.as_bytes()).await.unwrap();
    }
}
