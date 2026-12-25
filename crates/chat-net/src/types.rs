// SPDX-License-Identifier: MIT
//! HTTP request types and error types.
//! Ported from `common/network/NetworkCommon.hpp` and related.

/// The HTTP method of a network request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkRequestType {
    /// The `GET` method.
    Get,
    /// The `POST` method.
    Post,
    /// The `PUT` method.
    Put,
    /// The `DELETE` method.
    Delete,
    /// The `PATCH` method.
    Patch,
}

impl NetworkRequestType {
    /// Returns the method as a string suitable for HTTP.
    pub fn as_str(self) -> &'static str {
        match self {
            NetworkRequestType::Get => "GET",
            NetworkRequestType::Post => "POST",
            NetworkRequestType::Put => "PUT",
            NetworkRequestType::Delete => "DELETE",
            NetworkRequestType::Patch => "PATCH",
        }
    }
}

/// The outcome of a network request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkError {
    /// The request succeeded (no network or HTTP error).
    NoError,
    /// A connection-level error occurred (DNS, TLS, TCP, etc.).
    ConnectionError(String),
    /// The server returned an error status code (4xx or 5xx).
    HttpError(u16),
    /// The request timed out.
    Timeout,
    /// The request was cancelled.
    Cancelled,
    /// Failed to parse the response body.
    ParseError(String),
    /// The response body was larger than this many bytes.
    BodyTooLarge(usize),
}

impl std::fmt::Display for NetworkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetworkError::NoError => write!(f, "NoError"),
            NetworkError::ConnectionError(msg) => write!(f, "ConnectionError: {msg}"),
            NetworkError::HttpError(status) => write!(f, "HttpError: {status}"),
            NetworkError::Timeout => write!(f, "Timeout"),
            NetworkError::Cancelled => write!(f, "Cancelled"),
            NetworkError::ParseError(msg) => write!(f, "ParseError: {msg}"),
            NetworkError::BodyTooLarge(max) => write!(f, "BodyTooLarge: over {max} bytes"),
        }
    }
}

impl std::error::Error for NetworkError {}
