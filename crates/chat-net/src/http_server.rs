// SPDX-License-Identifier: MIT
//! Minimal loopback-only HTTP server for short-lived authentication callbacks.
//!
//! The handler receives the raw request target (path and query), matching the
//! C++ `util/HttpServer` contract. The server intentionally does not expose a
//! general-purpose public listener.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::{Arc, RwLock};

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};

const MAX_HEADER_BYTES: usize = 32 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_KEEP_ALIVE_REQUESTS: usize = 8;

type Handler = dyn Fn(&str) -> HttpResponse + Send + Sync + 'static;

/// HTTP response returned by a local callback handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response content type. Defaults to `text/plain; charset=utf-8`.
    pub content_type: String,
    /// Raw response bytes.
    pub body: Vec<u8>,
}

impl HttpResponse {
    /// Creates a text response.
    #[must_use]
    pub fn text(status: u16, body: impl Into<String>) -> Self {
        Self {
            status: normalized_status(status),
            content_type: "text/plain; charset=utf-8".to_owned(),
            body: body.into().into_bytes(),
        }
    }

    /// Creates a response with an explicit content type and body.
    #[must_use]
    pub fn new(status: u16, content_type: impl Into<String>, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: normalized_status(status),
            content_type: sanitize_content_type(content_type.into()),
            body: body.into(),
        }
    }
}

impl Default for HttpResponse {
    fn default() -> Self {
        Self::text(404, "Not found")
    }
}

/// A local-only HTTP server for OAuth and other short-lived callback flows.
///
/// The server binds exclusively to IPv4 loopback (`127.0.0.1`). Port `0` asks
/// the operating system to select an unused port. Dropping the server stops
/// the accept loop.
pub struct HttpServer {
    address: SocketAddr,
    handler: Arc<RwLock<Arc<Handler>>>,
    task: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for HttpServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpServer")
            .field("address", &self.address)
            .field(
                "running",
                &self.task.as_ref().is_some_and(|task| !task.is_finished()),
            )
            .finish()
    }
}

impl HttpServer {
    /// Binds a loopback-only HTTP server on `127.0.0.1:port`.
    pub async fn bind(port: u16) -> io::Result<Self> {
        let address = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let handler: Arc<RwLock<Arc<Handler>>> =
            Arc::new(RwLock::new(Arc::new(|_| HttpResponse::default())));
        let task_handler = Arc::clone(&handler);
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    accepted = listener.accept() => {
                        let (stream, peer) = match accepted {
                            Ok(value) => value,
                            Err(error) => {
                                tracing::warn!(target: "chat-net::http_server", %error, "local HTTP accept failed");
                                break;
                            }
                        };
                        if !peer.ip().is_loopback() {
                            // Defensive check: the listener is loopback-only, but do
                            // not service a non-loopback peer if the bind changes.
                            drop(stream);
                            continue;
                        }
                        let handler = Arc::clone(&task_handler);
                        connections.spawn(async move {
                            if let Err(error) = serve_connection(stream, handler).await {
                                tracing::debug!(target: "chat-net::http_server", %error, "local HTTP connection ended");
                            }
                        });
                    }
                    Some(_) = connections.join_next(), if !connections.is_empty() => {}
                }
            }
            // Dropping the JoinSet aborts any active callback connections.
        });

        Ok(Self {
            address,
            handler,
            task: Some(task),
        })
    }

    /// Returns the actual listening address. Useful when the server was bound
    /// with port `0`.
    #[must_use]
    pub fn local_addr(&self) -> SocketAddr {
        self.address
    }

    /// Replaces the callback. The callback receives the raw request target,
    /// including its query string, and returns the HTTP response.
    pub fn set_handler<F>(&self, handler: F)
    where
        F: Fn(&str) -> HttpResponse + Send + Sync + 'static,
    {
        match self.handler.write() {
            Ok(mut slot) => *slot = Arc::new(handler),
            Err(poisoned) => *poisoned.into_inner() = Arc::new(handler),
        }
    }

    /// Stops the accept loop and waits for it to exit.
    pub async fn shutdown(mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
            let _ = task.await;
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

async fn serve_connection(stream: TcpStream, handler: Arc<RwLock<Arc<Handler>>>) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    for _ in 0..MAX_KEEP_ALIVE_REQUESTS {
        let Some(request) = read_request(&mut reader).await? else {
            return Ok(());
        };
        let callback = match handler.read() {
            Ok(slot) => Arc::clone(&slot),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        };
        let response = callback(&request.target);
        write_response(&mut reader, &request.version, request.keep_alive, response).await?;
        if !request.keep_alive {
            return Ok(());
        }
    }
    Ok(())
}

struct ParsedRequest {
    target: String,
    version: String,
    keep_alive: bool,
}

async fn read_request(reader: &mut BufReader<TcpStream>) -> io::Result<Option<ParsedRequest>> {
    let mut line = String::new();
    let read = reader.read_line(&mut line).await?;
    if read == 0 {
        return Ok(None);
    }
    let mut consumed = line.len();
    if consumed > MAX_HEADER_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "HTTP header too large",
        ));
    }

    let mut parts = line.trim_end_matches(['\r', '\n']).split_whitespace();
    let _method = parts.next().ok_or_else(bad_request)?;
    let target = parts.next().ok_or_else(bad_request)?.to_owned();
    let version: String = parts.next().ok_or_else(bad_request)?.to_owned();
    if parts.next().is_some() || (version != "HTTP/1.0" && version != "HTTP/1.1") {
        return Err(bad_request());
    }
    if target.is_empty() || !target.starts_with('/') {
        return Err(bad_request());
    }

    let mut connection_header = String::new();
    let mut content_length = 0usize;
    let mut chunked = false;
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "incomplete HTTP headers",
            ));
        }
        consumed = consumed.saturating_add(read);
        if consumed > MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "HTTP header too large",
            ));
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        let (name, value) = trimmed.split_once(':').ok_or_else(bad_request)?;
        match name.trim().to_ascii_lowercase().as_str() {
            "connection" => connection_header = value.trim().to_ascii_lowercase(),
            "content-length" => {
                content_length = value.trim().parse().map_err(|_| bad_request())?;
            }
            "transfer-encoding" => {
                chunked = value.trim().eq_ignore_ascii_case("chunked");
            }
            _ => {}
        }
    }

    if chunked {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "chunked callback requests are unsupported",
        ));
    }
    if content_length > MAX_BODY_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "HTTP request body too large",
        ));
    }
    if content_length > 0 {
        let mut body = vec![0; content_length];
        reader.read_exact(&mut body).await?;
    }

    let keep_alive = if version == "HTTP/1.1" {
        !connection_header
            .split(',')
            .any(|value| value.trim() == "close")
    } else {
        connection_header
            .split(',')
            .any(|value| value.trim() == "keep-alive")
    };
    Ok(Some(ParsedRequest {
        target,
        version,
        keep_alive,
    }))
}

async fn write_response(
    reader: &mut BufReader<TcpStream>,
    version: &str,
    keep_alive: bool,
    response: HttpResponse,
) -> io::Result<()> {
    let status = normalized_status(response.status);
    let reason = reason_phrase(status);
    let connection = if keep_alive { "keep-alive" } else { "close" };
    let content_type = sanitize_content_type(response.content_type);
    let header = format!(
        "{version} {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: {connection}\r\nCache-Control: no-store\r\n\r\n",
        response.body.len()
    );
    let stream = reader.get_mut();
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&response.body).await?;
    stream.flush().await
}

fn bad_request() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "malformed HTTP request")
}

fn normalized_status(status: u16) -> u16 {
    if (100..=599).contains(&status) {
        status
    } else {
        500
    }
}

fn sanitize_content_type(value: String) -> String {
    if value.is_empty() || value.contains('\r') || value.contains('\n') {
        "application/octet-stream".to_owned()
    } else {
        value
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        204 => "No Content",
        302 => "Found",
        303 => "See Other",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        503 => "Service Unavailable",
        _ => "Response",
    }
}

#[cfg(test)]
mod tests {
    use super::{HttpResponse, HttpServer};
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    #[tokio::test]
    async fn serves_callback_target_and_response() {
        let server = HttpServer::bind(0).await.unwrap();
        let address = server.local_addr();
        let seen = Arc::new(Mutex::new(String::new()));
        let seen_by_handler = Arc::clone(&seen);
        server.set_handler(move |target| {
            *seen_by_handler.lock().unwrap() = target.to_owned();
            HttpResponse::text(200, "authorization complete")
        });

        let mut client = TcpStream::connect(address).await.unwrap();
        client
            .write_all(
                b"GET /callback?code=abc HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        let mut response = Vec::new();
        client.read_to_end(&mut response).await.unwrap();
        let response = String::from_utf8(response).unwrap();
        assert!(response.starts_with("HTTP/1.1 200 OK"));
        assert!(response.ends_with("authorization complete"));
        assert_eq!(&*seen.lock().unwrap(), "/callback?code=abc");
        server.shutdown().await;
    }

    #[tokio::test]
    async fn default_handler_returns_not_found() {
        let server = HttpServer::bind(0).await.unwrap();
        let mut client = TcpStream::connect(server.local_addr()).await.unwrap();
        client
            .write_all(b"GET /missing HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut response = Vec::new();
        client.read_to_end(&mut response).await.unwrap();
        assert!(
            String::from_utf8(response)
                .unwrap()
                .starts_with("HTTP/1.1 404 Not Found")
        );
    }
}
