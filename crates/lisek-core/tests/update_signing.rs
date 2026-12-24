//! Downloading a signed update from a mocked release.

use lisek_core::ClientInfo;
use lisek_core::updates::{
    Asset, CHECKSUMS, ChecksumError, Release, SIGNATURE, SignatureError, UpdateKeys, checksums,
    download,
};
use sha2::{Digest, Sha256};
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

const PACKAGE: &str = "lisekmovie-9.9.9-windows-x86_64-setup.msi";

fn info() -> ClientInfo {
    ClientInfo::new("LisekMovie Desktop", "test-host", "dev-1")
}

fn sums_of(package: &[u8]) -> String {
    let digest: String = Sha256::digest(package)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("{digest}  {PACKAGE}\n")
}

/// A release whose files are served by `server`.
async fn release(server: &MockServer, files: &[(&str, Vec<u8>)]) -> Release {
    let mut assets = Vec::new();
    for (name, body) in files {
        Mock::given(path(format!("/{name}")))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(body.clone()))
            .mount(server)
            .await;
        assets.push(Asset {
            name: (*name).to_owned(),
            url: format!("{}/{name}", server.uri()),
            size: body.len() as u64,
        });
    }
    Release {
        tag: "v9.9.9".into(),
        version: "9.9.9".into(),
        name: "test".into(),
        url: "https://example.invalid".into(),
        prerelease: false,
        assets,
    }
}

/// A throw-away key pair: the public key file and a signing function.
fn keys() -> (UpdateKeys, impl Fn(&[u8]) -> Vec<u8>) {
    let pair =
        minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).unwrap();
    let public = pair.pk.to_box().unwrap().into_string();
    let sign = move |data: &[u8]| {
        minisign::sign(None, &pair.sk, data, None, None)
            .unwrap()
            .into_string()
            .into_bytes()
    };
    (UpdateKeys::parse(&[&public]).unwrap(), sign)
}

fn refused(result: Result<impl std::fmt::Debug, ChecksumError>) -> SignatureError {
    match result {
        Err(ChecksumError::Signature(e)) => e,
        other => panic!("expected a signature error, got {other:?}"),
    }
}

#[tokio::test]
async fn signed_release_is_checked_down_to_the_package() {
    let server = MockServer::start().await;
    let (keys, sign) = keys();
    let sums = sums_of(b"the package");
    let signature = sign(sums.as_bytes());
    let release = release(
        &server,
        &[
            (CHECKSUMS, sums.into_bytes()),
            (SIGNATURE, signature),
            // Swapped on the server after signing.
            (PACKAGE, b"something else".to_vec()),
        ],
    )
    .await;
    let sums = checksums(&release, &info(), &keys, false).await.unwrap();
    let dest = std::env::temp_dir().join(format!("lisek-signing-{}", std::process::id()));
    let asset = release.asset(PACKAGE).unwrap();
    let error = download(asset, &sums[PACKAGE], &dest, &info(), |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("checksum mismatch"), "{error}");
    assert!(!dest.exists());
}

#[tokio::test]
async fn unsigned_release_needs_the_setting() {
    let server = MockServer::start().await;
    let (keys, _) = keys();
    let release = release(&server, &[(CHECKSUMS, sums_of(b"x").into_bytes())]).await;
    assert_eq!(
        refused(checksums(&release, &info(), &keys, false).await),
        SignatureError::Missing
    );
    assert_eq!(
        refused(checksums(&release, &info(), &UpdateKeys::default(), false).await),
        SignatureError::NoKeys
    );
    assert_eq!(
        checksums(&release, &info(), &keys, true)
            .await
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn changed_sums_are_refused_even_with_the_setting() {
    let server = MockServer::start().await;
    let (keys, sign) = keys();
    let signature = sign(sums_of(b"the package").as_bytes());
    let release = release(
        &server,
        &[
            (CHECKSUMS, sums_of(b"another package").into_bytes()),
            (SIGNATURE, signature),
        ],
    )
    .await;
    for allow_unsigned in [false, true] {
        assert_eq!(
            refused(checksums(&release, &info(), &keys, allow_unsigned).await),
            SignatureError::Invalid
        );
    }
}
