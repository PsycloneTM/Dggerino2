// SPDX-License-Identifier: MIT
//! SHA-256, from the TLS library that is here anyway.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use tokio_rustls::rustls::crypto::ring::cipher_suite::TLS13_AES_128_GCM_SHA256;
// deprecated for its lack of post-quantum key exchange, which randomness has no part in
#[allow(deprecated)]
use tokio_rustls::rustls::crypto::ring::default_provider;

/// The SHA-256 of `data` in lower-case hexadecimal.
#[must_use]
pub fn sha256_hex(data: &[u8]) -> Option<String> {
    let suite = TLS13_AES_128_GCM_SHA256.tls13()?;
    let hash = suite.common.hash_provider.hash(data);
    Some(
        hash.as_ref()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect(),
    )
}

/// The SHA-256 of `data` as unpadded URL-safe Base64, as PKCE wants it.
#[must_use]
pub fn sha256_base64url(data: &[u8]) -> Option<String> {
    let suite = TLS13_AES_128_GCM_SHA256.tls13()?;
    Some(URL_SAFE_NO_PAD.encode(suite.common.hash_provider.hash(data)))
}

/// `length` secret random bytes as unpadded URL-safe Base64.
#[must_use]
#[allow(deprecated)]
pub fn random_base64url(length: usize) -> Option<String> {
    let mut bytes = vec![0; length];
    default_provider().secure_random.fill(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_challenge_of_the_specification_example() {
        // RFC 7636, appendix B
        assert_eq!(
            sha256_base64url(b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").as_deref(),
            Some("E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM")
        );
        assert_eq!(random_base64url(32).map(|text| text.len()), Some(43));
    }

    #[test]
    fn the_hash_of_abc_is_the_published_one() {
        assert_eq!(
            sha256_hex(b"abc").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
