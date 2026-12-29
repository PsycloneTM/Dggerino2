// SPDX-License-Identifier: MIT
//! Network response wrapper.
//! Ported from `common/network/NetworkResult.*`.

use std::time::Duration;

use bytes::Bytes;
use serde_json::Value;

use crate::types::NetworkError;

/// The result of a network request.
///
/// Holds the response body, the network error code (if any), and the
/// optional HTTP status code. Provides JSON parsing helpers.
#[derive(Debug, Clone)]
pub struct NetworkResult {
    /// The raw response body bytes.
    pub data: Bytes,
    /// The network error code, if any. [`NetworkError::NoError`] on success.
    pub error: NetworkError,
    /// The HTTP status code, if a response was received.
    pub status: Option<u16>,
    /// How long the server asked clients to wait before retrying (`Retry-After`
    /// header, in either its delay-seconds or HTTP-date form), measured from
    /// when the response arrived. `None` if absent or unparsable.
    pub retry_after: Option<Duration>,
}

impl NetworkResult {
    /// Creates a successful result with the given data and status.
    pub fn ok(data: impl Into<Bytes>, status: Option<u16>) -> Self {
        Self {
            data: data.into(),
            error: NetworkError::NoError,
            status,
            retry_after: None,
        }
    }

    /// Creates an error result.
    pub fn err(error: NetworkError, status: Option<u16>) -> Self {
        Self {
            data: Bytes::new(),
            error,
            status,
            retry_after: None,
        }
    }

    /// Returns `true` if the request succeeded (no error).
    pub fn is_success(&self) -> bool {
        matches!(self.error, NetworkError::NoError)
    }

    /// Parses the response body as a JSON value.
    ///
    /// Returns `None` if the body is not valid JSON.
    pub fn parse_json(&self) -> Option<Value> {
        serde_json::from_slice(&self.data).ok()
    }

    /// Parses the response body as a JSON array.
    ///
    /// Returns `None` if the body is not valid JSON or is not an array.
    pub fn parse_json_array(&self) -> Option<Vec<Value>> {
        let v: Value = serde_json::from_slice(&self.data).ok()?;
        v.as_array().cloned()
    }

    /// Returns the raw response body as bytes.
    pub fn get_data(&self) -> &[u8] {
        &self.data
    }

    /// Returns the HTTP status code, if a response was received.
    pub fn status(&self) -> Option<u16> {
        self.status
    }

    /// Returns a human-readable error message.
    pub fn format_error(&self) -> String {
        match &self.error {
            NetworkError::NoError => String::new(),
            NetworkError::ConnectionError(msg) => msg.clone(),
            NetworkError::HttpError(status) => status.to_string(),
            // Qt's names, which users have seen so far.
            NetworkError::Timeout => "TimeoutError".to_string(),
            NetworkError::Cancelled => "OperationCanceledError".to_string(),
            NetworkError::ParseError(msg) => msg.clone(),
            NetworkError::BodyTooLarge(max) => format!("Response larger than {max} bytes"),
        }
    }
}
