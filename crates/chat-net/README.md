# chat-net

HTTP client wrapper, websocket pool with backoff, live-update pub/sub plumbing, proxy configuration.

> **2026-12-20:** the full workspace tests (462) were run and passed with Rust 1.100.1 on x86_64 Linux.
> Notes below that say tests were not run or compiled are older than this.

- **Replaces (C++):** `common/network/*`, `common/websockets/**`, `providers/liveupdates/*`, `providers/NetworkConfigurationProvider`, `util/HttpServer`
- **Owning WP:** WP-102
- **Tests to port:** `NetworkCommon`, `NetworkRequest`, `NetworkResult`, `WebSocketPool`, `BalancedResolverResults`, `BasicPubSub`
- **Planned dependencies (plan section 4.2):** chat-util (+ tokio, reqwest, tokio-tungstenite per plan section 5)
- **Status:** IN PROGRESS. HTTP, WebSocket, backoff and pub/sub implementations are present. Balanced IPv4/IPv6 DNS ordering is wired into direct WebSocket dialing. The `CHATTERINO2_PROXY_URL` setting configures HTTP(S)/SOCKS5 for HTTP requests and HTTP CONNECT/SOCKS5 tunnels for WebSockets, including proxy credentials and remote SOCKS5 DNS. A loopback-only callback server, legacy header-list parsing and aggregate diagnostics are included. Runtime validation on the pinned toolchain remains outstanding.

## Verified

Run from `rust/` with Rust 1.97.1 (Ubuntu packages). `rust-toolchain.toml` pins 1.100.1, which was not available in that environment, so nothing here has been run on the pinned toolchain; GitHub Actions is the authoritative check.

- Before the TLS and PubSub-lifecycle edits listed last under "Fixes after review": `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` (283 passed, `chat-net`: 28) and `cargo build --workspace --release --locked` were all clean.
- After those edits, and after the `connecting`-id and TLS-test changes below: `cargo fmt --all --check` and `cargo clippy -p chat-net --all-targets --locked -- -D warnings` are clean and the crate compiles with its tests (`cargo check -p chat-net --all-targets`). **The tests themselves were not run**, and the full workspace Clippy, test and release build were not repeated. Run the four CI commands before merging; the new tests have never executed.
- TLS was also checked by hand earlier against a local `openssl s_server` with a private CA (untrusted certificate rejected with `UnknownIssuer`; with the CA trusted, `https://` returned 200 and `wss://` completed its handshake). The automated tests below cover the same cases without `openssl`.

## Modules

| File | Contents |
|------|----------|
| `src/request.rs` | `NetworkClient` (GET/POST/PUT/DELETE/PATCH, `get_json`/`post_json`) + `RequestBuilder` (headers, body, JSON, timeout, `send()`); legacy `parse_header_list` helper |
| `src/proxy.rs` | `NetworkProxyConfig` with redacted HTTP/HTTPS/SOCKS5 credentials and `CHATTERINO2_PROXY_URL` support |
| `src/diagnostics.rs` | Shared atomic counters for HTTP requests and WebSocket connections/bytes |
| `src/http_server.rs` | Loopback-only `HttpServer` for short-lived OAuth/auth callbacks |
| `src/backoff.rs` | `fetch_with_backoff_result` and the callback variant `fetch_with_backoff`; retries HTTP 429 using `chat_util::backoff::ExponentialBackoff` |
| `src/websocket.rs` | `WebSocketPool`, `WebSocketHandle`, `WebSocketListener` using `tokio-tungstenite` |
| `src/stream.rs` | `StreamConnector`: a plain or TLS TCP stream, directly (balanced DNS) or through the proxy; used by Twitch IRC |
| `src/test_tls.rs` | Test-only: in-memory CA and `localhost` server certificate (`rcgen`), rustls acceptor and client connector |
| `src/pubsub.rs` | `Subscription`, `PubSubManager` (port of `BasicPubSubManager`/`BasicPubSubClient`) |

## Fixes after review

- **PubSub never subscribed.** `subscribe` queued topics in a pending list that nothing drained, and `try_subscribe` only checked for duplicates. Re-implemented from the C++: pending queue drained on connection open, per-connection limit (`DEFAULT_MAX_SUBSCRIPTIONS` = 100), resubscription when an open connection closes, retry with backoff when a connection fails before opening, one connection attempt at a time. `PubSubManager::new` now returns a `Result` and methods take `&self`. The old `PubSubClient` trait was unused and removed.
- **WebSocket could not connect.** A hand-built `http::Request` lacked the handshake headers, so tungstenite rejected it. Now built with `IntoClientRequest`.
- **WebSocket `on_close`** is now called exactly once on every exit path (clean close, stream/send error, local close, failed connect).
- **HTTP errors.** `fetch_with_backoff` called `on_success` for 4xx/5xx and for a 429 that outlasted its retries; those now call `on_error`. `get_json`/`post_json` no longer parse the body of an error response. Wrapped errors no longer show a doubled `ConnectionError: ConnectionError:` prefix.
- **Timeouts** are reported as `NetworkError::Timeout` (they were always `ConnectionError`).
- **Balanced DNS dialing.** Direct WebSocket connections resolve hostnames with Tokio, order IPv6/IPv4 endpoints through `BalancedResolverResults`, and try each endpoint before failing. The URL hostname remains in the handshake request for TLS SNI and certificate verification. When a proxy is configured, target DNS is delegated to the proxy; SOCKS5 sends the hostname as a domain address.
- **Proxy configuration.** `NetworkClient::new()` and `WebSocketPool::new()` read `CHATTERINO2_PROXY_URL`. HTTP requests support HTTP, HTTPS and SOCKS5 proxies; WebSockets support HTTP CONNECT (over plain or TLS connections to the proxy) and SOCKS5, including Basic and SOCKS5 username/password authentication. SOCKS5 sends target hostnames to the proxy for remote DNS. An end-to-end loopback test verifies a WebSocket round-trip through an HTTP CONNECT proxy. Explicit configuration and proxy bypass are available. Credentials are redacted from debug output. `WebSocketPool::with_proxy_tls_config` sets the trust used for an HTTPS proxy.
- **Local callback server.** `HttpServer` binds only to `127.0.0.1`, returns the raw path/query to a callback, limits headers/body/keep-alive requests, and stops active handlers when dropped.
- **Diagnostics.** `NetworkDiagnostics` provides shared aggregate snapshots for request outcomes/timeouts and WebSocket attempts, opens, failures, closures, byte counts, direct DNS failures, direct endpoint attempts/failures, and proxy attempts/failures. It stores no URLs, headers, credentials or message contents.
- **`RequestBuilder::json`** no longer sends `null` when serialization fails; `send` returns `ParseError`.

## Key design decisions

- No `fastrand` dependency — 429 retries add up to 25% random jitter (never shortening the wait), seeded from the std hasher's per-process keys; `Retry-After` (seconds or HTTP-date, clamped to 120 s) overrides the exponential delay
- `Arc<dyn WebSocketListener>` for listener sharing across async tasks
- `Mutex<HashSet<S>>` + `Arc<AtomicBool>` in `PubSubClientImpl` for thread-safe subscription tracking
- Removed `Default` impl on `NetworkClient` (used `expect()` which clippy forbids)

- **TLS.** `https://` and `wss://` previously failed (no TLS backend compiled in). Both crates now use rustls with native roots; `Cargo.lock` changed accordingly. Connection errors now include the underlying cause (for example a certificate failure) instead of only "error sending request".
- **PubSub reconnect race.** A subscription made while a retry was waiting out its backoff opened a connection immediately, and the retry timer then opened another, possibly empty, one. A `reconnect_scheduled` flag now gates every path, and the timer only connects if topics are still pending.
- **PubSub `adding_client` race.** One global flag was cleared by *any* connection closing, so an old connection closing while a newer one was still connecting allowed a second attempt. The flag is now `connecting: Option<usize>`: only the connecting connection's own open/close clears it, and a close for an unknown id changes nothing.
- **Automated TLS tests.** `https://` and `wss://` are each tested against an in-process TLS server with a throw-away CA: a server certificate from an unknown CA is rejected, one from a *different* trusted CA is rejected, and one from the configured CA is accepted. To make this possible without touching the system trust store, `NetworkClient::with_root_certificate_pem` and `WebSocketPool::with_connector` were added; production code keeps using the OS roots by default. New dev-dependencies: `rcgen` 0.13 and `tokio-rustls` 0.25 (already in the lockfile through `tokio-tungstenite`).
- **PubSub after `stop()`.** `subscribe` on a stopped manager used to queue a topic that could never be sent; it is now ignored.

## Deviations from C++

- `PubSubManager::unsubscribe` also drops the topic from the pending queue (C++ would still subscribe it once a connection opened).
- After a failed connection attempt no retry is scheduled when nothing is left to subscribe (C++ retries unconditionally).

## Known limitations / unported behavior

- `BalancedResolverResults` is ported and integrated into direct WebSocket dialing; the original empty case and all IPv4/IPv6 ordering scenarios are represented in grouped Rust tests, including four reset cycles per ordering. When using a proxy, DNS for the target is delegated to that proxy, so endpoint balancing applies to direct connections only.
- Connection establishment (TCP, TLS, WebSocket upgrade) has a combined deadline (`DEFAULT_CONNECT_TIMEOUT`, 30 s; `WebSocketPool::with_connect_timeout`) and is cancelled by `close()`/dropping the last handle (the close signal is a separate `watch` channel, so a full send queue cannot swallow it). On timeout/error `on_error` then `on_close` run, never `on_open`.
- Outbound messages use a bounded queue (`DEFAULT_SEND_QUEUE_CAPACITY` = 1024; `with_send_queue_capacity`). `WebSocketHandle::send_text` returns `Result<(), SendError>` (`QueueFull`/`Closed`). Messages queued before open are sent on open; `close()` discards what is still queued.
- Optional active heartbeat (`WebSocketPool::with_heartbeat(HeartbeatPolicy)`, off by default): ports the C++ health check (ping after 60 s idle, then every 5 s, fail after 3 unanswered probes; any text/binary message or pong resets it).
- `WebSocketListener::on_error` (default no-op) reports why a connection or attempt failed; the TLS tests use it to assert the exact certificate error.
- The resolver, proxy, HTTP server and diagnostics regression tests in this update were not run in the authoring sandbox (no Rust toolchain). Re-run `cargo fmt`, Clippy, `cargo test` and `cargo deny` on the pinned toolchain after integration. SOCKS5 support adds the `reqwest` `socks` feature and its locked `tokio-socks` dependency; verify this lockfile with `cargo check --locked`.
- `WebSocketListener` callbacks run on the socket task; the pubsub message handler must not block.
- `PubSubManager` does not enable the heartbeat of WebSockets by itself; configure it on the `WebSocketPool` it is given.
- `PubSubManager::with_ping` and the silence limit count every message of the server as a sign of life; the C++ clients only count its answers to pings or its heartbeats.
- Certificate trust comes from the operating system store (`rustls-tls-native-roots`), chosen over the bundled `webpki-roots` because `deny.toml` allows only permissive licences and `webpki-roots` is CDLA-licensed. `reqwest` and `tokio-tungstenite` use different rustls versions, so two copies are in the lockfile (`multiple-versions = "warn"`). `cargo deny` has not been run on the new dependency set.

This crate has dependencies so that `Cargo.lock` stays valid. Add each one with the WP that
needs it. Core crates must not depend on any UI toolkit (plan section 3.5).
