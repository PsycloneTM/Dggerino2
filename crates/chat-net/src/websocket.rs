// SPDX-License-Identifier: MIT
//! WebSocket pool, handle, and listener.
//! Ported from `common/websockets/WebSocketPool.*`.

use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpStream, lookup_host};
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::ServerName;
use tokio_rustls::rustls::{ClientConfig, RootCertStore};
use tokio_tungstenite::tungstenite::Message as TungsteniteMessage;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream, client_async_tls_with_config};
use url::Url;

use crate::diagnostics::NetworkDiagnostics;
use crate::proxy::{NetworkProxyConfig, ProxyKind};
use crate::resolver::{BalancedResolverResults, ResolverEntry};
use crate::types::NetworkError;

/// Default deadline for establishing a connection (TCP connect, TLS
/// negotiation and the WebSocket upgrade, combined).
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Default capacity of a handle's outbound message queue.
pub const DEFAULT_SEND_QUEUE_CAPACITY: usize = 1024;

/// Active liveness probing of an open connection.
///
/// Ported from the C++ health check: while traffic flows nothing is sent. After
/// `idle` without any message or pong, a ping is sent and then re-sent every
/// `probe_interval`; once `max_probes` pings in a row went unanswered the
/// connection is considered dead and closed (reported through
/// [`WebSocketListener::on_error`] and [`WebSocketListener::on_close`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeartbeatPolicy {
    /// Silence tolerated before the first probe (C++: 60 s).
    pub idle: Duration,
    /// Delay between unanswered probes (C++: 5 s).
    pub probe_interval: Duration,
    /// Unanswered probes after which the connection is failed (C++: 3).
    pub max_probes: u32,
}

impl Default for HeartbeatPolicy {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(60),
            probe_interval: Duration::from_secs(5),
            max_probes: 3,
        }
    }
}

/// Why [`WebSocketHandle::send_text`] did not queue a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// The outbound queue is full; the peer is not draining it fast enough.
    QueueFull,
    /// The connection has ended or is closing.
    Closed,
}

impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SendError::QueueFull => write!(f, "send queue is full"),
            SendError::Closed => write!(f, "connection is closed"),
        }
    }
}

impl std::error::Error for SendError {}

/// Configuration for a WebSocket connection.
#[derive(Debug, Clone)]
pub struct WebSocketOptions {
    /// The WebSocket URL (`ws://` or `wss://`).
    pub url: Url,
    /// Optional HTTP headers to send with the handshake.
    pub headers: Vec<(String, String)>,
}

/// Trait for handling WebSocket events.
///
/// Implementations must be `Send + Sync + 'static` because they are used
/// across async task boundaries.
pub trait WebSocketListener: Send + Sync + 'static {
    /// Called when the WebSocket handshake completes successfully.
    fn on_open(&self);

    /// Called when a text message is received.
    fn on_text_message(&self, data: &[u8]);

    /// Called when a binary message is received.
    fn on_binary_message(&self, data: &[u8]);

    /// Called just before [`WebSocketListener::on_close`] when the attempt or
    /// connection ended because of an error (failed or timed-out connect, TLS
    /// failure, stream/send error, missed heartbeats), with the reason. Not
    /// called for a clean or locally requested close.
    fn on_error(&self, _error: &NetworkError) {}

    /// Called exactly once when the connection ends, however it ends: a clean
    /// close, a stream or send error, a local [`WebSocketHandle::close`], or a
    /// failed connection attempt (in which case [`WebSocketListener::on_open`]
    /// was never called).
    fn on_close(&self);
}

/// A handle to a WebSocket connection.
///
/// Cloning the handle is cheap (it holds an `Arc` internally). Dropping the
/// last handle closes the underlying connection gracefully (if possible).
#[derive(Debug, Clone)]
pub struct WebSocketHandle {
    tx: mpsc::Sender<Vec<u8>>,
    closer: Arc<WsCloser>,
}

/// Signals closure to the WebSocket task. Kept out of the bounded message
/// queue so that a full queue can never swallow a close request.
#[derive(Debug)]
struct WsCloser {
    close: watch::Sender<bool>,
}

impl WsCloser {
    fn close(&self) {
        self.close.send_replace(true);
    }
}

impl Drop for WsCloser {
    fn drop(&mut self) {
        self.close();
    }
}

impl WebSocketHandle {
    /// Queues a text message for sending.
    ///
    /// Messages queued before the connection has opened are sent once it
    /// does. Fails instead of buffering without bound when the queue is full
    /// ([`SendError::QueueFull`]) or the connection is gone
    /// ([`SendError::Closed`]).
    pub fn send_text(&self, data: &[u8]) -> Result<(), SendError> {
        self.tx.try_send(data.to_vec()).map_err(|e| match e {
            mpsc::error::TrySendError::Full(_) => SendError::QueueFull,
            mpsc::error::TrySendError::Closed(_) => SendError::Closed,
        })
    }

    /// Closes the WebSocket connection gracefully. Works at any point,
    /// including while the connection is still being established. Messages
    /// still queued are discarded.
    pub fn close(&self) {
        self.closer.close();
    }
}

/// The byte stream a WebSocket runs over: plain TCP, or TLS to an HTTPS
/// proxy. TLS to a `wss://` target is layered on top of it.
pub(crate) trait Transport: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Transport for T {}

pub(crate) type BoxedTransport = Box<dyn Transport>;

/// A pool of WebSocket connections.
///
/// Creates [`WebSocketHandle`]s that share a connection management task.
/// Multiple sockets can be created from the same pool.
#[derive(Clone)]
pub struct WebSocketPool {
    short_name: String,
    connector: Option<Connector>,
    connect_timeout: Duration,
    heartbeat: Option<HeartbeatPolicy>,
    send_queue_capacity: usize,
    diagnostics: NetworkDiagnostics,
    proxy: Option<NetworkProxyConfig>,
    proxy_error: Option<String>,
    proxy_tls: Option<Arc<ClientConfig>>,
}

impl std::fmt::Debug for WebSocketPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebSocketPool")
            .field("short_name", &self.short_name)
            .field("custom_connector", &self.connector.is_some())
            .field("connect_timeout", &self.connect_timeout)
            .field("heartbeat", &self.heartbeat)
            .field("send_queue_capacity", &self.send_queue_capacity)
            .field("diagnostics", &self.diagnostics.snapshot())
            .field("proxy", &self.proxy)
            .field("proxy_config_error", &self.proxy_error.is_some())
            .field("custom_proxy_tls", &self.proxy_tls.is_some())
            .finish()
    }
}

impl WebSocketPool {
    /// Creates a new `WebSocketPool` with the given short name (used for
    /// logging).
    pub fn new(short_name: impl Into<String>) -> Self {
        let (proxy, proxy_error) = match NetworkProxyConfig::from_env() {
            Ok(proxy) => (proxy, None),
            Err(error) => (None, Some(error.to_string())),
        };
        Self {
            short_name: short_name.into(),
            connector: None,
            connect_timeout: DEFAULT_CONNECT_TIMEOUT,
            heartbeat: None,
            send_queue_capacity: DEFAULT_SEND_QUEUE_CAPACITY,
            diagnostics: NetworkDiagnostics::default(),
            proxy,
            proxy_error,
            proxy_tls: None,
        }
    }

    /// Uses an explicit HTTP, HTTPS or SOCKS5 proxy for WebSocket
    /// connections.
    pub fn with_proxy_url(mut self, proxy_url: &str) -> Result<Self, NetworkError> {
        self.proxy = Some(NetworkProxyConfig::parse(proxy_url)?);
        self.proxy_error = None;
        Ok(self)
    }

    /// Uses `config` for the TLS session with an `https://` proxy instead of
    /// the default (operating-system root certificates). This is separate from
    /// [`WebSocketPool::with_connector`], which only affects the target.
    #[must_use]
    pub fn with_proxy_tls_config(mut self, config: Arc<ClientConfig>) -> Self {
        self.proxy_tls = Some(config);
        self
    }

    /// Disables proxy use for this pool, even when `CHATTERINO2_PROXY_URL` is set.
    #[must_use]
    pub fn without_proxy(mut self) -> Self {
        self.proxy = None;
        self.proxy_error = None;
        self
    }

    /// Uses `connector` for `wss://` connections instead of the default
    /// (operating-system root certificates). Intended for private CAs and
    /// tests.
    #[must_use]
    pub fn with_connector(mut self, connector: Connector) -> Self {
        self.connector = Some(connector);
        self
    }

    /// Sets the deadline for establishing a connection (TCP connect, TLS
    /// negotiation and WebSocket upgrade together). On expiry the attempt is
    /// abandoned and the listener's `on_error` and `on_close` run, without
    /// `on_open`.
    #[must_use]
    pub fn with_connect_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    /// Enables active liveness probing of open connections (off by default,
    /// like a pool without the C++ health check).
    #[must_use]
    pub fn with_heartbeat(mut self, policy: HeartbeatPolicy) -> Self {
        self.heartbeat = Some(policy);
        self
    }

    /// Sets the capacity of each socket's outbound queue (minimum 1).
    #[must_use]
    pub fn with_send_queue_capacity(mut self, capacity: usize) -> Self {
        self.send_queue_capacity = capacity.max(1);
        self
    }

    /// Shares the supplied network diagnostics counters with this pool.
    #[must_use]
    pub fn with_diagnostics(mut self, diagnostics: NetworkDiagnostics) -> Self {
        self.diagnostics = diagnostics;
        self
    }

    /// Returns a clone of this pool's shared diagnostics handle.
    #[must_use]
    pub fn diagnostics(&self) -> NetworkDiagnostics {
        self.diagnostics.clone()
    }

    /// Creates a new WebSocket connection and returns a handle to it.
    ///
    /// The listener's callbacks are invoked from the WebSocket task.
    pub fn create_socket(
        &self,
        options: WebSocketOptions,
        listener: Arc<dyn WebSocketListener>,
    ) -> WebSocketHandle {
        let (tx, rx) = mpsc::channel::<Vec<u8>>(self.send_queue_capacity);
        let (close_tx, close_rx) = watch::channel(false);

        let config = TaskConfig {
            short_name: self.short_name.clone(),
            connector: self.connector.clone(),
            connect_timeout: self.connect_timeout,
            heartbeat: self.heartbeat,
            diagnostics: self.diagnostics.clone(),
            proxy: self.proxy.clone(),
            proxy_error: self.proxy_error.clone(),
            proxy_tls: self.proxy_tls.clone(),
        };
        tokio::spawn(run_websocket_task(options, listener, rx, close_rx, config));

        WebSocketHandle {
            tx,
            closer: Arc::new(WsCloser { close: close_tx }),
        }
    }
}

struct TaskConfig {
    short_name: String,
    connector: Option<Connector>,
    connect_timeout: Duration,
    heartbeat: Option<HeartbeatPolicy>,
    diagnostics: NetworkDiagnostics,
    proxy: Option<NetworkProxyConfig>,
    proxy_error: Option<String>,
    proxy_tls: Option<Arc<ClientConfig>>,
}

/// Runs the WebSocket event loop for a single connection and guarantees that
/// `on_close` is called exactly once when it ends.
async fn run_websocket_task(
    options: WebSocketOptions,
    listener: Arc<dyn WebSocketListener>,
    rx: mpsc::Receiver<Vec<u8>>,
    close_rx: watch::Receiver<bool>,
    config: TaskConfig,
) {
    let short_name = config.short_name.clone();
    let diagnostics = config.diagnostics.clone();
    if let Err(e) = run_connection(options, listener.as_ref(), rx, close_rx, config).await {
        diagnostics.websocket_failed();
        tracing::warn!(target: "chat-net::websocket", "[{short_name}] WebSocket error: {e}");
        listener.on_error(&e);
    }
    diagnostics.websocket_closed();
    listener.on_close();
}

async fn run_connection(
    options: WebSocketOptions,
    listener: &dyn WebSocketListener,
    mut rx: mpsc::Receiver<Vec<u8>>,
    mut close_rx: watch::Receiver<bool>,
    config: TaskConfig,
) -> Result<(), NetworkError> {
    let TaskConfig {
        connector,
        connect_timeout,
        heartbeat,
        diagnostics,
        proxy,
        proxy_error,
        proxy_tls,
        ..
    } = config;

    // `IntoClientRequest` fills in the mandatory handshake headers (Host,
    // Upgrade, Connection, Sec-WebSocket-Key/Version); a bare `http::Request`
    // would be rejected by tungstenite.
    let mut request = options
        .url
        .as_str()
        .into_client_request()
        .map_err(|e| NetworkError::ConnectionError(e.to_string()))?;
    for (name, value) in &options.headers {
        let name = http::HeaderName::from_bytes(name.as_bytes())
            .map_err(|e| NetworkError::ConnectionError(format!("invalid header name: {e}")))?;
        let value = http::HeaderValue::from_str(value)
            .map_err(|e| NetworkError::ConnectionError(format!("invalid header value: {e}")))?;
        request.headers_mut().insert(name, value);
    }
    // C++ `WebSocketConnectionHelper` names itself unless the caller sets a `User-Agent`.
    request
        .headers_mut()
        .entry(http::header::USER_AGENT)
        .or_insert(http::HeaderValue::from_static("dggerino/0.0.0"));

    // Establishing the connection is bounded by `connect_timeout` and can be
    // cancelled by `close()` / dropping the last handle. Without this, a peer
    // that accepts TCP but never finishes TLS or the upgrade would pin this
    // task (and PubSub's "connecting" slot) forever. Dropping the connect
    // future aborts the attempt; the caller then runs `on_close` as usual.
    // Messages queued meanwhile stay in the bounded channel until open.
    diagnostics.websocket_attempted();
    if let Some(error) = proxy_error {
        return Err(NetworkError::ConnectionError(format!(
            "invalid CHATTERINO2_PROXY_URL: {error}"
        )));
    }
    let connect =
        connect_with_balanced_resolver(&request, connector, proxy, proxy_tls, diagnostics.clone());
    tokio::pin!(connect);
    let deadline = tokio::time::sleep(connect_timeout);
    tokio::pin!(deadline);
    let ws_stream = tokio::select! {
        res = &mut connect => res?,
        () = &mut deadline => {
            return Err(NetworkError::Timeout);
        }
        // Closed locally (or every handle dropped).
        _ = close_rx.changed() => return Ok(()),
    };
    let (mut ws_sink, mut ws_stream) = ws_stream.split();

    diagnostics.websocket_opened();
    listener.on_open();

    // Active liveness probing (see `HeartbeatPolicy`). Without a policy the
    // timer is parked far in the future and its select branch disabled.
    let policy = heartbeat.unwrap_or_default();
    let heartbeat_on = heartbeat.is_some();
    let health_check = tokio::time::sleep(policy.idle);
    tokio::pin!(health_check);
    let mut probes_tried = 0u32;

    let result = loop {
        tokio::select! {
            msg = ws_stream.next() => match msg {
                Some(Ok(TungsteniteMessage::Text(data))) => {
                    diagnostics.websocket_received(data.len());
                    probes_tried = 0;
                    health_check.as_mut().reset(Instant::now() + policy.idle);
                    listener.on_text_message(data.as_bytes());
                }
                Some(Ok(TungsteniteMessage::Binary(data))) => {
                    diagnostics.websocket_received(data.len());
                    probes_tried = 0;
                    health_check.as_mut().reset(Instant::now() + policy.idle);
                    listener.on_binary_message(&data);
                }
                Some(Ok(TungsteniteMessage::Pong(_))) => {
                    probes_tried = 0;
                    health_check.as_mut().reset(Instant::now() + policy.idle);
                }
                Some(Ok(TungsteniteMessage::Close(_))) | None => break Ok(()),
                // Ping/Frame are handled internally by tungstenite.
                Some(Ok(_)) => {}
                Some(Err(e)) => break Err(NetworkError::ConnectionError(e.to_string())),
            },
            data = rx.recv() => match data {
                Some(data) => {
                    let text = String::from_utf8_lossy(&data).into_owned();
                    if let Err(e) = ws_sink.send(TungsteniteMessage::Text(text.into())).await {
                        break Err(NetworkError::ConnectionError(e.to_string()));
                    }
                    diagnostics.websocket_sent(data.len());
                }
                None => break Ok(()),
            },
            _ = close_rx.changed() => break Ok(()),
            () = &mut health_check, if heartbeat_on => {
                if probes_tried >= policy.max_probes {
                    break Err(NetworkError::ConnectionError(format!(
                        "no response to {probes_tried} heartbeat pings"
                    )));
                }
                if let Err(e) = ws_sink.send(TungsteniteMessage::Ping(Default::default())).await {
                    break Err(NetworkError::ConnectionError(e.to_string()));
                }
                probes_tried += 1;
                // The connection may be stuck: probe quickly so it fails fast.
                health_check.as_mut().reset(Instant::now() + policy.probe_interval);
            }
        }
    };

    let _ = ws_sink.close().await;
    result
}

/// Resolves a WebSocket host, orders endpoints with the legacy balanced
/// IPv6/IPv4 policy, and tries each address until the TCP + TLS + WebSocket
/// handshake succeeds. The original host remains in the HTTP request so TLS
/// SNI and certificate hostname validation are not weakened by IP dialing.
async fn connect_with_balanced_resolver(
    request: &http::Request<()>,
    connector: Option<Connector>,
    proxy: Option<NetworkProxyConfig>,
    proxy_tls: Option<Arc<ClientConfig>>,
    diagnostics: NetworkDiagnostics,
) -> Result<WebSocketStream<MaybeTlsStream<BoxedTransport>>, NetworkError> {
    let host = request
        .uri()
        .host()
        .ok_or_else(|| NetworkError::ConnectionError("WebSocket URL has no host".to_owned()))?;
    let port = request
        .uri()
        .port_u16()
        .or_else(|| match request.uri().scheme_str() {
            Some("wss") => Some(443),
            Some("ws") => Some(80),
            _ => None,
        })
        .ok_or_else(|| {
            NetworkError::ConnectionError("WebSocket URL has no valid port".to_owned())
        })?;

    // When a proxy is configured, target DNS is delegated to it. SOCKS5 sends
    // the hostname as a domain address, avoiding target DNS leakage. The
    // balanced resolver is used for direct target connections only.
    if let Some(proxy) = proxy {
        diagnostics.websocket_proxy_attempted();
        let tunnel = match connect_via_proxy(&proxy, proxy_tls, host, port).await {
            Ok(tunnel) => tunnel,
            Err(error) => {
                diagnostics.websocket_proxy_failed();
                return Err(error);
            }
        };
        return client_async_tls_with_config(request.clone(), tunnel, None, connector)
            .await
            .map(|(stream, _response)| stream)
            .map_err(|error| {
                NetworkError::ConnectionError(format!(
                    "WebSocket handshake via proxy failed: {error}"
                ))
            });
    }

    // `http::Uri::host()` may retain brackets around an IPv6 literal; DNS
    // lookup expects the unbracketed address when a `(host, port)` tuple is used.
    let lookup_name = host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(host);
    let resolved = lookup_host((lookup_name, port)).await.map_err(|error| {
        diagnostics.websocket_dns_failed();
        NetworkError::ConnectionError(format!("DNS lookup for {host}:{port} failed: {error}"))
    })?;
    let entries = resolved
        .map(|endpoint| ResolverEntry::new(endpoint, host, port.to_string()))
        .collect::<Vec<_>>();
    if entries.is_empty() {
        diagnostics.websocket_dns_failed();
        return Err(NetworkError::ConnectionError(format!(
            "DNS lookup for {host}:{port} returned no addresses"
        )));
    }

    let mut results = BalancedResolverResults::new(entries);
    let mut last_error = None;
    while let Some(entry) = results.advance_entry() {
        let endpoint = entry.endpoint;
        diagnostics.websocket_address_attempted();
        tracing::debug!(
            target: "chat-net::websocket",
            %host,
            %endpoint,
            "trying balanced WebSocket endpoint"
        );
        let tcp = match tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(endpoint))
            .await
        {
            Ok(Ok(stream)) => stream,
            Ok(Err(error)) => {
                diagnostics.websocket_address_failed();
                last_error = Some(format!("TCP connect to {endpoint} failed: {error}"));
                continue;
            }
            Err(_) => {
                diagnostics.websocket_address_failed();
                last_error = Some(format!("TCP connect to {endpoint} timed out"));
                continue;
            }
        };

        let transport: BoxedTransport = Box::new(tcp);
        match client_async_tls_with_config(request.clone(), transport, None, connector.clone())
            .await
        {
            Ok((stream, _response)) => return Ok(stream),
            Err(error) => {
                diagnostics.websocket_address_failed();
                last_error = Some(format!(
                    "WebSocket handshake via {endpoint} failed: {error}"
                ));
            }
        }
    }

    Err(NetworkError::ConnectionError(last_error.unwrap_or_else(
        || format!("no usable DNS endpoints for {host}:{port}"),
    )))
}

/// Establishes a tunnel through an HTTP CONNECT or SOCKS5 proxy. For an
/// `https://` proxy the CONNECT exchange and everything after it run inside a
/// TLS session with the proxy.
pub(crate) async fn connect_via_proxy(
    proxy: &NetworkProxyConfig,
    proxy_tls: Option<Arc<ClientConfig>>,
    target_host: &str,
    target_port: u16,
) -> Result<BoxedTransport, NetworkError> {
    let tcp = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect((proxy.host(), proxy.port())),
    )
    .await
    .map_err(|_| NetworkError::Timeout)?
    .map_err(|error| {
        NetworkError::ConnectionError(format!("proxy TCP connection failed: {error}"))
    })?;

    // The caller's connect timeout bounds the proxy TLS handshake and tunnel.
    let mut stream: BoxedTransport = if proxy.kind() == ProxyKind::Https {
        let config = match proxy_tls {
            Some(config) => config,
            None => native_tls_config()?,
        };
        let server_name = ServerName::try_from(proxy.host().to_owned()).map_err(|_| {
            NetworkError::ConnectionError("HTTPS proxy host is not a valid TLS name".to_owned())
        })?;
        let tls = TlsConnector::from(config)
            .connect(server_name, tcp)
            .await
            .map_err(|error| {
                NetworkError::ConnectionError(format!("proxy TLS handshake failed: {error}"))
            })?;
        Box::new(tls)
    } else {
        Box::new(tcp)
    };

    match proxy.kind() {
        ProxyKind::Http | ProxyKind::Https => {
            http_connect_tunnel(&mut stream, proxy, target_host, target_port).await?
        }
        ProxyKind::Socks5 => socks5_tunnel(&mut stream, proxy, target_host, target_port).await?,
    }
    Ok(stream)
}

// Same provider as the rest of the crate (see Cargo.toml).
#[allow(deprecated)]
fn ring_provider() -> Arc<tokio_rustls::rustls::crypto::CryptoProvider> {
    Arc::new(tokio_rustls::rustls::crypto::ring::default_provider())
}

/// TLS configuration for an HTTPS proxy or a plain TLS stream, trusting the operating-system roots.
pub(crate) fn native_tls_config() -> Result<Arc<ClientConfig>, NetworkError> {
    let mut roots = RootCertStore::empty();
    roots.add_parsable_certificates(rustls_native_certs::load_native_certs().certs);
    if roots.is_empty() {
        return Err(NetworkError::ConnectionError(
            "no system root certificates available".to_owned(),
        ));
    }
    let config = ClientConfig::builder_with_provider(ring_provider())
        .with_safe_default_protocol_versions()
        .map_err(|error| {
            NetworkError::ConnectionError(format!("TLS configuration failed: {error}"))
        })?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

async fn http_connect_tunnel<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    proxy: &NetworkProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<(), NetworkError> {
    let authority = format_authority(target_host, target_port);
    let mut request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: Keep-Alive\r\n"
    );
    if let Some((username, password)) = proxy.credentials() {
        let credential = BASE64.encode(format!("{username}:{password}"));
        request.push_str(&format!("Proxy-Authorization: Basic {credential}\r\n"));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(proxy_io_error)?;
    // TLS streams buffer writes; without this the proxy may never see CONNECT.
    stream.flush().await.map_err(proxy_io_error)?;

    // Read one byte at a time so no bytes from the tunneled TLS/WebSocket
    // stream can be accidentally consumed past the CONNECT response.
    let mut response = Vec::with_capacity(256);
    while response.len() < 16 * 1024 {
        let mut byte = [0u8; 1];
        stream.read_exact(&mut byte).await.map_err(proxy_io_error)?;
        response.push(byte[0]);
        if response.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    if !response.ends_with(b"\r\n\r\n") {
        return Err(NetworkError::ConnectionError(
            "HTTP proxy response headers exceeded 16 KiB".to_owned(),
        ));
    }
    let response = String::from_utf8_lossy(&response);
    let status = response
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|value| value.parse::<u16>().ok());
    if status != Some(200) {
        return Err(NetworkError::ConnectionError(format!(
            "HTTP proxy CONNECT failed (status {})",
            status.map_or_else(|| "invalid response".to_owned(), |value| value.to_string())
        )));
    }
    Ok(())
}

async fn socks5_tunnel<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    proxy: &NetworkProxyConfig,
    target_host: &str,
    target_port: u16,
) -> Result<(), NetworkError> {
    let credentials = proxy.credentials();
    let methods: &[u8] = if credentials.is_some() { &[0, 2] } else { &[0] };
    let mut greeting = vec![5, methods.len() as u8];
    greeting.extend_from_slice(methods);
    stream.write_all(&greeting).await.map_err(proxy_io_error)?;

    let mut selected = [0u8; 2];
    stream
        .read_exact(&mut selected)
        .await
        .map_err(proxy_io_error)?;
    if selected[0] != 5 || selected[1] == 0xff {
        return Err(NetworkError::ConnectionError(
            "SOCKS5 proxy rejected available authentication methods".to_owned(),
        ));
    }
    match selected[1] {
        0 => {}
        2 => {
            let (username, password) = credentials.ok_or_else(|| {
                NetworkError::ConnectionError(
                    "SOCKS5 proxy requires username/password authentication".to_owned(),
                )
            })?;
            let username = username.as_bytes();
            let password = password.as_bytes();
            if username.is_empty()
                || username.len() > 255
                || password.is_empty()
                || password.len() > 255
            {
                return Err(NetworkError::ConnectionError(
                    "SOCKS5 username and password must each be between 1 and 255 bytes".to_owned(),
                ));
            }
            let mut auth = Vec::with_capacity(3 + username.len() + password.len());
            auth.push(1);
            auth.push(username.len() as u8);
            auth.extend_from_slice(username);
            auth.push(password.len() as u8);
            auth.extend_from_slice(password);
            stream.write_all(&auth).await.map_err(proxy_io_error)?;
            let mut auth_reply = [0u8; 2];
            stream
                .read_exact(&mut auth_reply)
                .await
                .map_err(proxy_io_error)?;
            if auth_reply != [1, 0] {
                return Err(NetworkError::ConnectionError(
                    "SOCKS5 username/password authentication failed".to_owned(),
                ));
            }
        }
        method => {
            return Err(NetworkError::ConnectionError(format!(
                "SOCKS5 proxy selected unsupported authentication method {method}"
            )));
        }
    }

    let mut request = vec![5, 1, 0];
    if let Ok(address) = target_host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        match address {
            IpAddr::V4(address) => {
                request.push(1);
                request.extend_from_slice(&address.octets());
            }
            IpAddr::V6(address) => {
                request.push(4);
                request.extend_from_slice(&address.octets());
            }
        }
    } else {
        let host = target_host.as_bytes();
        if host.is_empty() || host.len() > 255 {
            return Err(NetworkError::ConnectionError(
                "SOCKS5 target hostname must be 1 to 255 bytes".to_owned(),
            ));
        }
        request.push(3);
        request.push(host.len() as u8);
        request.extend_from_slice(host);
    }
    request.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&request).await.map_err(proxy_io_error)?;

    let mut reply = [0u8; 4];
    stream
        .read_exact(&mut reply)
        .await
        .map_err(proxy_io_error)?;
    if reply[0] != 5 || reply[2] != 0 {
        return Err(NetworkError::ConnectionError(
            "SOCKS5 proxy returned an invalid response".to_owned(),
        ));
    }
    if reply[1] != 0 {
        return Err(NetworkError::ConnectionError(format!(
            "SOCKS5 CONNECT failed with reply code {}",
            reply[1]
        )));
    }
    match reply[3] {
        1 => {
            let mut tail = [0u8; 6];
            stream.read_exact(&mut tail).await.map_err(proxy_io_error)?;
        }
        3 => {
            let mut length = [0u8; 1];
            stream
                .read_exact(&mut length)
                .await
                .map_err(proxy_io_error)?;
            let mut tail = vec![0u8; usize::from(length[0]) + 2];
            stream.read_exact(&mut tail).await.map_err(proxy_io_error)?;
        }
        4 => {
            let mut tail = [0u8; 18];
            stream.read_exact(&mut tail).await.map_err(proxy_io_error)?;
        }
        address_type => {
            return Err(NetworkError::ConnectionError(format!(
                "SOCKS5 proxy returned unknown address type {address_type}"
            )));
        }
    }
    Ok(())
}

fn format_authority(host: &str, port: u16) -> String {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

fn proxy_io_error(error: std::io::Error) -> NetworkError {
    NetworkError::ConnectionError(format!("proxy handshake failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;
    use tokio::net::TcpListener;
    use tokio::time::timeout;

    #[derive(Default)]
    struct Rec {
        events: Mutex<Vec<String>>,
        errors: Mutex<Vec<String>>,
    }
    impl Rec {
        fn log(&self) -> Vec<String> {
            self.events.lock().unwrap().clone()
        }
        fn errors(&self) -> Vec<String> {
            self.errors.lock().unwrap().clone()
        }
    }
    impl WebSocketListener for Rec {
        fn on_open(&self) {
            self.events.lock().unwrap().push("open".into());
        }
        fn on_text_message(&self, d: &[u8]) {
            self.events
                .lock()
                .unwrap()
                .push(format!("text:{}", String::from_utf8_lossy(d)));
        }
        fn on_binary_message(&self, d: &[u8]) {
            self.events.lock().unwrap().push(format!("bin:{}", d.len()));
        }
        fn on_error(&self, error: &NetworkError) {
            self.errors.lock().unwrap().push(error.to_string());
        }
        fn on_close(&self) {
            self.events.lock().unwrap().push("close".into());
        }
    }

    async fn wait_for(rec: &Rec, last: &str) {
        let reached = timeout(Duration::from_secs(5), async {
            while rec.log().last().map(String::as_str) != Some(last) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .is_ok();
        assert!(reached, "timed out waiting for {last}; got {:?}", rec.log());
    }

    fn opts(addr: std::net::SocketAddr) -> WebSocketOptions {
        WebSocketOptions {
            url: Url::parse(&format!("ws://{addr}/")).unwrap(),
            headers: vec![("X-Test".into(), "1".into())],
        }
    }

    #[tokio::test]
    async fn http_proxy_establishes_authenticated_connect_tunnel() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel::<String>();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut byte = [0u8; 1];
                if stream.read_exact(&mut byte).await.is_err() {
                    break;
                }
                request.push(byte[0]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let _ = seen_tx.send(String::from_utf8_lossy(&request).into_owned());
            let _ = stream
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await;
            tokio::time::sleep(Duration::from_millis(20)).await;
        });

        let proxy =
            NetworkProxyConfig::parse(&format!("http://test-user:test%40pass@{proxy_address}"))
                .unwrap();
        let stream = connect_via_proxy(&proxy, None, "chat.example", 443)
            .await
            .unwrap();
        drop(stream);
        let request = seen_rx.await.unwrap();
        assert!(request.starts_with("CONNECT chat.example:443 HTTP/1.1\r\n"));
        assert!(request.contains("Proxy-Authorization: Basic dGVzdC11c2VyOnRlc3RAcGFzcw==\r\n"));
    }

    #[tokio::test]
    async fn socks5_proxy_uses_remote_dns_and_username_password_auth() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel::<(Vec<u8>, String, u16)>();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut greeting = [0u8; 2];
            stream.read_exact(&mut greeting).await.unwrap();
            let mut methods = vec![0u8; usize::from(greeting[1])];
            stream.read_exact(&mut methods).await.unwrap();
            assert_eq!(greeting[0], 5);
            assert_eq!(methods, [0, 2]);
            stream.write_all(&[5, 2]).await.unwrap();

            let mut auth_header = [0u8; 2];
            stream.read_exact(&mut auth_header).await.unwrap();
            let mut username = vec![0u8; usize::from(auth_header[1])];
            stream.read_exact(&mut username).await.unwrap();
            let mut password_length = [0u8; 1];
            stream.read_exact(&mut password_length).await.unwrap();
            let mut password = vec![0u8; usize::from(password_length[0])];
            stream.read_exact(&mut password).await.unwrap();
            assert_eq!(auth_header[0], 1);
            assert_eq!(username, b"test-user");
            assert_eq!(password, b"test-pass");
            stream.write_all(&[1, 0]).await.unwrap();

            let mut request_header = [0u8; 5];
            stream.read_exact(&mut request_header).await.unwrap();
            assert_eq!(&request_header[..4], &[5, 1, 0, 3]);
            let mut host = vec![0u8; usize::from(request_header[4])];
            stream.read_exact(&mut host).await.unwrap();
            let mut port = [0u8; 2];
            stream.read_exact(&mut port).await.unwrap();
            let _ = seen_tx.send((
                request_header.to_vec(),
                String::from_utf8(host).unwrap(),
                u16::from_be_bytes(port),
            ));
            stream
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(20)).await;
        });

        let proxy =
            NetworkProxyConfig::parse(&format!("socks5://test-user:test-pass@{proxy_address}"))
                .unwrap();
        let stream = connect_via_proxy(&proxy, None, "chat.example", 443)
            .await
            .unwrap();
        drop(stream);
        let (header, host, port) = seen_rx.await.unwrap();
        assert_eq!(header[3], 3, "domain names must be resolved by the proxy");
        assert_eq!(host, "chat.example");
        assert_eq!(port, 443);
    }

    #[tokio::test]
    async fn websocket_pool_sends_connection_through_https_proxy() {
        let websocket_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let websocket_address = websocket_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = websocket_listener.accept().await.unwrap();
            let mut websocket = tokio_tungstenite::accept_async(stream).await.unwrap();
            while let Some(Ok(message)) = websocket.next().await {
                if message.is_text() {
                    websocket.send(message).await.unwrap();
                }
            }
        });

        let pki = crate::test_tls::TestPki::new();
        let acceptor = pki.acceptor();
        let Connector::Rustls(proxy_tls) = pki.client_connector() else {
            unreachable!("the test PKI always builds a rustls connector");
        };
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = proxy_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (tcp, _) = proxy_listener.accept().await.unwrap();
            let mut client = acceptor.accept(tcp).await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0u8; 1];
                client.read_exact(&mut byte).await.unwrap();
                request.push(byte[0]);
            }
            let mut server = TcpStream::connect(websocket_address).await.unwrap();
            client
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
            client.flush().await.unwrap();
            let _ = tokio::io::copy_bidirectional(&mut client, &mut server).await;
        });

        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t")
            .with_proxy_url(&format!("https://{proxy_address}"))
            .unwrap()
            .with_proxy_tls_config(proxy_tls);
        let handle = pool.create_socket(opts(websocket_address), rec.clone());
        wait_for(&rec, "open").await;
        handle.send_text(b"through the proxy").unwrap();
        wait_for(&rec, "text:through the proxy").await;
        handle.close();
        wait_for(&rec, "close").await;
    }

    #[tokio::test]
    async fn websocket_pool_sends_connection_through_http_proxy() {
        let websocket_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let websocket_address = websocket_listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = websocket_listener.accept().await.unwrap();
            let mut websocket = tokio_tungstenite::accept_async(stream).await.unwrap();
            while let Some(Ok(message)) = websocket.next().await {
                if message.is_text() {
                    websocket.send(message).await.unwrap();
                }
            }
        });

        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_address = proxy_listener.local_addr().unwrap();
        let (connect_tx, connect_rx) = tokio::sync::oneshot::channel::<String>();
        tokio::spawn(async move {
            let (mut client, _) = proxy_listener.accept().await.unwrap();
            let mut request = Vec::new();
            loop {
                let mut byte = [0u8; 1];
                if client.read_exact(&mut byte).await.is_err() {
                    return;
                }
                request.push(byte[0]);
                if request.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let request_text = String::from_utf8_lossy(&request).into_owned();
            let authority = request_text
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap()
                .to_owned();
            let _ = connect_tx.send(request_text);
            let mut upstream = TcpStream::connect(authority).await.unwrap();
            client
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
            let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
        });

        let diagnostics = NetworkDiagnostics::default();
        let pool = WebSocketPool::new("proxy-e2e")
            .with_proxy_url(&format!("http://{proxy_address}"))
            .unwrap()
            .with_diagnostics(diagnostics.clone());
        let listener = Arc::new(Rec::default());
        let handle = pool.create_socket(opts(websocket_address), listener.clone());
        wait_for(&listener, "open").await;
        handle.send_text(b"through-proxy").unwrap();
        wait_for(&listener, "text:through-proxy").await;
        handle.close();
        wait_for(&listener, "close").await;

        let connect_request = timeout(Duration::from_secs(2), connect_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(connect_request.starts_with(&format!("CONNECT {websocket_address} HTTP/1.1\r\n")));
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.websocket_proxy_attempts, 1);
        assert_eq!(snapshot.websocket_proxy_failures, 0);
        assert_eq!(snapshot.websocket_connections_opened, 1);
        assert_eq!(snapshot.websocket_bytes_sent, b"through-proxy".len() as u64);
        assert_eq!(
            snapshot.websocket_bytes_received,
            b"through-proxy".len() as u64
        );
    }

    #[tokio::test]
    async fn failed_proxy_connection_is_reported_in_diagnostics() {
        let unavailable_address = "127.0.0.1:0".parse().unwrap();
        let diagnostics = NetworkDiagnostics::default();
        let pool = WebSocketPool::new("proxy-failure")
            .with_proxy_url("http://127.0.0.1:0")
            .unwrap()
            .with_diagnostics(diagnostics.clone());
        let listener = Arc::new(Rec::default());
        let _handle = pool.create_socket(opts(unavailable_address), listener.clone());
        wait_for(&listener, "close").await;

        assert_eq!(listener.errors().len(), 1);
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.websocket_proxy_attempts, 1);
        assert_eq!(snapshot.websocket_proxy_failures, 1);
        assert_eq!(snapshot.websocket_connections_failed, 1);
    }

    #[tokio::test]
    async fn echo_roundtrip_and_local_close() {
        let diagnostics = NetworkDiagnostics::default();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            while let Some(Ok(m)) = ws.next().await {
                if m.is_text() {
                    ws.send(m).await.unwrap();
                }
            }
        });
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_diagnostics(diagnostics.clone());
        let h = pool.create_socket(opts(addr), rec.clone());
        wait_for(&rec, "open").await;
        h.send_text(b"hi").unwrap();
        wait_for(&rec, "text:hi").await;
        h.close();
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["open", "text:hi", "close"]);
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.websocket_connect_attempts, 1);
        assert_eq!(snapshot.websocket_connections_opened, 1);
        assert_eq!(snapshot.websocket_connections_closed, 1);
        assert_eq!(snapshot.websocket_bytes_sent, 2);
        assert_eq!(snapshot.websocket_bytes_received, 2);
        assert_eq!(snapshot.websocket_connections_failed, 0);
        assert_eq!(snapshot.websocket_address_attempts, 1);
        assert_eq!(snapshot.websocket_address_failures, 0);
        assert_eq!(snapshot.websocket_proxy_attempts, 0);
    }

    #[tokio::test]
    async fn server_close_notifies_once() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            let _ = ws.close(None).await;
        });
        let rec = Arc::new(Rec::default());
        let _h = WebSocketPool::new("t").create_socket(opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(rec.log(), ["open", "close"]);
    }

    #[tokio::test]
    async fn abrupt_disconnect_notifies_close() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(s).await.unwrap();
            drop(ws); // TCP reset without a close frame
        });
        let rec = Arc::new(Rec::default());
        let _h = WebSocketPool::new("t").create_socket(opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["open", "close"]);
    }

    #[tokio::test]
    async fn failed_connection_still_notifies_close() {
        let diagnostics = NetworkDiagnostics::default();
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        drop(l);
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_diagnostics(diagnostics.clone());
        let _h = pool.create_socket(opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["close"]);
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.websocket_connect_attempts, 1);
        assert_eq!(snapshot.websocket_connections_failed, 1);
        assert_eq!(snapshot.websocket_connections_closed, 1);
    }

    #[tokio::test]
    async fn a_server_that_goes_silent_is_closed() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            // held open and never read, so pings get no answer
            let _ws = tokio_tungstenite::accept_async(s).await.unwrap();
            std::future::pending::<()>().await;
        });
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_heartbeat(HeartbeatPolicy {
            idle: Duration::from_millis(100),
            probe_interval: Duration::from_millis(50),
            max_probes: 2,
        });
        let _h = pool.create_socket(opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log().first().map(String::as_str), Some("open"));
    }

    #[tokio::test]
    async fn a_handshake_that_never_finishes_times_out() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (_held, _) = l.accept().await.unwrap();
            std::future::pending::<()>().await;
        });
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_connect_timeout(Duration::from_millis(200));
        let _h = pool.create_socket(opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert!(!rec.log().iter().any(|entry| entry == "open"));
    }

    #[tokio::test]
    async fn dropping_last_handle_closes() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            let (s, _) = l.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            while ws.next().await.is_some() {}
        });
        let rec = Arc::new(Rec::default());
        let h = WebSocketPool::new("t").create_socket(opts(addr), rec.clone());
        wait_for(&rec, "open").await;
        let h2 = h.clone();
        drop(h);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(rec.log(), ["open"], "a clone is still alive");
        drop(h2);
        wait_for(&rec, "close").await;
    }

    /// `wss://` must be attempted, not rejected up front because no TLS backend
    /// was compiled in. The peer here is plain TCP, so the TLS handshake fails.
    #[tokio::test]
    async fn wss_is_supported_by_the_build() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                drop(s);
            }
        });
        let err = tokio_tungstenite::connect_async(format!("wss://{addr}/"))
            .await
            .unwrap_err()
            .to_string();
        assert!(!err.contains("not compiled in"), "{err}");
    }

    /// `wss://` echo server presenting `pki`'s certificate.
    async fn serve_wss(pki: &crate::test_tls::TestPki) -> std::net::SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        let acceptor = pki.acceptor();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = l.accept().await {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(tls) = acceptor.accept(tcp).await else {
                        return;
                    };
                    let Ok(mut ws) = tokio_tungstenite::accept_async(tls).await else {
                        return;
                    };
                    while let Some(Ok(m)) = ws.next().await {
                        if m.is_text() {
                            let _ = ws.send(m).await;
                        }
                    }
                });
            }
        });
        addr
    }

    /// The rejection must be caused by certificate validation, not by some
    /// unrelated connection failure.
    fn assert_error_contains(rec: &Rec, needle: &str) {
        let errors = rec.errors();
        assert!(
            errors.iter().any(|e| e.contains(needle)),
            "expected an error containing {needle:?}, got {errors:?}"
        );
    }

    fn wss_opts(addr: std::net::SocketAddr) -> WebSocketOptions {
        WebSocketOptions {
            url: Url::parse(&format!("wss://{addr}/")).unwrap(),
            headers: Vec::new(),
        }
    }

    #[tokio::test]
    async fn wss_rejects_a_certificate_from_an_untrusted_ca() {
        let addr = serve_wss(&crate::test_tls::TestPki::new()).await;
        let rec = Arc::new(Rec::default());
        // Default pool: only the operating-system roots are trusted.
        let _h = WebSocketPool::new("t").create_socket(wss_opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["close"], "must never have opened");
        assert_error_contains(&rec, "UnknownIssuer");
    }

    #[tokio::test]
    async fn wss_rejects_a_certificate_from_a_different_ca() {
        let server = crate::test_tls::TestPki::new();
        let other = crate::test_tls::TestPki::new();
        let addr = serve_wss(&server).await;
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_connector(other.client_connector());
        let _h = pool.create_socket(wss_opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["close"]);
        assert_error_contains(&rec, "UnknownIssuer");
    }

    #[tokio::test]
    async fn wss_rejects_a_certificate_for_another_hostname() {
        let pki = crate::test_tls::TestPki::new_with_mismatched_name();
        let addr = serve_wss(&pki).await;
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_connector(pki.client_connector());
        let _h = pool.create_socket(wss_opts(addr), rec.clone());
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["close"]);
        assert_error_contains(&rec, "certificate not valid for name");
    }

    #[tokio::test]
    async fn wss_accepts_a_certificate_from_a_trusted_ca() {
        let pki = crate::test_tls::TestPki::new();
        let addr = serve_wss(&pki).await;
        let rec = Arc::new(Rec::default());
        let pool = WebSocketPool::new("t").with_connector(pki.client_connector());
        let h = pool.create_socket(wss_opts(addr), rec.clone());
        wait_for(&rec, "open").await;
        h.send_text(b"hi").unwrap();
        wait_for(&rec, "text:hi").await;
        h.close();
        wait_for(&rec, "close").await;
        assert_eq!(rec.log(), ["open", "text:hi", "close"]);
    }
}
