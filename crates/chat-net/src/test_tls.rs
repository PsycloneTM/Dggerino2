// SPDX-License-Identifier: MIT
//! Test-only helpers: an in-memory CA plus a leaf certificate for
//! `localhost` / `127.0.0.1`, as a rustls server acceptor and as client trust
//! configuration.

use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, Issuer, KeyPair, KeyUsagePurpose, SanType,
};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::crypto::{CryptoProvider, ring};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio_tungstenite::Connector;

// `ring` matches what production selects (see Cargo.toml). rustls deprecates it for lacking
// post-quantum key exchange; moving to aws-lc-rs is a separate dependency decision.
#[allow(deprecated)]
fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

static NEXT_CA: AtomicU32 = AtomicU32::new(0);

/// A throw-away CA and a server certificate it signed.
pub struct TestPki {
    ca_der: CertificateDer<'static>,
    ca_pem: String,
    leaf_der: CertificateDer<'static>,
    leaf_key_der: Vec<u8>,
}

impl TestPki {
    /// Generates a fresh CA and leaf. Two instances never trust each other.
    pub fn new() -> Self {
        Self::build("localhost", true)
    }

    /// Like [`TestPki::new`] but the leaf is only valid for `other.example`,
    /// so connecting to `localhost` / `127.0.0.1` must fail the hostname check
    /// even for a client that trusts this CA.
    pub fn new_with_mismatched_name() -> Self {
        Self::build("other.example", false)
    }

    fn build(dns_name: &str, include_loopback_ip: bool) -> Self {
        let ca_key = KeyPair::generate().unwrap();
        let mut ca_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params
            .distinguished_name
            // unique per CA, so another CA is an unknown issuer and not a bad signature
            .push(
                DnType::CommonName,
                format!(
                    "chat-net test CA {}",
                    NEXT_CA.fetch_add(1, Ordering::Relaxed)
                ),
            );
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        ca_params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let ca = ca_params.self_signed(&ca_key).unwrap();

        let leaf_key = KeyPair::generate().unwrap();
        let mut leaf_params = CertificateParams::new(vec![dns_name.to_string()]).unwrap();
        leaf_params
            .distinguished_name
            .push(DnType::CommonName, dns_name);
        if include_loopback_ip {
            leaf_params
                .subject_alt_names
                .push(SanType::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        }
        let leaf = leaf_params
            .signed_by(&leaf_key, &Issuer::from_params(&ca_params, &ca_key))
            .unwrap();

        Self {
            ca_der: ca.der().clone(),
            ca_pem: ca.pem(),
            leaf_der: leaf.der().clone(),
            leaf_key_der: leaf_key.serialize_der(),
        }
    }

    /// The CA certificate in PEM form (for `NetworkClient::with_root_certificate_pem`).
    pub fn ca_pem(&self) -> &str {
        &self.ca_pem
    }

    /// A TLS acceptor presenting the leaf certificate.
    pub fn acceptor(&self) -> TlsAcceptor {
        let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(self.leaf_key_der.clone()));
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![self.leaf_der.clone()], key)
            .unwrap();
        TlsAcceptor::from(Arc::new(config))
    }

    /// A WebSocket connector that trusts only this CA.
    pub fn client_connector(&self) -> Connector {
        let mut roots = RootCertStore::empty();
        roots.add(self.ca_der.clone()).unwrap();
        let config = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        Connector::Rustls(Arc::new(config))
    }
}
