//! Certificate checks, with optional per-server pinning.
//!
//! Without a pin the operating system decides (platform verifier). Home
//! servers often use a self-signed certificate that the system does not trust;
//! the user can then accept that exact certificate, and the client pins its
//! SHA-256 fingerprint for that server only:
//!
//! - pinned and the fingerprint matches: accepted (host name and issuer are not
//!   checked, the user vouched for this certificate);
//! - pinned and the fingerprint differs: rejected as
//!   [`CertificateIssue::Changed`], even if the system would trust the new one,
//!   so the user decides;
//! - not pinned and the system rejects it: [`CertificateIssue::Untrusted`] with
//!   the fingerprint, so the UI can ask.
//!
//! The handshake signature is always verified, so a pin cannot be satisfied by
//! someone who only copied the certificate without its private key.

use std::fmt;
use std::sync::{Arc, Mutex};

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};

/// A certificate problem the user can act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CertificateIssue {
    /// The system does not trust the certificate. `sha256` identifies it.
    Untrusted {
        /// Fingerprint of the server's certificate (lowercase hex).
        sha256: String,
        /// Why the system rejected it.
        reason: String,
    },
    /// The server presents a different certificate than the one pinned.
    Changed {
        /// Pinned fingerprint.
        expected: String,
        /// Fingerprint the server presented.
        found: String,
    },
}

/// SHA-256 fingerprint of a DER certificate, lowercase hex without separators.
pub fn fingerprint(der: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, der);
    digest.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// Formats a fingerprint for people: `AB:CD:…`, in groups the user can compare.
pub fn display_fingerprint(sha256: &str) -> String {
    sha256
        .as_bytes()
        .chunks(2)
        .map(|pair| String::from_utf8_lossy(pair).to_uppercase())
        .collect::<Vec<_>>()
        .join(":")
}

/// Normalizes a fingerprint typed or pasted by a person (`AB:CD…`, spaces,
/// upper case). Returns `None` unless it is 32 bytes of hex.
pub fn parse_fingerprint(text: &str) -> Option<String> {
    let hex: String = text
        .chars()
        .filter(|c| !matches!(c, ':' | ' ' | '-'))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
}

/// Verifier used by every [`crate::ApiClient`].
pub(crate) struct LisekVerifier {
    platform: Arc<dyn ServerCertVerifier>,
    provider: Arc<CryptoProvider>,
    pin: Option<String>,
    last_issue: Mutex<Option<CertificateIssue>>,
}

impl fmt::Debug for LisekVerifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LisekVerifier")
            .field("pin", &self.pin)
            .finish_non_exhaustive()
    }
}

impl LisekVerifier {
    pub(crate) fn new(
        provider: Arc<CryptoProvider>,
        pin: Option<String>,
    ) -> Result<Self, rustls::Error> {
        let platform = rustls_platform_verifier::Verifier::new(provider.clone())?;
        Ok(Self {
            platform: Arc::new(platform),
            provider,
            pin,
            last_issue: Mutex::new(None),
        })
    }

    /// The problem behind the last failed handshake, if it was a certificate one.
    pub(crate) fn take_issue(&self) -> Option<CertificateIssue> {
        self.last_issue.lock().ok().and_then(|mut slot| slot.take())
    }

    fn record(&self, issue: CertificateIssue) {
        if let Ok(mut slot) = self.last_issue.lock() {
            *slot = Some(issue);
        }
    }
}

impl ServerCertVerifier for LisekVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let found = fingerprint(end_entity.as_ref());
        if let Some(expected) = &self.pin {
            if *expected == found {
                return Ok(ServerCertVerified::assertion());
            }
            self.record(CertificateIssue::Changed {
                expected: expected.clone(),
                found,
            });
            return Err(rustls::Error::General(
                "server certificate differs from the pinned one".to_owned(),
            ));
        }
        self.platform
            .verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now)
            .inspect_err(|error| {
                self.record(CertificateIssue::Untrusted {
                    sha256: found,
                    reason: error.to_string(),
                });
            })
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.provider.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_formats() {
        let fp = fingerprint(b"abc");
        assert_eq!(
            fp,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(display_fingerprint(&fp).starts_with("BA:78:16:BF"));
        assert_eq!(parse_fingerprint(&display_fingerprint(&fp)), Some(fp));
        assert_eq!(parse_fingerprint("abc"), None);
    }
}
