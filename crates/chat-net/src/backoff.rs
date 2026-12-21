// SPDX-License-Identifier: MIT
//! Retry logic with exponential backoff.
//! Ported from `common/network/RetryingGet.*` and `util/ExponentialBackoff.hpp`.

use std::time::Duration;

use crate::result::NetworkResult;
use chat_util::backoff::ExponentialBackoff;

/// Maximum number of retry attempts when a 429 (Too Many Requests) is received.
const MAX_TRIES: u8 = 16;

/// Longest wait honoured from a server's `Retry-After` header; larger values
/// are clamped so a hostile or buggy header cannot stall a caller for hours.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(120);

/// Delay before the first retry.
const START_DELAY: Duration = Duration::from_millis(1000);

/// Fetch `url`, retrying with exponential backoff while the server answers
/// 429 (Too Many Requests), and return the final result.
///
/// The returned result is *always* a `NetworkResult`: transport failures are
/// reported through [`NetworkResult::error`] (with no status), and a 429 that
/// outlasts the retries is returned as an `HttpError(429)` result.
pub async fn fetch_with_backoff_result(client: &crate::NetworkClient, url: &str) -> NetworkResult {
    fetch_with_backoff_inner(client, url, START_DELAY).await
}

async fn fetch_with_backoff_inner(
    client: &crate::NetworkClient,
    url: &str,
    start: Duration,
) -> NetworkResult {
    let mut backoff = ExponentialBackoff::<5>::new(start);
    let mut tries = 0u8;

    loop {
        match client.get(url).await {
            Ok(r) if r.status() == Some(429) && tries < MAX_TRIES => {
                tries += 1;
                let wait = retry_wait(r.retry_after, backoff.next_delay());
                tokio::time::sleep(wait).await;
            }
            Ok(r) => return r,
            Err(e) => return NetworkResult::err(e, None),
        }
    }
}

/// How long to wait before the next attempt: the server's `Retry-After`
/// (clamped to [`MAX_RETRY_AFTER`]) when it gave a non-zero one, otherwise the
/// exponential backoff delay, plus up to 25% random jitter. The jitter is only
/// ever added, so the wait is never shorter than what the server asked for.
fn retry_wait(retry_after: Option<Duration>, backoff_delay: Duration) -> Duration {
    let base = match retry_after {
        Some(d) if !d.is_zero() => d.min(MAX_RETRY_AFTER),
        _ => backoff_delay,
    };
    base + jitter(base)
}

/// Up to 25% of `base`, from the standard library's per-process random hasher
/// keys (no extra dependency).
fn jitter(base: Duration) -> Duration {
    use std::hash::{BuildHasher, RandomState};
    let fraction = RandomState::new().hash_one(0u8) % 1000;
    let fraction = u32::try_from(fraction).unwrap_or(0);
    (base / 4).mul_f64(f64::from(fraction) / 1000.0)
}

/// Fetch `url` with exponential backoff when a 429 (Too Many Requests) is
/// encountered.
///
/// Calls `on_success` for a successful response. Calls `on_error` for a
/// transport failure, any 4xx/5xx response (including a 429 that is still
/// being returned after the retries are used up).
pub async fn fetch_with_backoff(
    client: &crate::NetworkClient,
    url: &str,
    on_success: impl FnOnce(NetworkResult),
    on_error: impl FnOnce(NetworkResult),
) {
    let result = fetch_with_backoff_result(client, url).await;
    if result.is_success() {
        on_success(result);
    } else {
        on_error(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::NetworkError;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// Serves each connection one canned status code from `statuses`
    /// (repeating the last one) and counts requests.
    async fn serve(statuses: Vec<u16>) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let h = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    return;
                };
                let n = h.fetch_add(1, Ordering::SeqCst);
                let status = statuses[n.min(statuses.len() - 1)];
                let mut buf = [0u8; 1024];
                let _ = sock.read(&mut buf).await;
                let body = "{\"ok\":true}";
                let resp = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(resp.as_bytes()).await;
            }
        });
        (url, hits)
    }

    #[test]
    fn max_tries_is_16() {
        assert_eq!(MAX_TRIES, 16);
    }

    #[tokio::test]
    async fn success_calls_on_success() {
        let (url, _) = serve(vec![200]).await;
        let c = crate::NetworkClient::new().unwrap();
        let (mut ok, mut err) = (false, false);
        fetch_with_backoff(&c, &url, |_| ok = true, |_| err = true).await;
        assert!(ok && !err);
    }

    #[tokio::test]
    async fn http_404_and_500_call_on_error() {
        for status in [404u16, 500] {
            let (url, hits) = serve(vec![status]).await;
            let c = crate::NetworkClient::new().unwrap();
            let (mut ok, mut got) = (false, None);
            fetch_with_backoff(&c, &url, |_| ok = true, |r| got = Some(r)).await;
            assert!(!ok, "on_success must not be called for {status}");
            assert_eq!(got.unwrap().error, NetworkError::HttpError(status));
            assert_eq!(hits.load(Ordering::SeqCst), 1, "non-429 must not retry");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn retries_429_then_succeeds() {
        let (url, hits) = serve(vec![429, 429, 200]).await;
        let c = crate::NetworkClient::new().unwrap();
        let r = fetch_with_backoff_result(&c, &url).await;
        assert!(r.is_success());
        assert_eq!(hits.load(Ordering::SeqCst), 3);
    }

    #[tokio::test(start_paused = true)]
    async fn exhausted_429_calls_on_error() {
        let (url, hits) = serve(vec![429]).await;
        let c = crate::NetworkClient::new().unwrap();
        let (mut ok, mut got) = (false, None);
        fetch_with_backoff(&c, &url, |_| ok = true, |r| got = Some(r)).await;
        assert!(
            !ok,
            "on_success must not be called after exhausting retries"
        );
        assert_eq!(got.unwrap().error, NetworkError::HttpError(429));
        assert_eq!(hits.load(Ordering::SeqCst), usize::from(MAX_TRIES) + 1);
    }

    #[tokio::test]
    async fn connection_failure_is_not_double_prefixed() {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", l.local_addr().unwrap());
        drop(l);
        let c = crate::NetworkClient::new().unwrap();
        let r = fetch_with_backoff_result(&c, &url).await;
        assert!(matches!(r.error, NetworkError::ConnectionError(_)));
        assert!(
            !r.format_error()
                .contains("ConnectionError: ConnectionError")
        );
    }
}
