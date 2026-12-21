// SPDX-License-Identifier: MIT
//! Headless DGG client: the M1 acceptance harness, kept for diagnostics (WP-109).
//!
//! Runs [`dgg::DggChatServer`], prints the chat as plain text and sends what is typed.
//!
//! Set `DGG_LOGIN_KEY` to chat as a user; without it the connection is a guest.

#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::io::BufRead;
use std::time::Duration;

use chat_net::NetworkClient;
use dgg::socket::DggWebSocketConfig;
use dgg::{DggAccount, VERIFY_TIMEOUT, verify_login_key};
use dgg_cli::{Banners, Output, banner_events, create_server};
use tokio::sync::{broadcast, mpsc};

/// The account of `DGG_LOGIN_KEY`, or the guest if there is none or it doesn't work.
async fn account() -> DggAccount {
    let key = std::env::var("DGG_LOGIN_KEY").unwrap_or_default();
    if key.trim().is_empty() {
        println!("Connecting as a guest. Set DGG_LOGIN_KEY to send.");
        return DggAccount::anonymous();
    }
    println!("Checking the login key...");
    match verify_login_key(DggWebSocketConfig::default(), &key, VERIFY_TIMEOUT).await {
        Ok(data) => DggAccount::new(&data),
        Err(error) => {
            eprintln!("{error} Connecting as a guest.");
            DggAccount::anonymous()
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let network = match NetworkClient::new() {
        Ok(network) => network,
        Err(error) => {
            eprintln!("Could not set up HTTP: {error}");
            std::process::exit(1);
        }
    };
    let (server, mut output) = create_server(account().await, network);
    let mut banner_events = banner_events(&server);
    let mut banners = Banners::default();
    let (socket, live_socket) = server.start();

    // A plain thread: a blocked read must not keep the runtime from shutting down.
    let (lines_tx, mut lines) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for typed in std::io::stdin().lock().lines() {
            let Ok(typed) = typed else { break };
            if lines_tx.send(typed).is_err() {
                break;
            }
        }
    });

    let mut reading = true;
    let mut check = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            // chat lines first, so that what they answer is printed before the next command
            biased;
            line = output.recv() => match line {
                Some(Output::Line(line)) => println!("{line}"),
                Some(Output::Quit) | None => break,
            },
            event = banner_events.recv() => match event {
                Ok(event) => {
                    if let Some(line) = banners.line(&server, event) {
                        println!("{line}");
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            },
            typed = lines.recv(), if reading => match typed {
                // the CLI's stand-in for the Reconnect link and menu entry
                Some(typed) if typed.trim() == "/reconnect" => server.channel().reconnect(),
                Some(typed) => server.channel().send_message(&typed),
                // stdin closed: keep printing
                None => reading = false,
            },
            // banned or too many connections, and nothing left that could reconnect
            _ = check.tick(), if !reading => {
                if socket.has_given_up() {
                    break;
                }
            }
        }
    }
    socket.stop();
    live_socket.stop();
}
