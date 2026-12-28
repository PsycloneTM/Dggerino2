// SPDX-License-Identifier: MIT
//! The read-connection pool against a local server.
#![allow(clippy::unwrap_used)]

mod common;

use std::time::Duration;

use chat_net::StreamConnector;
use common::{Client, LONG, Server, timing};
use tokio::sync::mpsc::UnboundedReceiver;
use twitch_irc::connection::IrcLogin;
use twitch_irc::pool::{
    ChannelsChange, JoinLimits, PoolEvent, ReadConnectionMode, ReadConnectionPool,
};

fn pool(
    mode: ReadConnectionMode,
    limits: JoinLimits,
) -> (ReadConnectionPool, UnboundedReceiver<PoolEvent>) {
    ReadConnectionPool::spawn(
        mode,
        limits,
        StreamConnector::direct(),
        timing(),
        "1.0",
        Box::new(|name| name.starts_with("visible")),
    )
}

fn channels(names: &[&str], change: ChannelsChange) -> PoolEvent {
    PoolEvent::Channels {
        names: names.iter().map(|name| (*name).to_owned()).collect(),
        change,
    }
}

/// The next event that is not a message.
async fn change(events: &mut UnboundedReceiver<PoolEvent>) -> PoolEvent {
    loop {
        let event = tokio::time::timeout(LONG, events.recv()).await;
        match event.unwrap().unwrap() {
            PoolEvent::Message(_) => {}
            event => return event,
        }
    }
}

/// Asserts that the client sends nothing for a while.
async fn assert_quiet(client: &mut Client) {
    let line = tokio::time::timeout(Duration::from_millis(150), client.line()).await;
    assert!(line.is_err(), "{line:?}");
}

#[tokio::test]
async fn single_connection_joins_visible_channels_first() {
    let server = Server::new().await;
    let (pool, mut events) = pool(ReadConnectionMode::Authenticated, JoinLimits::default());
    for name in ["a", "b", "visible1", "a", "visible2"] {
        pool.join(name);
    }
    pool.reconnect(server.address(), IrcLogin::account("me", "secret"));
    let mut client = server.accept_login().await;
    for name in ["visible1", "visible2", "a", "b"] {
        assert_eq!(client.line().await, format!("JOIN #{name}"));
    }
    let all = ["visible1", "visible2", "a", "b"];
    assert_eq!(
        change(&mut events).await,
        channels(&all, ChannelsChange::Connected)
    );

    pool.join("late");
    assert_eq!(client.line().await, "JOIN #late");
    pool.part("a");
    pool.part("unknown");
    assert_eq!(client.line().await, "PART #a");

    drop(client);
    assert_eq!(
        change(&mut events).await,
        channels(
            &["b", "visible1", "visible2", "late"],
            ChannelsChange::Disconnected
        )
    );
    let mut client = server.accept_login().await;
    assert_eq!(client.line().await, "JOIN #visible1");
}

#[tokio::test]
async fn single_connection_limits_joins() {
    let server = Server::new().await;
    let limits = JoinLimits {
        budget: 2,
        cooldown: Duration::from_millis(600),
        ..JoinLimits::default()
    };
    let (pool, _events) = pool(ReadConnectionMode::Anonymous, limits);
    for name in ["a", "b", "gone", "c", "d"] {
        pool.join(name);
    }
    pool.reconnect(server.address(), IrcLogin::account("me", "secret"));
    let mut client = server.accept_login().await;
    assert_eq!(client.line().await, "JOIN #a");
    assert_eq!(client.line().await, "JOIN #b");
    assert_quiet(&mut client).await;
    pool.part("gone");
    assert_eq!(client.line().await, "PART #gone");

    // As in C++, a channel that was left still uses up its place.
    assert_eq!(client.line().await, "JOIN #c");
    assert_quiet(&mut client).await;
    assert_eq!(client.line().await, "JOIN #d");
}

#[tokio::test]
async fn anonymous_modes_ignore_the_account() {
    for mode in [
        ReadConnectionMode::Anonymous,
        ReadConnectionMode::AnonymousParallel,
    ] {
        let server = Server::new().await;
        let (pool, _events) = pool(mode, JoinLimits::default());
        pool.join("a");
        pool.reconnect(server.address(), IrcLogin::account("me", "secret"));
        let mut client = server.accept().await;
        assert!(client.line().await.starts_with("CAP REQ"));
        assert_eq!(client.line().await, "NICK justinfan64537");
    }
}

#[tokio::test]
async fn parallel_connections_share_the_channels() {
    let server = Server::new().await;
    let limits = JoinLimits {
        channels_per_connection: 2,
        ..JoinLimits::default()
    };
    let (pool, mut events) = pool(ReadConnectionMode::AnonymousParallel, limits);
    for name in ["a", "b", "c"] {
        pool.join(name);
    }
    pool.reconnect(server.address(), IrcLogin::anonymous());
    let mut clients = Vec::new();
    for _ in 0..2 {
        let mut client = server.accept_login().await;
        clients.push((client.line().await, client));
    }
    clients.sort_by(|a, b| a.0.cmp(&b.0));
    let (second_join, mut second) = clients.pop().unwrap();
    let (first_join, mut first) = clients.pop().unwrap();
    assert_eq!((&*first_join, &*second_join), ("JOIN #a", "JOIN #c"));
    assert_eq!(first.line().await, "JOIN #b");
    for _ in 0..2 {
        assert!(matches!(
            change(&mut events).await,
            PoolEvent::Channels {
                change: ChannelsChange::Connected,
                ..
            }
        ));
    }

    // The free place on the second connection is used, then a third connection opens.
    pool.join("d");
    assert_eq!(second.line().await, "JOIN #d");
    pool.join("e");
    let mut third = server.accept_login().await;
    assert_eq!(third.line().await, "JOIN #e");
    assert_eq!(
        change(&mut events).await,
        channels(&["e"], ChannelsChange::Connected)
    );

    // A connection without channels closes.
    pool.part("e");
    while !third.line().await.is_empty() {}

    // Only the channels of a lost connection are affected.
    drop(first);
    assert_eq!(
        change(&mut events).await,
        channels(&["a", "b"], ChannelsChange::Disconnected)
    );
}

#[tokio::test]
async fn reconnects_when_twitch_asks() {
    let server = Server::new().await;
    let (pool, mut events) = pool(ReadConnectionMode::Anonymous, JoinLimits::default());
    pool.join("a");
    pool.reconnect(server.address(), IrcLogin::anonymous());
    let mut client = server.accept_login().await;
    assert_eq!(client.line().await, "JOIN #a");
    client.send(":tmi.twitch.tv RECONNECT").await;

    let mut next = server.accept_login().await;
    assert_eq!(next.line().await, "JOIN #a");
    for expected in [
        ChannelsChange::Connected,
        ChannelsChange::ReconnectRequested,
        ChannelsChange::Healthy,
        ChannelsChange::Disconnected,
        ChannelsChange::Connected,
    ] {
        assert_eq!(change(&mut events).await, channels(&["a"], expected));
    }
}

#[tokio::test]
async fn closed_pool_stays_closed_and_keeps_its_channels() {
    let server = Server::new().await;
    let (pool, mut events) = pool(ReadConnectionMode::AnonymousParallel, JoinLimits::default());
    pool.join("a");
    pool.reconnect(server.address(), IrcLogin::anonymous());
    let _client = server.accept_login().await;
    change(&mut events).await;
    pool.close();
    assert_eq!(
        change(&mut events).await,
        channels(&["a"], ChannelsChange::Disconnected)
    );
    pool.join("b");
    let again = tokio::time::timeout(Duration::from_millis(200), server.0.accept()).await;
    assert!(again.is_err());

    pool.reconnect(server.address(), IrcLogin::anonymous());
    let mut client = server.accept_login().await;
    assert_eq!(client.line().await, "JOIN #a");
    assert_eq!(client.line().await, "JOIN #b");
}
