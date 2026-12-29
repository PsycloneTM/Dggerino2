// SPDX-License-Identifier: MIT
//! HTTP client and request builder.
//! Ported from `common/network/NetworkRequest.*`.

use std::str::FromStr;
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use url::Url;

use crate::diagnostics::NetworkDiagnostics;
use crate::proxy::NetworkProxyConfig;
use crate::result::NetworkResult;
use crate::types::{NetworkError, NetworkRequestType};

/// The largest response body a request accepts unless it sets
/// [`RequestBuilder::max_body_bytes`]. C++ has no such limit.
pub const DEFAULT_MAX_BODY_BYTES: usize = 32 * 1024 * 1024;

/// An asynchronous HTTP client.
///
/// Wraps a [`reqwest::Client`] and provides convenience methods for common
/// request types.
#[derive(Debug, Clone)]
pub struct NetworkClient {
    inner: reqwest::Client,
    diagnostics: NetworkDiagnostics,
}

impl NetworkClient {
    /// Creates a new `NetworkClient` with default settings.
    ///
    /// The client sets a `User-Agent` header similar to the C++ port.
    pub fn new() -> Result<Self, NetworkError> {
        let diagnostics = NetworkDiagnostics::default();
        match NetworkProxyConfig::from_env()? {
            Some(proxy) => Self::build(Self::builder().proxy(proxy.to_reqwest()?), diagnostics),
            None => Self::build(Self::builder(), diagnostics),
        }
    }

    /// Creates a client that bypasses `CHATTERINO2_PROXY_URL`.
    ///
    /// This is primarily useful for tests and narrowly scoped direct-network
    /// operations. Application code should normally use [`Self::new`].
    pub fn new_without_proxy() -> Result<Self, NetworkError> {
        Self::build(Self::builder(), NetworkDiagnostics::default())
    }

    /// Creates a client using an explicit HTTP, HTTPS or SOCKS5 proxy URL.
    pub fn with_proxy_url(proxy_url: &str) -> Result<Self, NetworkError> {
        let proxy = NetworkProxyConfig::parse(proxy_url)?;
        Self::build(
            Self::builder().proxy(proxy.to_reqwest()?),
            NetworkDiagnostics::default(),
        )
    }

    /// Creates a client sharing the supplied network diagnostics counters.
    pub fn with_diagnostics(diagnostics: NetworkDiagnostics) -> Result<Self, NetworkError> {
        let builder = match NetworkProxyConfig::from_env()? {
            Some(proxy) => Self::builder().proxy(proxy.to_reqwest()?),
            None => Self::builder(),
        };
        Self::build(builder, diagnostics)
    }

    /// Returns a clone of this client's shared diagnostics handle.
    #[must_use]
    pub fn diagnostics(&self) -> NetworkDiagnostics {
        self.diagnostics.clone()
    }

    /// Like [`NetworkClient::new`], but additionally trusts the PEM-encoded CA
    /// certificate `pem` (for private CAs and tests). The operating-system
    /// roots stay trusted.
    pub fn with_root_certificate_pem(pem: &[u8]) -> Result<Self, NetworkError> {
        // `Certificate::from_pem` accepts input without any certificate in it.
        let certs = reqwest::Certificate::from_pem_bundle(pem)
            .map_err(|e| NetworkError::ConnectionError(format!("invalid CA certificate: {e}")))?;
        if certs.is_empty() {
            return Err(NetworkError::ConnectionError(
                "invalid CA certificate: no certificate found".to_owned(),
            ));
        }
        let builder = certs.into_iter().fold(
            Self::builder(),
            reqwest::ClientBuilder::add_root_certificate,
        );
        let builder = match NetworkProxyConfig::from_env()? {
            Some(proxy) => builder.proxy(proxy.to_reqwest()?),
            None => builder,
        };
        Self::build(builder, NetworkDiagnostics::default())
    }

    fn builder() -> reqwest::ClientBuilder {
        // `system-proxy` is not enabled for reqwest, so only an explicitly
        // configured CHATTERINO2_PROXY_URL is used.
        reqwest::Client::builder().user_agent("dggerino/0.0.0")
    }

    fn build(
        builder: reqwest::ClientBuilder,
        diagnostics: NetworkDiagnostics,
    ) -> Result<Self, NetworkError> {
        let inner = builder
            .build()
            .map_err(|e| NetworkError::ConnectionError(error_chain(&e)))?;
        Ok(Self { inner, diagnostics })
    }

    /// Sends a `GET` request to `url`.
    pub async fn get(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.request(NetworkRequestType::Get, url).send().await
    }

    /// Sends a `POST` request to `url`.
    pub async fn post(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.request(NetworkRequestType::Post, url).send().await
    }

    /// Sends a `PUT` request to `url`.
    pub async fn put(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.request(NetworkRequestType::Put, url).send().await
    }

    /// Sends a `DELETE` request to `url`.
    pub async fn delete(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.request(NetworkRequestType::Delete, url).send().await
    }

    /// Sends a `PATCH` request to `url`.
    pub async fn patch(&self, url: &str) -> Result<NetworkResult, NetworkError> {
        self.request(NetworkRequestType::Patch, url).send().await
    }

    /// Creates a [`RequestBuilder`] for a custom request to `url`.
    pub fn request(&self, method: NetworkRequestType, url: &str) -> RequestBuilder {
        RequestBuilder::new(
            self.inner.clone(),
            method,
            url.to_string(),
            self.diagnostics.clone(),
        )
    }

    /// Sends a `GET` request and parses the response as JSON.
    pub async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
    ) -> Result<T, NetworkError> {
        let result = self.get(url).await?;
        if !result.is_success() {
            return Err(result.error);
        }
        serde_json::from_slice(&result.data)
            .map_err(|e| NetworkError::ParseError(format!("failed to parse JSON: {e}")))
    }

    /// Sends a `POST` request with a JSON body and parses the response as JSON.
    pub async fn post_json<T: serde::de::DeserializeOwned, S: serde::Serialize>(
        &self,
        url: &str,
        body: &S,
    ) -> Result<T, NetworkError> {
        let result = self
            .request(NetworkRequestType::Post, url)
            .json(body)
            .send()
            .await?;
        if !result.is_success() {
            return Err(result.error);
        }
        serde_json::from_slice(&result.data)
            .map_err(|e| NetworkError::ParseError(format!("failed to parse JSON: {e}")))
    }
}

/// How often a request is sent again if the server drops the connection.
const DROPPED_RETRIES: usize = 2;

/// Sends `request`, again if the server drops the connection before it answers. Servers do that
/// with connections that were idle, and Qt does the same. Only for `GET`: another request may have
/// been carried out already.
async fn send_again_if_dropped(
    request: reqwest::RequestBuilder,
    method: NetworkRequestType,
) -> Result<reqwest::Response, reqwest::Error> {
    if method == NetworkRequestType::Get {
        for _ in 0..DROPPED_RETRIES {
            let Some(copy) = request.try_clone() else {
                break;
            };
            match copy.send().await {
                Err(error) if error.is_request() && !error.is_connect() && !error.is_timeout() => {
                    tracing::debug!(%error, "the connection was dropped, asking again");
                }
                answer => return answer,
            }
        }
    }
    request.send().await
}

/// Reads the response body, giving up as soon as it is known to exceed `max` bytes.
async fn read_body(response: &mut reqwest::Response, max: usize) -> Result<Bytes, NetworkError> {
    // Refuse a declared size up front; a chunked response declares none.
    if response
        .content_length()
        .is_some_and(|length| length > max as u64)
    {
        return Err(NetworkError::BodyTooLarge(max));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(map_reqwest_error)? {
        if chunk.len() > max - body.len() {
            return Err(NetworkError::BodyTooLarge(max));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(body))
}

/// Maps a [`reqwest::Error`] to the matching [`NetworkError`], so that timeouts
/// are reported as [`NetworkError::Timeout`] rather than a generic
/// connection error.
fn map_reqwest_error(e: reqwest::Error) -> NetworkError {
    if e.is_timeout() {
        NetworkError::Timeout
    } else {
        NetworkError::ConnectionError(error_chain(&e))
    }
}

/// Renders an error with its sources (`reqwest` hides the real cause, such as
/// a TLS certificate failure, behind "error sending request").
fn error_chain(e: &dyn std::error::Error) -> String {
    let mut out = e.to_string();
    let mut source = e.source();
    while let Some(s) = source {
        out.push_str(": ");
        out.push_str(&s.to_string());
        source = s.source();
    }
    out
}

/// A builder for configuring and sending a single HTTP request.
///
/// Follows the builder pattern: chain configuration methods, then call
/// [`RequestBuilder::send`] to execute.
pub struct RequestBuilder {
    client: reqwest::Client,
    method: NetworkRequestType,
    url: String,
    headers: HeaderMap,
    body: Option<Vec<u8>>,
    multipart: Option<reqwest::multipart::Form>,
    timeout: Option<Duration>,
    json_body: Option<Result<serde_json::Value, String>>,
    diagnostics: NetworkDiagnostics,
    max_body_bytes: usize,
}

impl RequestBuilder {
    fn new(
        client: reqwest::Client,
        method: NetworkRequestType,
        url: String,
        diagnostics: NetworkDiagnostics,
    ) -> Self {
        Self {
            client,
            method,
            url,
            headers: HeaderMap::new(),
            body: None,
            multipart: None,
            timeout: None,
            json_body: None,
            diagnostics,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
        }
    }

    /// Adds a header to the request.
    ///
    /// An invalid header name or value is skipped and logged; it does not
    /// fail the request.
    pub fn header(mut self, name: &str, value: &str) -> Self {
        match (HeaderName::from_str(name), HeaderValue::from_str(value)) {
            (Ok(hn), Ok(hv)) => {
                self.headers.insert(hn, hv);
            }
            _ => {
                tracing::warn!(target: "chat-net::request", "ignoring invalid header {name:?}");
            }
        }
        self
    }

    /// Sets the request body as raw bytes.
    pub fn body(mut self, body: Vec<u8>) -> Self {
        self.body = Some(body);
        self
    }

    /// Adds a single file as multipart/form-data, including its part length as in
    /// `src/singletons/ImageUploader.cpp`. Reqwest supplies the boundary and escapes names.
    pub fn multipart_file(
        mut self,
        field: &str,
        filename: &str,
        mime: &str,
        bytes: Vec<u8>,
    ) -> Result<Self, NetworkError> {
        use reqwest::multipart::{Form, Part};
        let mut headers = HeaderMap::new();
        headers.insert(reqwest::header::CONTENT_LENGTH, bytes.len().into());
        let part = Part::bytes(bytes)
            .file_name(filename.to_owned())
            .mime_str(mime)
            .map_err(|_| NetworkError::ParseError("Invalid multipart MIME type".into()))?
            .headers(headers);
        self.headers.remove(reqwest::header::CONTENT_TYPE);
        self.headers.remove(reqwest::header::CONTENT_LENGTH);
        self.multipart = Some(Form::new().part(field.to_owned(), part));
        Ok(self)
    }

    /// Sets the request body as JSON, automatically setting the
    /// `Content-Type` header.
    ///
    /// If `value` cannot be serialized, [`RequestBuilder::send`] fails with
    /// [`NetworkError::ParseError`] instead of sending a body.
    pub fn json<T: serde::Serialize>(mut self, value: &T) -> Self {
        self.json_body = Some(serde_json::to_value(value).map_err(|e| e.to_string()));
        self
    }

    /// Sets a timeout for the request.
    pub fn timeout(mut self, ms: u64) -> Self {
        self.timeout = Some(Duration::from_millis(ms));
        self
    }

    /// Sets the largest response body to accept. A larger one makes
    /// [`RequestBuilder::send`] fail with [`NetworkError::BodyTooLarge`].
    pub fn max_body_bytes(mut self, max: usize) -> Self {
        self.max_body_bytes = max;
        self
    }

    /// Executes the request and returns the result.
    pub async fn send(self) -> Result<NetworkResult, NetworkError> {
        let parsed_url = Url::parse(&self.url)
            .map_err(|e| NetworkError::ConnectionError(format!("invalid URL: {e}")))?;

        let method = reqwest::Method::from_bytes(self.method.as_str().as_bytes())
            .map_err(|e| NetworkError::ConnectionError(format!("invalid HTTP method: {e}")))?;
        let mut req = self.client.request(method, parsed_url);

        // Apply headers
        for (name, value) in &self.headers {
            req = req.header(name, value);
        }

        // Apply body
        if let Some(form) = self.multipart {
            req = req.multipart(form);
        } else if let Some(json) = &self.json_body {
            match json {
                Ok(json) => req = req.json(json),
                Err(e) => {
                    return Err(NetworkError::ParseError(format!(
                        "failed to serialize JSON body: {e}"
                    )));
                }
            }
        } else if let Some(body) = &self.body {
            req = req.body(body.clone());
        }

        // Apply timeout
        if let Some(timeout) = self.timeout {
            req = req.timeout(timeout);
        }

        self.diagnostics.http_started();
        let mut response = match send_again_if_dropped(req, self.method).await {
            Ok(response) => response,
            Err(error) => {
                let mapped = map_reqwest_error(error);
                self.diagnostics.http_failed();
                if matches!(mapped, NetworkError::Timeout) {
                    self.diagnostics.http_timed_out();
                }
                return Err(mapped);
            }
        };

        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| parse_retry_after(v, std::time::SystemTime::now()));
        let data = match read_body(&mut response, self.max_body_bytes).await {
            Ok(data) => data,
            Err(mapped) => {
                self.diagnostics.http_failed();
                if matches!(mapped, NetworkError::Timeout) {
                    self.diagnostics.http_timed_out();
                }
                return Err(mapped);
            }
        };

        let error = if (400..=599).contains(&status) {
            NetworkError::HttpError(status)
        } else {
            NetworkError::NoError
        };
        if matches!(error, NetworkError::NoError) {
            self.diagnostics.http_succeeded();
        } else {
            self.diagnostics.http_failed();
        }

        Ok(NetworkResult {
            data,
            error,
            status: Some(status),
            retry_after,
        })
    }
}

/// Parses a semicolon-separated header list in the legacy Chatterino format.
///
/// Each pair is `name:value`; the first colon separates name from value, so
/// values may themselves contain colons. Empty/malformed pairs are ignored.
#[must_use]
pub fn parse_header_list(input: &str) -> Vec<(String, String)> {
    input
        .split(';')
        .filter_map(|pair| {
            let (name, value) = pair.split_once(':')?;
            let name = name.trim();
            let value = value.trim();
            if name.is_empty() || value.is_empty() {
                None
            } else {
                Some((name.to_owned(), value.to_owned()))
            }
        })
        .collect()
}

/// Parses a `Retry-After` header value: either a non-negative number of
/// seconds or an HTTP-date (IMF-fixdate, e.g. `Sun, 06 Nov 1994 08:49:37 GMT`).
/// A date in the past yields a zero delay.
fn parse_retry_after(value: &str, now: std::time::SystemTime) -> Option<Duration> {
    let value = value.trim();
    if let Ok(secs) = value.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    let when = parse_imf_fixdate(value)?;
    Some(when.duration_since(now).unwrap_or(Duration::ZERO))
}

fn parse_imf_fixdate(value: &str) -> Option<std::time::SystemTime> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let parts: Vec<&str> = value.split_whitespace().collect();
    let [weekday, day, month, year, time, zone] = parts.as_slice() else {
        return None;
    };
    if !weekday.ends_with(',') || *zone != "GMT" {
        return None;
    }
    let day: i64 = day.parse().ok()?;
    let month = i64::try_from(MONTHS.iter().position(|m| m.eq_ignore_ascii_case(month))?).ok()? + 1;
    let year: i64 = year.parse().ok()?;
    let mut hms = time.split(':').map(|p| p.parse::<i64>().ok());
    let (h, m, s) = (hms.next()??, hms.next()??, hms.next()??);
    if hms.next().is_some()
        || !(1..=31).contains(&day)
        || !(0..24).contains(&h)
        || !(0..60).contains(&m)
        || !(0..=60).contains(&s)
    {
        return None;
    }
    // Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = u64::try_from(days * 86_400 + h * 3600 + m * 60 + s).ok()?;
    Some(std::time::UNIX_EPOCH + Duration::from_secs(secs))
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_legacy_header_lists_and_preserves_colons_in_values() {
        assert_eq!(
            super::parse_header_list("Authorization:secretkey; NextHeader:boo"),
            vec![
                ("Authorization".into(), "secretkey".into()),
                ("NextHeader".into(), "boo".into())
            ]
        );
        assert_eq!(
            super::parse_header_list(
                " X-Test : https://example.test/path:a ;broken; :empty; empty:"
            ),
            vec![("X-Test".into(), "https://example.test/path:a".into())]
        );
    }

    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// One-shot server: replies with `status` and `body`, optionally after a delay.
    async fn serve(status: u16, body: &'static str, delay_ms: u64) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                tokio::spawn(async move {
                    let mut b = [0u8; 2048];
                    let _ = s.read(&mut b).await;
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    let r = format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = s.write_all(r.as_bytes()).await;
                });
            }
        });
        url
    }

    #[test]
    fn request_type_as_str() {
        assert_eq!(NetworkRequestType::Get.as_str(), "GET");
        assert_eq!(NetworkRequestType::Post.as_str(), "POST");
        assert_eq!(NetworkRequestType::Put.as_str(), "PUT");
        assert_eq!(NetworkRequestType::Delete.as_str(), "DELETE");
        assert_eq!(NetworkRequestType::Patch.as_str(), "PATCH");
    }

    #[test]
    fn explicit_proxy_configuration_builds_a_client() {
        let client = NetworkClient::with_proxy_url("http://127.0.0.1:3128");
        assert!(client.is_ok());
        assert!(NetworkClient::with_proxy_url("socks5://127.0.0.1:1080").is_ok());
    }

    #[tokio::test]
    async fn http_proxy_receives_absolute_target_request() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel::<String>();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0; 4096];
                let count = stream.read(&mut request).await.unwrap_or(0);
                let _ = seen_tx.send(String::from_utf8_lossy(&request[..count]).into_owned());
                let response =
                    b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok";
                let _ = stream.write_all(response).await;
            }
        });

        let client = NetworkClient::with_proxy_url(&format!("http://{address}")).unwrap();
        let response = client.get("http://target.invalid/example").await.unwrap();
        assert!(response.is_success());
        let proxy_request = seen_rx.await.unwrap();
        assert!(proxy_request.starts_with("GET http://target.invalid/example "));
    }

    #[tokio::test]
    async fn request_updates_shared_diagnostics() {
        let url = serve(200, "{}", 0).await;
        let diagnostics = NetworkDiagnostics::default();
        let client = NetworkClient::with_diagnostics(diagnostics.clone()).unwrap();
        let result = client.get(&url).await.unwrap();
        assert!(result.is_success());
        let snapshot = diagnostics.snapshot();
        assert_eq!(snapshot.http_requests_started, 1);
        assert_eq!(snapshot.http_requests_succeeded, 1);
        assert_eq!(snapshot.http_requests_failed, 0);
    }

    /// Drops the first connection after the request, and answers on the later ones.
    async fn serve_after_a_drop() -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move {
            let mut dropped = false;
            while let Ok((mut s, _)) = l.accept().await {
                let _ = s.read(&mut [0; 2048]).await;
                if std::mem::replace(&mut dropped, true) {
                    let r = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
                    let _ = s.write_all(r).await;
                }
            }
        });
        url
    }

    #[tokio::test]
    async fn only_get_is_sent_again_after_a_dropped_connection() {
        let c = NetworkClient::new().unwrap();
        let answer = c.get(&serve_after_a_drop().await).await;
        assert!(answer.unwrap().is_success());
        let answer = c.post(&serve_after_a_drop().await).await;
        assert!(matches!(answer, Err(NetworkError::ConnectionError(_))));
    }

    #[tokio::test]
    async fn timeout_is_reported_as_timeout() {
        let url = serve(200, "{}", 500).await;
        let c = NetworkClient::new().unwrap();
        let r = c
            .request(NetworkRequestType::Get, &url)
            .timeout(50)
            .send()
            .await;
        assert_eq!(r.unwrap_err(), NetworkError::Timeout);
    }

    #[tokio::test]
    async fn http_error_status_is_an_error_result() {
        let url = serve(404, "{}", 0).await;
        let c = NetworkClient::new().unwrap();
        let r = c.get(&url).await.unwrap();
        assert!(!r.is_success());
        assert_eq!(r.error, NetworkError::HttpError(404));
        assert_eq!(r.status(), Some(404));
    }

    #[tokio::test]
    async fn get_json_parses_success_and_rejects_http_errors() {
        let c = NetworkClient::new().unwrap();
        let ok = serve(200, "{\"a\":1}", 0).await;
        let v: serde_json::Value = c.get_json(&ok).await.unwrap();
        assert_eq!(v["a"], 1);

        // A 500 whose body happens to be valid JSON must still be an error.
        let bad = serve(500, "{\"a\":1}", 0).await;
        let r: Result<serde_json::Value, _> = c.get_json(&bad).await;
        assert_eq!(r.unwrap_err(), NetworkError::HttpError(500));
    }

    #[tokio::test]
    async fn post_json_rejects_http_errors() {
        let url = serve(403, "{}", 0).await;
        let c = NetworkClient::new().unwrap();
        let r: Result<serde_json::Value, _> = c.post_json(&url, &serde_json::json!({"x": 1})).await;
        assert_eq!(r.unwrap_err(), NetworkError::HttpError(403));
    }

    #[tokio::test]
    async fn json_serialization_failure_is_not_sent_as_null() {
        use std::collections::HashMap;
        // Maps with non-string keys cannot be represented as a JSON object.
        let mut bad: HashMap<(u8, u8), u8> = HashMap::new();
        bad.insert((1, 2), 3);
        let url = serve(200, "{}", 0).await;
        let c = NetworkClient::new().unwrap();
        let r = c
            .request(NetworkRequestType::Post, &url)
            .json(&bad)
            .send()
            .await;
        assert!(matches!(r, Err(NetworkError::ParseError(_))), "{r:?}");
    }

    #[tokio::test]
    async fn a_body_over_the_limit_is_refused() {
        let url = serve(200, "12345", 0).await;
        let c = NetworkClient::new_without_proxy().unwrap();
        let get = |max| c.request(NetworkRequestType::Get, &url).max_body_bytes(max);
        assert_eq!(get(5).send().await.unwrap().get_data(), b"12345");
        assert_eq!(
            get(4).send().await.unwrap_err(),
            NetworkError::BodyTooLarge(4)
        );
    }

    #[tokio::test]
    async fn a_chunked_body_over_the_limit_is_refused() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        tokio::spawn(async move {
            if let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 2048];
                let _ = s.read(&mut b).await;
                let r =
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n\
                          3\r\nabc\r\n3\r\ndef\r\n0\r\n\r\n";
                let _ = s.write_all(r).await;
            }
        });
        let c = NetworkClient::new_without_proxy().unwrap();
        let result = c
            .request(NetworkRequestType::Get, &url)
            .max_body_bytes(5)
            .send()
            .await;
        assert_eq!(result.unwrap_err(), NetworkError::BodyTooLarge(5));
    }

    #[tokio::test]
    async fn invalid_url_is_a_connection_error() {
        let c = NetworkClient::new().unwrap();
        assert!(matches!(
            c.get("not a url").await,
            Err(NetworkError::ConnectionError(_))
        ));
    }

    /// HTTPS server presenting `pki`'s certificate; answers every request with
    /// `200` and the body `secure`.
    async fn serve_https(pki: &crate::test_tls::TestPki) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("https://{}/", l.local_addr().unwrap());
        let acceptor = pki.acceptor();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = l.accept().await {
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(mut tls) = acceptor.accept(tcp).await else {
                        return;
                    };
                    let mut b = [0u8; 2048];
                    let _ = tls.read(&mut b).await;
                    let body = "secure";
                    let r = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = tls.write_all(r.as_bytes()).await;
                    let _ = tls.shutdown().await;
                });
            }
        });
        url
    }

    #[tokio::test]
    async fn https_rejects_a_certificate_from_an_untrusted_ca() {
        let url = serve_https(&crate::test_tls::TestPki::new()).await;
        let c = NetworkClient::new().unwrap();
        let err = c.get(&url).await.unwrap_err();
        assert!(
            matches!(&err, NetworkError::ConnectionError(m) if m.contains("UnknownIssuer")),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn https_rejects_a_certificate_from_a_different_trusted_ca() {
        let server = crate::test_tls::TestPki::new();
        let other = crate::test_tls::TestPki::new();
        let url = serve_https(&server).await;
        let c = NetworkClient::with_root_certificate_pem(other.ca_pem().as_bytes()).unwrap();
        let err = c.get(&url).await.unwrap_err();
        assert!(
            matches!(&err, NetworkError::ConnectionError(m) if m.contains("UnknownIssuer")),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn https_rejects_a_certificate_for_another_hostname() {
        let pki = crate::test_tls::TestPki::new_with_mismatched_name();
        let url = serve_https(&pki).await;
        let c = NetworkClient::with_root_certificate_pem(pki.ca_pem().as_bytes()).unwrap();
        let err = c.get(&url).await.unwrap_err();
        assert!(
            matches!(&err, NetworkError::ConnectionError(m) if m.contains("not valid for name")),
            "{err:?}"
        );
    }

    #[tokio::test]
    async fn https_accepts_a_certificate_from_a_trusted_ca() {
        let pki = crate::test_tls::TestPki::new();
        let url = serve_https(&pki).await;
        let c = NetworkClient::with_root_certificate_pem(pki.ca_pem().as_bytes()).unwrap();
        let r = c.get(&url).await.unwrap();
        assert_eq!(r.status(), Some(200));
        assert_eq!(r.get_data(), b"secure");
    }

    #[test]
    fn invalid_root_certificate_is_an_error() {
        assert!(NetworkClient::with_root_certificate_pem(b"not a certificate").is_err());
    }
}
