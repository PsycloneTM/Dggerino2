// SPDX-License-Identifier: MIT
//! Explicit proxy configuration shared by HTTP and WebSocket transports.

use percent_encoding::percent_decode_str;
use url::Url;

use crate::types::NetworkError;

/// Supported proxy transport schemes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProxyKind {
    /// HTTP proxy (also used for HTTPS destinations via CONNECT).
    Http,
    /// HTTPS proxy: the client-to-proxy connection is itself TLS.
    Https,
    /// SOCKS5 proxy. Hostnames are sent to the proxy for remote resolution.
    Socks5,
}

/// Parsed proxy URL, including optional URL-encoded credentials.
///
/// Credentials are never included in its debug representation.
#[derive(Clone)]
pub struct NetworkProxyConfig {
    url: Url,
    kind: ProxyKind,
}

impl std::fmt::Debug for NetworkProxyConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkProxyConfig")
            .field("kind", &self.kind)
            .field("host", &self.url.host_str())
            .field("port", &self.url.port_or_known_default())
            .field("has_username", &!self.url.username().is_empty())
            .field("has_password", &self.url.password().is_some())
            .finish()
    }
}

impl NetworkProxyConfig {
    /// Parses an HTTP, HTTPS or SOCKS5 proxy URL.
    ///
    /// URLs may contain user information, e.g. `http://user:pass@proxy:8080`.
    /// An omitted port defaults to 1080 to match the original C++ application.
    pub fn parse(value: &str) -> Result<Self, NetworkError> {
        let value = value.trim();
        // `Url` reads `http:///name` as host `name`; `QUrl` in the C++ app sees an empty host.
        if value
            .split_once("://")
            .is_some_and(|(_, rest)| rest.starts_with(['/', '\\']))
        {
            return Err(NetworkError::ConnectionError(
                "proxy URL must contain a host".to_owned(),
            ));
        }
        let mut url = Url::parse(value)
            .map_err(|_| NetworkError::ConnectionError("invalid proxy URL".to_owned()))?;
        let kind = match url.scheme().to_ascii_lowercase().as_str() {
            "http" => ProxyKind::Http,
            "https" => ProxyKind::Https,
            "socks5" | "socks5h" => ProxyKind::Socks5,
            _ => {
                return Err(NetworkError::ConnectionError(
                    "proxy URL must use http://, https:// or socks5://".to_owned(),
                ));
            }
        };
        if url.host_str().is_none() || url.cannot_be_a_base() {
            return Err(NetworkError::ConnectionError(
                "proxy URL must contain a host".to_owned(),
            ));
        }
        // `Url::port()` is also `None` for an explicit scheme default (`:443`
        // on `https`), which must not be replaced.
        if url.port().is_none() && !has_explicit_port(value) {
            // Match QNetworkProxy's legacy fallback port in the C++ app.
            let _ = url.set_port(Some(1080));
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(NetworkError::ConnectionError(
                "proxy URL must not contain a query or fragment".to_owned(),
            ));
        }
        if !url.path().is_empty() && url.path() != "/" {
            return Err(NetworkError::ConnectionError(
                "proxy URL must not contain a path".to_owned(),
            ));
        }
        Ok(Self { url, kind })
    }

    /// Returns the proxy transport kind.
    #[must_use]
    pub fn kind(&self) -> ProxyKind {
        self.kind
    }

    /// Returns the proxy hostname or IP address.
    pub(crate) fn host(&self) -> &str {
        // `Url::host_str()` keeps brackets around IPv6 literals; Tokio's
        // `(host, port)` socket lookup expects the unbracketed address.
        let host = self.url.host_str().unwrap_or_default();
        host.strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(host)
    }

    /// Returns the configured proxy port (including the legacy default).
    #[must_use]
    pub fn port(&self) -> u16 {
        self.url.port_or_known_default().unwrap_or(1080)
    }

    /// Returns decoded credentials, if either component was provided.
    pub(crate) fn credentials(&self) -> Option<(String, String)> {
        if self.url.username().is_empty() && self.url.password().is_none() {
            return None;
        }
        let username = percent_decode_str(self.url.username())
            .decode_utf8_lossy()
            .into_owned();
        let password = self
            .url
            .password()
            .map(|value| percent_decode_str(value).decode_utf8_lossy().into_owned())
            .unwrap_or_default();
        Some((username, password))
    }

    /// Creates a reqwest proxy configuration.
    pub(crate) fn to_reqwest(&self) -> Result<reqwest::Proxy, NetworkError> {
        let mut url = self.url.clone();
        if self.kind == ProxyKind::Socks5 && url.scheme() == "socks5" {
            // Qt's application proxy resolves SOCKS5 hostnames at the proxy by
            // default. reqwest distinguishes local-DNS socks5 from remote-DNS
            // socks5h, so normalize to socks5h to preserve that behavior.
            url.set_scheme("socks5h").map_err(|_| {
                NetworkError::ConnectionError("invalid SOCKS5 proxy scheme".to_owned())
            })?;
        }
        reqwest::Proxy::all(url.as_str())
            .map_err(|_| NetworkError::ConnectionError("invalid proxy configuration".to_owned()))
    }

    /// Reads `CHATTERINO2_PROXY_URL`, matching the C++ environment contract.
    /// An unset or empty variable means direct networking.
    pub fn from_env() -> Result<Option<Self>, NetworkError> {
        let Ok(value) = std::env::var("CHATTERINO2_PROXY_URL") else {
            return Ok(None);
        };
        if value.trim().is_empty() {
            return Ok(None);
        }
        Self::parse(&value).map(Some)
    }
}

/// Whether the URL text itself names a port.
fn has_explicit_port(value: &str) -> bool {
    let rest = value.split_once("://").map_or(value, |(_, rest)| rest);
    let authority = rest.split(['/', '\\', '?', '#']).next().unwrap_or_default();
    let host_and_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    host_and_port
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::{NetworkProxyConfig, ProxyKind};

    #[test]
    fn parses_proxy_schemes_credentials_and_default_port() {
        let http = NetworkProxyConfig::parse("http://user:p%40ss@proxy.example:8080").unwrap();
        assert_eq!(http.kind(), ProxyKind::Http);
        assert_eq!(http.port(), 8080);
        assert_eq!(http.credentials(), Some(("user".into(), "p@ss".into())));

        let default_port = NetworkProxyConfig::parse("http://proxy.example").unwrap();
        assert_eq!(default_port.port(), 1080);

        let https = NetworkProxyConfig::parse("https://proxy.example:8443").unwrap();
        assert_eq!(https.kind(), ProxyKind::Https);

        let explicit_https = NetworkProxyConfig::parse("https://proxy.example:443").unwrap();
        assert_eq!(explicit_https.port(), 443);
        let explicit_http = NetworkProxyConfig::parse("http://u:p@[::1]:80/").unwrap();
        assert_eq!(explicit_http.port(), 80);

        let socks = NetworkProxyConfig::parse("socks5://user:secret@127.0.0.1").unwrap();
        assert_eq!(socks.kind(), ProxyKind::Socks5);
        assert_eq!(socks.port(), 1080);

        let ipv6 = NetworkProxyConfig::parse("http://[::1]:8080").unwrap();
        assert_eq!(ipv6.host(), "::1");
    }

    #[test]
    fn debug_never_exposes_proxy_credentials() {
        let proxy =
            NetworkProxyConfig::parse("http://sensitive-user:top-secret@proxy.example:8080")
                .unwrap();
        let debug = format!("{proxy:?}");
        assert!(!debug.contains("sensitive-user"));
        assert!(!debug.contains("top-secret"));
    }

    #[test]
    fn rejects_unsupported_or_malformed_proxy_urls() {
        for value in [
            "ftp://proxy.example",
            "http:///missing-host",
            "not a url",
            "http://proxy.example/path",
            "http://proxy.example/?unexpected=query",
        ] {
            assert!(
                NetworkProxyConfig::parse(value).is_err(),
                "accepted {value}"
            );
        }
    }
}
