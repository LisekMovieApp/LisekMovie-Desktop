//! Certificate pinning against a local HTTPS server with a self-signed
//! certificate (generated per test run, nothing is written to disk).

use std::sync::Arc;

use lisek_core::tls::fingerprint;
use lisek_core::{
    ApiClient, ApiError, CertificateIssue, ClientInfo, ConnectError, ErrorKind, ServerAddress,
    connect, probe_pinned,
};
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Starts an HTTPS server answering `/api/health` and `/api/status` like a
/// LisekMovie server. Returns its port and the certificate fingerprint.
async fn self_signed_server() -> (u16, String) {
    let generated =
        rcgen::generate_simple_self_signed(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
    let cert = generated.cert.der().clone();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(
        generated.signing_key.serialize_der(),
    ));
    let sha = fingerprint(cert.as_ref());
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                return;
            };
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(mut tls) = acceptor.accept(tcp).await else {
                    return;
                };
                let mut buf = vec![0u8; 4096];
                let mut read = 0;
                while !buf[..read].windows(4).any(|w| w == b"\r\n\r\n") && read < buf.len() {
                    match tls.read(&mut buf[read..]).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => read += n,
                    }
                }
                let request = String::from_utf8_lossy(&buf[..read]);
                let path = request.split_whitespace().nth(1).unwrap_or("/");
                let (status, body) = match path {
                    "/api/health" => (
                        "200 OK",
                        r#"{"status":"ok","service":"lisek-server","version":"1.0.0-beta"}"#,
                    ),
                    "/api/status" => (
                        "200 OK",
                        r#"{"setup_required":false,"database_connected":true}"#,
                    ),
                    _ => ("404 Not Found", ""),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = tls.write_all(response.as_bytes()).await;
                let _ = tls.shutdown().await;
            });
        }
    });
    (port, sha)
}

fn info() -> ClientInfo {
    ClientInfo::new("LisekMovie Desktop (tests)", "test", "tls")
}

fn address(port: u16) -> ServerAddress {
    ServerAddress::parse(&format!("https://127.0.0.1:{port}")).unwrap()
}

#[tokio::test]
async fn untrusted_certificate_reports_its_fingerprint() {
    let (port, sha) = self_signed_server().await;
    let client = ApiClient::new(address(port), info()).unwrap();
    let error = client.health().await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::CertificateUntrusted, "{error:?}");
    match error {
        ApiError::Certificate(CertificateIssue::Untrusted { sha256, .. }) => {
            assert_eq!(sha256, sha)
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn pinned_certificate_is_accepted() {
    let (port, sha) = self_signed_server().await;
    let probe = probe_pinned(&address(port), &info(), &sha).await.unwrap();
    assert_eq!(probe.identity.version, "1.0.0-beta");
}

#[tokio::test]
async fn other_certificate_than_the_pin_is_rejected() {
    let (port, sha) = self_signed_server().await;
    let wrong = "00".repeat(32);
    let client =
        ApiClient::with_pinned_certificate(address(port), info(), Some(wrong.clone())).unwrap();
    match client.health().await.unwrap_err() {
        ApiError::Certificate(CertificateIssue::Changed { expected, found }) => {
            assert_eq!(expected, wrong);
            assert_eq!(found, sha);
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[tokio::test]
async fn connect_does_not_fall_back_to_http_on_certificate_errors() {
    let (port, _) = self_signed_server().await;
    let error = connect(&format!("127.0.0.1:{port}"), &info())
        .await
        .unwrap_err();
    let ConnectError::NotFound { attempts } = &error else {
        panic!("unexpected {error:?}");
    };
    assert_eq!(attempts.len(), 1, "stopped after the https attempt");
    assert_eq!(
        error.main_error().map(ApiError::kind),
        Some(ErrorKind::CertificateUntrusted)
    );
}

#[tokio::test]
async fn stream_proxy_uses_the_pinned_certificate() {
    let (port, sha) = self_signed_server().await;
    let address = ServerAddress::parse(&format!("https://127.0.0.1:{port}")).unwrap();
    let pinned = ApiClient::with_pinned_certificate(address.clone(), info(), Some(sha)).unwrap();
    let proxy = lisek_core::StreamProxy::start(&pinned).await.unwrap();
    let body = plain_get(&proxy.local_url("/api/health")).await;
    assert!(body.starts_with("HTTP/1.1 200"), "{body}");
    assert!(body.contains("lisek-server"), "{body}");

    // Without the pin the self-signed certificate is refused upstream.
    let unpinned = ApiClient::new(address, info()).unwrap();
    let proxy = lisek_core::StreamProxy::start(&unpinned).await.unwrap();
    let body = plain_get(&proxy.local_url("/api/health")).await;
    assert!(body.starts_with("HTTP/1.1 502"), "{body}");
}

/// Plain HTTP GET against the local proxy, whole answer as text.
async fn plain_get(url: &str) -> String {
    let rest = url.trim_start_matches("http://");
    let (host, target) = rest.split_once('/').unwrap();
    let mut stream = tokio::net::TcpStream::connect(host).await.unwrap();
    let request = format!("GET /{target} HTTP/1.1\r\nHost: {host}\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    String::from_utf8_lossy(&answer).into_owned()
}
