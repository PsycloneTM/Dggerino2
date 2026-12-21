// SPDX-License-Identifier: MIT
//! The text front end of `dgg-cli`: what [`dgg::DggChatServer`] needs from an application that
//! has no images, and the chat as lines of text.

mod host;
mod render;

use std::sync::Arc;

use chat_net::NetworkClient;
use dgg::{DggAccount, DggChannelEvent, DggChatServer};
use tokio::sync::{broadcast, mpsc};

pub use host::Output;
pub use render::render;

/// Lines kept in memory.
const SCROLLBACK: usize = 1000;

/// The chat server of the CLI: no images.
pub type Server = DggChatServer<(), ()>;

/// Builds the server for `account`. Everything it shows arrives on the returned channel.
#[must_use]
pub fn create_server(
    account: DggAccount,
    network: NetworkClient,
) -> (Arc<Server>, mpsc::UnboundedReceiver<Output>) {
    let (out, lines) = mpsc::unbounded_channel();
    let server = DggChatServer::new(
        SCROLLBACK,
        Arc::new(host::TextMessages),
        Arc::new(account),
        network,
        Arc::new(host::TextRenderer),
        Arc::new(host::TextHost { out: out.clone() }),
    );
    host::forward_messages(&server, out.clone());
    (server, lines)
}

/// The pin and poll banners as lines: the CLI has no banner to keep them in.
#[derive(Debug, Default)]
pub struct Banners {
    pin: Option<String>,
    poll: Option<(String, bool)>,
}

impl Banners {
    /// The line to print for a change of the channel, if any.
    pub fn line(&mut self, server: &Server, event: DggChannelEvent) -> Option<String> {
        match event {
            DggChannelEvent::PinnedMessageChanged => {
                let pin = server.channel().pinned_message().map(|pin| pin.text);
                if pin == self.pin {
                    return None;
                }
                self.pin.clone_from(&pin);
                Some(pin.map_or_else(
                    || "The pinned message was cleared.".to_owned(),
                    |text| format!("PINNED: {}", render::clean(&text)),
                ))
            }
            DggChannelEvent::PollChanged => {
                let poll = server.channel().poll()?;
                let state = (poll.question.clone(), poll.ended);
                // votes change the poll all the time; only its start and end are printed
                if self.poll.as_ref() == Some(&state) {
                    return None;
                }
                self.poll = Some(state);
                let options: Vec<String> = poll
                    .options
                    .iter()
                    .enumerate()
                    .map(|(i, option)| {
                        let votes = poll.totals.get(i).copied().unwrap_or(0);
                        if poll.ended {
                            format!("{}) {option}: {votes}", i + 1)
                        } else {
                            format!("{}) {option}", i + 1)
                        }
                    })
                    .collect();
                let title = if poll.ended { "POLL ENDED" } else { "POLL" };
                Some(render::clean(&format!(
                    "{title}: {} {}",
                    poll.question,
                    options.join(" ")
                )))
            }
            _ => None,
        }
    }
}

/// The channel's banner events; subscribe before starting the server.
#[must_use]
pub fn banner_events(server: &Server) -> broadcast::Receiver<DggChannelEvent> {
    server.channel().subscribe()
}
