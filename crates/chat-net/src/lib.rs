// SPDX-License-Identifier: MIT
//! HTTP client, websocket pool with backoff, live-update plumbing.
//!
//! Replaces C++ paths: `common/network/*`, `common/websockets/**`,
//! `providers/liveupdates/*`, retry/backoff glue (owner: WP-102).
//!
//! Everything here is runtime-agnostic (no GUI, no UI toolkit). It uses
//! [`tokio`] for async I/O and [`reqwest`] for HTTP.

pub mod backoff;
pub mod diagnostics;
pub mod digest;
pub mod http_server;
pub mod proxy;
pub mod pubsub;
pub mod request;
pub mod resolver;
pub mod result;
pub mod stream;
pub mod types;
pub mod websocket;

#[cfg(test)]
mod test_tls;

pub use backoff::{fetch_with_backoff, fetch_with_backoff_result};
pub use diagnostics::{NetworkDiagnostics, NetworkDiagnosticsSnapshot};
pub use http_server::{HttpResponse, HttpServer};
pub use pubsub::{
    AfterMessage, PubSubManager, SharedSubscriptions, Subscription, SubscriptionGuard,
};
pub use request::{NetworkClient, RequestBuilder, parse_header_list};
pub use result::NetworkResult;
pub use stream::{NetworkStream, StreamConnector};
pub use types::NetworkRequestType;
pub use websocket::{
    DEFAULT_CONNECT_TIMEOUT, DEFAULT_SEND_QUEUE_CAPACITY, HeartbeatPolicy, SendError,
    WebSocketHandle, WebSocketListener, WebSocketOptions, WebSocketPool,
};

pub use proxy::{NetworkProxyConfig, ProxyKind};
pub use resolver::{BalancedResolverResults, ResolverEntry};
