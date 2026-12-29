// SPDX-License-Identifier: MIT
//! Does what needs an account, one thing after the other: signing in, sending and moderating.

use std::collections::HashMap;

use chat_net::NetworkClient;
use jiff::Timestamp;
use tokio::sync::mpsc::UnboundedReceiver;
use url::Url;

use crate::account::{Account, Endpoints, Method, refresh, send_message, sign_in};
use crate::moderation::{Action, moderate};

/// What the application asks for.
#[derive(Debug)]
pub enum Command {
    /// Sign in, giving up a sign-in that is still waiting.
    SignIn(Method),
    /// Give up waiting for the browser.
    Cancel,
    /// Say something in a channel.
    Send {
        /// Who says it.
        account: Box<Account>,
        /// The streamer's account.
        broadcaster: u64,
        /// What is said.
        content: String,
        /// The channel, to report a failure in.
        slug: String,
    },
    /// Do what a moderator asked for.
    Moderate {
        /// Who asked.
        account: Box<Account>,
        /// The streamer's account.
        broadcaster: u64,
        /// What to do.
        action: Action,
        /// The channel, to report a failure in.
        slug: String,
    },
}

/// What came of it.
#[derive(Debug)]
pub enum Event {
    /// The user has to be shown this page.
    Open(Url),
    /// The sign-in ended.
    SignedIn(Result<Box<Account>, String>),
    /// An account has new tokens, which are to be kept.
    Renewed(Box<Account>),
    /// A message was not sent, or a moderator's action not done.
    Failed {
        /// The channel.
        slug: String,
        /// Why.
        reason: String,
    },
}

/// The account with the newest tokens known, renewed if it is about to end.
async fn fresh(
    network: &NetworkClient,
    endpoints: &Endpoints,
    newest: &mut HashMap<u64, Account>,
    given: Account,
    report: &(impl Fn(Event) + Send),
) -> Result<Account, String> {
    // a refresh token works once, so one renewed here goes before an older one given
    // it stays kept until a renewal succeeds, as the next command may carry the older one again
    let account = match newest.get(&given.user_id) {
        Some(known) if known.expires_at > given.expires_at => known.clone(),
        _ => given,
    };
    let account = if account.is_stale(Timestamp::now().as_second()) {
        match refresh(network, endpoints, &account).await {
            Ok(renewed) => {
                report(Event::Renewed(Box::new(renewed.clone())));
                renewed
            }
            Err(error) => return Err(format!("Could not renew the sign-in: {error}")),
        }
    } else {
        account
    };
    newest.insert(account.user_id, account.clone());
    Ok(account)
}

/// Serves `commands` until their sender is dropped. Must run on a Tokio runtime.
pub async fn run<R: Fn(Event) + Clone + Send + Sync + 'static>(
    network: NetworkClient,
    endpoints: Endpoints,
    mut commands: UnboundedReceiver<Command>,
    report: R,
) {
    let mut newest = HashMap::new();
    let mut waiting: Option<tokio::task::JoinHandle<()>> = None;
    while let Some(command) = commands.recv().await {
        if matches!(command, Command::SignIn(_) | Command::Cancel)
            && let Some(earlier) = waiting.take()
        {
            earlier.abort();
            // so that its port is free again
            let _ = earlier.await;
        }
        match command {
            Command::SignIn(method) => {
                let (network, endpoints) = (network.clone(), endpoints.clone());
                let report = report.clone();
                waiting = Some(tokio::spawn(async move {
                    let open = report.clone();
                    let signed = sign_in(&network, &endpoints, method, move |page| {
                        open(Event::Open(page));
                    });
                    let signed = signed.await.map(Box::new);
                    report(Event::SignedIn(signed));
                }));
            }
            Command::Cancel => {}
            Command::Send {
                account,
                broadcaster,
                content,
                slug,
            } => {
                let sent = match fresh(&network, &endpoints, &mut newest, *account, &report).await {
                    Ok(account) => {
                        send_message(&network, &endpoints, &account, broadcaster, &content).await
                    }
                    Err(reason) => Err(reason),
                };
                if let Err(reason) = sent {
                    let reason = format!("Failed to send message: {reason}");
                    report(Event::Failed { slug, reason });
                }
            }
            Command::Moderate {
                account,
                broadcaster,
                action,
                slug,
            } => {
                let done = match fresh(&network, &endpoints, &mut newest, *account, &report).await {
                    Ok(account) => {
                        moderate(&network, &endpoints, &account, broadcaster, &action).await
                    }
                    Err(reason) => Err(reason),
                };
                if let Err(reason) = done {
                    report(Event::Failed { slug, reason });
                }
            }
        }
    }
    if let Some(waiting) = waiting {
        waiting.abort();
    }
}
