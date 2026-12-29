// SPDX-License-Identifier: MIT
//! TCP streams for protocols that are neither HTTP nor WebSocket, such as IRC. They follow the
//! same proxy setting and DNS balancing as WebSockets.

use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, lookup_host};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::{ClientConfig, pki_types::ServerName};

use crate::proxy::NetworkProxyConfig;
use crate::resolver::{BalancedResolverResults, ResolverEntry};
use crate::types::NetworkError;
use crate::websocket::{BoxedTransport, connect_via_proxy, native_tls_config};

const ADDRESS_TIMEOUT: Duration = Duration::from_secs(5);

/// A connected stream.
pub trait NetworkStream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> NetworkStream for T {}

/// Opens plain or TLS streams, directly or through the configured proxy.
#[derive(Debug, Clone, Default)]
pub struct StreamConnector {
    proxy: Option<NetworkProxyConfig>,
    tls: Option<Arc<ClientConfig>>,
}

impl StreamConnector {
    /// Connects directly and trusts the operating system's certificates.
    pub fn direct() -> Self {
        Self::default()
    }

    /// Uses the proxy in `CHATTERINO2_PROXY_URL`, if one is set.
    pub fn from_env() -> Result<Self, NetworkError> {
        Ok(Self {
            proxy: NetworkProxyConfig::from_env()?,
            tls: None,
        })
    }

    /// Uses `config` for TLS with the target instead of the operating system's certificates.
    #[must_use]
    pub fn with_tls_config(mut self, config: Arc<ClientConfig>) -> Self {
        self.tls = Some(config);
        self
    }

    /// Connects to `host`, with TLS if `secure`. The caller sets a deadline for the whole attempt.
    pub async fn connect(
        &self,
        host: &str,
        port: u16,
        secure: bool,
    ) -> Result<Box<dyn NetworkStream>, NetworkError> {
        let tcp: BoxedTransport = match &self.proxy {
            // The proxy resolves the name, so it doesn't leak to the local DNS server.
            Some(proxy) => connect_via_proxy(proxy, None, host, port).await?,
            None => Box::new(connect_direct(host, port).await?),
        };
        if !secure {
            return Ok(Box::new(tcp));
        }

        let config = match &self.tls {
            Some(config) => config.clone(),
            None => native_tls_config()?,
        };
        let name = ServerName::try_from(host.to_owned())
            .map_err(|_| error(format!("{host} is not a valid TLS name")))?;
        let tls = TlsConnector::from(config)
            .connect(name, tcp)
            .await
            .map_err(|e| error(format!("TLS handshake with {host}:{port} failed: {e}")))?;
        Ok(Box::new(tls))
    }
}

fn error(message: String) -> NetworkError {
    NetworkError::ConnectionError(message)
}

async fn connect_direct(host: &str, port: u16) -> Result<TcpStream, NetworkError> {
    let entries: Vec<_> = lookup_host((host, port))
        .await
        .map_err(|e| error(format!("DNS lookup for {host}:{port} failed: {e}")))?
        .map(|endpoint| ResolverEntry::new(endpoint, host, port.to_string()))
        .collect();

    let mut results = BalancedResolverResults::new(entries);
    let mut last_error = format!("DNS lookup for {host}:{port} returned no addresses");
    while let Some(entry) = results.advance_entry() {
        let endpoint = entry.endpoint;
        match tokio::time::timeout(ADDRESS_TIMEOUT, TcpStream::connect(endpoint)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(e)) => last_error = format!("TCP connect to {endpoint} failed: {e}"),
            Err(_) => last_error = format!("TCP connect to {endpoint} timed out"),
        }
    }
    Err(error(last_error))
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::Connector;

    use super::*;
    use crate::test_tls::TestPki;

    /// Echoes four bytes over TLS, for one client.
    async fn serve(pki: &TestPki) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let acceptor = pki.acceptor();
        tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            if let Ok(mut tls) = acceptor.accept(tcp).await {
                let mut data = [0; 4];
                tls.read_exact(&mut data).await.unwrap();
                tls.write_all(&data).await.unwrap();
                tls.flush().await.unwrap();
            }
        });
        port
    }

    fn trusting(pki: &TestPki) -> StreamConnector {
        let Connector::Rustls(config) = pki.client_connector() else {
            unreachable!("the test connector uses rustls");
        };
        StreamConnector::direct().with_tls_config(config)
    }

    #[tokio::test]
    async fn tls_round_trip() {
        let pki = TestPki::new();
        let port = serve(&pki).await;
        let mut stream = trusting(&pki)
            .connect("localhost", port, true)
            .await
            .unwrap();
        stream.write_all(b"ping").await.unwrap();
        stream.flush().await.unwrap();
        let mut data = [0; 4];
        stream.read_exact(&mut data).await.unwrap();
        assert_eq!(&data, b"ping");
    }

    #[tokio::test]
    async fn tls_rejects_an_unknown_ca() {
        let port = serve(&TestPki::new()).await;
        let result = trusting(&TestPki::new())
            .connect("localhost", port, true)
            .await;
        let message = result.err().unwrap().to_string();
        assert!(message.contains("TLS handshake"), "{message}");
    }

    #[tokio::test]
    async fn refused_connection_is_an_error() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let result = StreamConnector::direct()
            .connect("127.0.0.1", port, false)
            .await;
        assert!(result.is_err());
    }
}
