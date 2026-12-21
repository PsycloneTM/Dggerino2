// SPDX-License-Identifier: MIT
//! Lightweight, shareable counters for network activity.
//!
//! Counters are intentionally aggregate-only: they never retain URLs, headers,
//! request bodies, credentials, or user data.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Default)]
struct Counters {
    http_requests_started: AtomicU64,
    http_requests_succeeded: AtomicU64,
    http_requests_failed: AtomicU64,
    http_timeouts: AtomicU64,
    websocket_connect_attempts: AtomicU64,
    websocket_connections_opened: AtomicU64,
    websocket_connections_failed: AtomicU64,
    websocket_connections_closed: AtomicU64,
    websocket_bytes_sent: AtomicU64,
    websocket_bytes_received: AtomicU64,
    websocket_dns_failures: AtomicU64,
    websocket_address_attempts: AtomicU64,
    websocket_address_failures: AtomicU64,
    websocket_proxy_attempts: AtomicU64,
    websocket_proxy_failures: AtomicU64,
}

/// Shared network counters. Clones observe and update the same counters.
#[derive(Debug, Clone, Default)]
pub struct NetworkDiagnostics {
    counters: Arc<Counters>,
}

/// Point-in-time snapshot of [`NetworkDiagnostics`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetworkDiagnosticsSnapshot {
    /// HTTP requests started.
    pub http_requests_started: u64,
    /// HTTP responses without a 4xx/5xx status (including redirects).
    pub http_requests_succeeded: u64,
    /// HTTP requests that failed at the transport or HTTP-status level.
    pub http_requests_failed: u64,
    /// HTTP requests that timed out.
    pub http_timeouts: u64,
    /// WebSocket connection attempts started.
    pub websocket_connect_attempts: u64,
    /// WebSocket handshakes completed.
    pub websocket_connections_opened: u64,
    /// WebSocket connection attempts or active connections that failed.
    pub websocket_connections_failed: u64,
    /// WebSocket attempts/connections that reached their terminal callback.
    pub websocket_connections_closed: u64,
    /// Bytes queued for WebSocket transmission.
    pub websocket_bytes_sent: u64,
    /// Bytes received from WebSocket peers.
    pub websocket_bytes_received: u64,
    /// Direct WebSocket DNS lookups that failed or returned no addresses.
    pub websocket_dns_failures: u64,
    /// Direct WebSocket endpoint connection/handshake attempts.
    pub websocket_address_attempts: u64,
    /// Direct WebSocket endpoint attempts that failed before opening.
    pub websocket_address_failures: u64,
    /// WebSocket connections routed through a configured proxy.
    pub websocket_proxy_attempts: u64,
    /// Proxy TCP connections or proxy tunnel handshakes that failed.
    pub websocket_proxy_failures: u64,
}

impl NetworkDiagnostics {
    /// Returns an immutable snapshot of all counters.
    #[must_use]
    pub fn snapshot(&self) -> NetworkDiagnosticsSnapshot {
        let load = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        NetworkDiagnosticsSnapshot {
            http_requests_started: load(&self.counters.http_requests_started),
            http_requests_succeeded: load(&self.counters.http_requests_succeeded),
            http_requests_failed: load(&self.counters.http_requests_failed),
            http_timeouts: load(&self.counters.http_timeouts),
            websocket_connect_attempts: load(&self.counters.websocket_connect_attempts),
            websocket_connections_opened: load(&self.counters.websocket_connections_opened),
            websocket_connections_failed: load(&self.counters.websocket_connections_failed),
            websocket_connections_closed: load(&self.counters.websocket_connections_closed),
            websocket_bytes_sent: load(&self.counters.websocket_bytes_sent),
            websocket_bytes_received: load(&self.counters.websocket_bytes_received),
            websocket_dns_failures: load(&self.counters.websocket_dns_failures),
            websocket_address_attempts: load(&self.counters.websocket_address_attempts),
            websocket_address_failures: load(&self.counters.websocket_address_failures),
            websocket_proxy_attempts: load(&self.counters.websocket_proxy_attempts),
            websocket_proxy_failures: load(&self.counters.websocket_proxy_failures),
        }
    }

    pub(crate) fn http_started(&self) {
        self.counters
            .http_requests_started
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn http_succeeded(&self) {
        self.counters
            .http_requests_succeeded
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn http_failed(&self) {
        self.counters
            .http_requests_failed
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn http_timed_out(&self) {
        self.counters.http_timeouts.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_attempted(&self) {
        self.counters
            .websocket_connect_attempts
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_opened(&self) {
        self.counters
            .websocket_connections_opened
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_failed(&self) {
        self.counters
            .websocket_connections_failed
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_closed(&self) {
        self.counters
            .websocket_connections_closed
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_sent(&self, bytes: usize) {
        self.counters
            .websocket_bytes_sent
            .fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub(crate) fn websocket_received(&self, bytes: usize) {
        self.counters
            .websocket_bytes_received
            .fetch_add(bytes as u64, Ordering::Relaxed);
    }

    pub(crate) fn websocket_dns_failed(&self) {
        self.counters
            .websocket_dns_failures
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_address_attempted(&self) {
        self.counters
            .websocket_address_attempts
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_address_failed(&self) {
        self.counters
            .websocket_address_failures
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_proxy_attempted(&self) {
        self.counters
            .websocket_proxy_attempts
            .fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn websocket_proxy_failed(&self) {
        self.counters
            .websocket_proxy_failures
            .fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::NetworkDiagnostics;

    #[test]
    fn clones_share_counters_and_snapshot_is_independent() {
        let diagnostics = NetworkDiagnostics::default();
        let clone = diagnostics.clone();
        clone.http_started();
        clone.http_succeeded();
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.http_requests_started, 1);
        assert_eq!(snapshot.http_requests_succeeded, 1);
        diagnostics.http_failed();
        assert_eq!(snapshot.http_requests_failed, 0);
        assert_eq!(diagnostics.snapshot().http_requests_failed, 1);
    }

    #[test]
    fn websocket_diagnostics_track_dns_endpoints_and_proxy_failures() {
        let diagnostics = NetworkDiagnostics::default();
        diagnostics.websocket_dns_failed();
        diagnostics.websocket_address_attempted();
        diagnostics.websocket_address_failed();
        diagnostics.websocket_proxy_attempted();
        diagnostics.websocket_proxy_failed();

        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.websocket_dns_failures, 1);
        assert_eq!(snapshot.websocket_address_attempts, 1);
        assert_eq!(snapshot.websocket_address_failures, 1);
        assert_eq!(snapshot.websocket_proxy_attempts, 1);
        assert_eq!(snapshot.websocket_proxy_failures, 1);
    }
}
