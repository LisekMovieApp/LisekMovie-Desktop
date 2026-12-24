//! Checking for a newer client version on GitHub Releases.
//!
//! The check reads the public release list of a repository
//! (`GET https://api.github.com/repos/{owner}/{repo}/releases`) and sends no
//! data about the user or their servers. Clients run it only when the user
//! asks for it (or allowed it in the settings).
//!
//! It also downloads a release's packages. The release's `SHA256SUMS` must
//! carry a minisign signature (`SHA256SUMS.minisig`) by one of the app's
//! [`UpdateKeys`]; then every file is checked against it before it is used.
//! The sums alone only show a damaged download: whoever can change a release
//! can change them too. See `docs/RELEASE_SIGNING.md`.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;

use crate::client_info::ClientInfo;
use crate::error::ApiError;
use crate::tls::LisekVerifier;

/// A published release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// Git tag, e.g. `v0.1.0-m4`.
    pub tag: String,
    /// Version without the leading `v`.
    pub version: String,
    /// Release title.
    pub name: String,
    /// Web page of the release (download links, notes).
    pub url: String,
    /// Marked as a pre-release.
    pub prerelease: bool,
    /// Files of the release (packages and `SHA256SUMS`).
    pub assets: Vec<Asset>,
}

/// One file of a release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    /// Direct download URL.
    pub url: String,
    pub size: u64,
}

impl Release {
    /// The asset with this exact name.
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
}

/// Name of the checksum file every release carries.
pub const CHECKSUMS: &str = "SHA256SUMS";

/// Name of the minisign signature of [`CHECKSUMS`].
pub const SIGNATURE: &str = "SHA256SUMS.minisig";

/// Largest package the client downloads.
pub const MAX_PACKAGE_BYTES: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    html_url: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

/// Base URL of the GitHub API. `LISEK_UPDATE_API` replaces it for tests, but
/// only with `https://` or a loopback `http://` address.
fn api_base() -> String {
    const DEFAULT: &str = "https://api.github.com";
    match std::env::var("LISEK_UPDATE_API") {
        Ok(url) if allowed_url(&url) => url.trim_end_matches('/').to_owned(),
        _ => DEFAULT.to_owned(),
    }
}

/// `https://…`, or plain HTTP to this machine (tests).
fn allowed_url(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("http://127.0.0.1:")
        || url.starts_with("http://localhost:")
}

fn http(
    info: &ClientInfo,
    timeout: Option<std::time::Duration>,
) -> Result<reqwest::Client, ApiError> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let verifier = Arc::new(
        LisekVerifier::new(provider.clone(), None).map_err(|e| ApiError::Setup(e.to_string()))?,
    );
    crate::client::build_http(info, provider, verifier, timeout)
}

/// Newest release of `repo` (`owner/name`) that is newer than `current`, or
/// `None` when `current` is up to date. Pre-releases count only when
/// `include_prereleases` is set or `current` is a pre-release itself.
pub async fn newer_release(
    repo: &str,
    current: &str,
    include_prereleases: bool,
    info: &ClientInfo,
) -> Result<Option<Release>, ApiError> {
    let http = http(info, Some(crate::client::REQUEST_TIMEOUT))?;
    let url = format!("{}/repos/{repo}/releases?per_page=30", api_base());
    let response = http
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|e| ApiError::from_reqwest(&e))?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| ApiError::from_reqwest(&e))?;
    if !status.is_success() {
        return Err(ApiError::from_response(status.as_u16(), None, &body));
    }
    let releases: Vec<GithubRelease> =
        serde_json::from_slice(&body).map_err(|e| ApiError::Decode(e.to_string()))?;
    Ok(pick_newer(releases, current, include_prereleases))
}

fn pick_newer(
    releases: Vec<GithubRelease>,
    current: &str,
    include_prereleases: bool,
) -> Option<Release> {
    let current = Version::parse(current)?;
    let allow_pre = include_prereleases || current.pre.is_some();
    releases
        .into_iter()
        .filter(|r| !r.draft && (allow_pre || !r.prerelease))
        .filter_map(|r| {
            let version = Version::parse(&r.tag_name)?;
            Some((version, r))
        })
        .filter(|(version, _)| version.cmp(&current) == Ordering::Greater)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(version, r)| Release {
            version: version.to_string(),
            name: r
                .name
                .filter(|n| !n.is_empty())
                .unwrap_or(r.tag_name.clone()),
            tag: r.tag_name,
            url: r.html_url,
            prerelease: r.prerelease,
            assets: r
                .assets
                .into_iter()
                .map(|a| Asset {
                    name: a.name,
                    url: a.browser_download_url,
                    size: a.size,
                })
                .collect(),
        })
}

/// The public keys that may sign a release: the main one and the spare one,
/// so losing one private key does not cut installed apps off from updates.
#[derive(Debug, Clone, Default)]
pub struct UpdateKeys(Vec<minisign_verify::PublicKey>);

impl UpdateKeys {
    /// Reads minisign public key files (`minisign -G` writes them). A file
    /// without a key in it is skipped; a broken key is an error.
    pub fn parse(files: &[&str]) -> Result<Self, SignatureError> {
        let mut keys = Vec::new();
        for file in files {
            let key = file
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("untrusted "));
            if let Some(key) = key {
                keys.push(
                    minisign_verify::PublicKey::from_base64(key)
                        .map_err(|_| SignatureError::BadKey)?,
                );
            }
        }
        Ok(Self(keys))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Checks that one of the keys signed `data`.
    pub fn verify(&self, data: &[u8], signature: &str) -> Result<(), SignatureError> {
        if self.is_empty() {
            return Err(SignatureError::NoKeys);
        }
        let signature =
            minisign_verify::Signature::decode(signature).map_err(|_| SignatureError::Invalid)?;
        if self
            .0
            .iter()
            .any(|key| key.verify(data, &signature, false).is_ok())
        {
            Ok(())
        } else {
            Err(SignatureError::Invalid)
        }
    }
}

/// Why a release's signature was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SignatureError {
    /// This build has no keys to check releases with.
    #[error("this build has no update keys")]
    NoKeys,
    /// A key built into the app cannot be read.
    #[error("an update key of this build is broken")]
    BadKey,
    /// The release carries no signature.
    #[error("the release is not signed")]
    Missing,
    /// The signature is broken, by another key, or for other contents.
    #[error("the release's signature is not valid")]
    Invalid,
}

/// Why a release's checksums cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ChecksumError {
    #[error(transparent)]
    Signature(#[from] SignatureError),
    #[error(transparent)]
    Api(#[from] ApiError),
}

/// Reads the release's `SHA256SUMS` (file name to lower-case hex digest) and
/// checks its signature. With `allow_unsigned`, a release without a
/// signature, or a build without keys, is let through; a wrong signature
/// never is.
pub async fn checksums(
    release: &Release,
    info: &ClientInfo,
    keys: &UpdateKeys,
    allow_unsigned: bool,
) -> Result<HashMap<String, String>, ChecksumError> {
    // Decided before anything is downloaded.
    if !allow_unsigned {
        if keys.is_empty() {
            return Err(SignatureError::NoKeys.into());
        }
        if release.asset(SIGNATURE).is_none() {
            return Err(SignatureError::Missing.into());
        }
    }
    let sums = small_asset(release, CHECKSUMS, info).await?;
    if release.asset(SIGNATURE).is_some() && !keys.is_empty() {
        let signature = small_asset(release, SIGNATURE, info).await?;
        keys.verify(&sums, &String::from_utf8_lossy(&signature))?;
    } else {
        tracing::warn!(tag = %release.tag, "installing an unsigned release (allowed in the settings)");
    }
    Ok(parse_checksums(&String::from_utf8_lossy(&sums)))
}

/// Downloads a small text file of the release (at most 1 MB).
async fn small_asset(
    release: &Release,
    name: &str,
    info: &ClientInfo,
) -> Result<Vec<u8>, ApiError> {
    let asset = release
        .asset(name)
        .ok_or_else(|| ApiError::Decode(format!("the release has no {name}")))?;
    if !allowed_url(&asset.url) {
        return Err(ApiError::Decode("insecure download address".into()));
    }
    let http = http(info, Some(crate::client::REQUEST_TIMEOUT))?;
    let response = http
        .get(&asset.url)
        .send()
        .await
        .map_err(|e| ApiError::from_reqwest(&e))?;
    let status = response.status();
    let body = response
        .bytes()
        .await
        .map_err(|e| ApiError::from_reqwest(&e))?;
    if !status.is_success() {
        return Err(ApiError::from_response(status.as_u16(), None, &body));
    }
    if body.len() > 1024 * 1024 {
        return Err(ApiError::Decode(format!("{name} is too large")));
    }
    Ok(body.to_vec())
}

/// Parses `sha256sum` output (`<hex>  <name>` or `<hex> *<name>`).
pub fn parse_checksums(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let (digest, name) = line.trim().split_once(char::is_whitespace)?;
            let name = name.trim_start().trim_start_matches('*');
            let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            (valid && !name.is_empty()).then(|| (name.to_owned(), digest.to_ascii_lowercase()))
        })
        .collect()
}

/// Downloads `asset` to `dest` and checks it against `expected` (hex
/// SHA-256). `progress` gets the bytes received so far. On any error the
/// partial file is removed.
pub async fn download(
    asset: &Asset,
    expected: &str,
    dest: &Path,
    info: &ClientInfo,
    mut progress: impl FnMut(u64),
) -> Result<(), ApiError> {
    use sha2::{Digest, Sha256};
    if !allowed_url(&asset.url) {
        return Err(ApiError::Decode("insecure download address".into()));
    }
    if asset.size > MAX_PACKAGE_BYTES {
        return Err(ApiError::Decode("the package is too large".into()));
    }
    let result = async {
        let http = http(info, None)?;
        let mut response = http
            .get(&asset.url)
            .send()
            .await
            .map_err(|e| ApiError::from_reqwest(&e))?;
        let status = response.status();
        if !status.is_success() {
            return Err(ApiError::from_response(status.as_u16(), None, b""));
        }
        let io = |e: std::io::Error| ApiError::Setup(format!("{}: {e}", dest.display()));
        let mut file = std::fs::File::create(dest).map_err(io)?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| ApiError::from_reqwest(&e))?
        {
            received += chunk.len() as u64;
            if received > MAX_PACKAGE_BYTES {
                return Err(ApiError::Decode("the package is too large".into()));
            }
            hasher.update(&chunk);
            file.write_all(&chunk).map_err(io)?;
            progress(received);
        }
        file.sync_all().map_err(io)?;
        let digest: String = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        if !digest.eq_ignore_ascii_case(expected) {
            return Err(ApiError::Decode(format!(
                "checksum mismatch for {}",
                asset.name
            )));
        }
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = std::fs::remove_file(dest);
    }
    result
}

/// `MAJOR.MINOR.PATCH[-PRE]`, ordered like SemVer, except that pre-release
/// parts compare naturally (`m10` after `m9`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl Version {
    /// Parses `1.2.3`, `v1.2.3-m4`; build metadata (`+…`) is ignored.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().trim_start_matches(['v', 'V']);
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, Some(pre.to_owned())),
            Some(_) => return None,
            None => (text, None),
        };
        let mut parts = core.split('.');
        let mut next = || parts.next().and_then(|p| p.parse::<u64>().ok());
        let (major, minor, patch) = (next()?, next()?, next()?);
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            major,
            minor,
            patch,
            pre,
        })
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (&self.pre, &other.pre) {
                (None, None) => Ordering::Equal,
                // A release is newer than its pre-releases.
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(a), Some(b)) => compare_pre(a, b),
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

fn compare_pre(a: &str, b: &str) -> Ordering {
    let mut left = a.split('.');
    let mut right = b.split('.');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match natural(x, y) {
                Ordering::Equal => continue,
                other => return other,
            },
        }
    }
}

/// Compares `m4` and `m10` as (`m`, 4) and (`m`, 10).
fn natural(a: &str, b: &str) -> Ordering {
    let split = |s: &str| {
        let digits = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (text, number) = s.split_at(s.len() - digits);
        (text.to_owned(), number.parse::<u64>().ok())
    };
    let (ta, na) = split(a);
    let (tb, nb) = split(b);
    ta.cmp(&tb).then(na.cmp(&nb)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn parses_and_orders_versions() {
        assert_eq!(v("v0.1.0-m4").to_string(), "0.1.0-m4");
        assert!(v("0.1.0-m10") > v("0.1.0-m9"));
        assert!(v("0.1.0") > v("0.1.0-m9"));
        assert!(v("0.1.0-m4") > v("0.1.0-dev"));
        assert!(v("0.2.0-m1") > v("0.1.0"));
        assert!(v("0.1.0-m4.1") > v("0.1.0-m4"));
        assert_eq!(v("0.1.0+build.5"), v("0.1.0"));
        assert!(Version::parse("latest").is_none());
        assert!(Version::parse("1.2").is_none());
    }

    fn release(tag: &str, prerelease: bool) -> GithubRelease {
        GithubRelease {
            tag_name: tag.into(),
            name: None,
            html_url: format!("https://example.invalid/{tag}"),
            prerelease,
            draft: false,
            assets: Vec::new(),
        }
    }

    #[test]
    fn picks_the_newest_newer_release() {
        let list = || {
            vec![
                release("deps-libmpv-2026-12-07", true),
                release("v0.1.0-m4", true),
                release("v0.1.0-m5", true),
                release("v0.0.9", false),
            ]
        };
        let newer = pick_newer(list(), "0.1.0-m4", false).unwrap();
        assert_eq!(newer.tag, "v0.1.0-m5");
        assert!(pick_newer(list(), "0.1.0-m5", false).is_none());
        // A stable build ignores pre-releases unless asked.
        assert!(pick_newer(list(), "0.0.9", false).is_none());
        assert_eq!(pick_newer(list(), "0.0.9", true).unwrap().tag, "v0.1.0-m5");
    }

    #[test]
    fn parses_checksums() {
        let a = "a".repeat(64);
        let text = format!(
            "{a}  lisekmovie-0.2.0-linux-x86_64.tar.gz\n{}  *SETUP.msi\nbad line\n",
            "B".repeat(64)
        );
        let sums = parse_checksums(&text);
        assert_eq!(sums["lisekmovie-0.2.0-linux-x86_64.tar.gz"], a);
        assert_eq!(sums["SETUP.msi"], "b".repeat(64));
        assert_eq!(sums.len(), 2);
    }

    /// A key pair made for the test and thrown away.
    fn pair() -> (minisign::KeyPair, String) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        let public = pair.pk.to_box().unwrap().into_string();
        (pair, public)
    }

    fn sign(pair: &minisign::KeyPair, data: &[u8]) -> String {
        minisign::sign(None, &pair.sk, data, None, None)
            .unwrap()
            .into_string()
    }

    #[test]
    fn signatures_by_either_key_pass() {
        let ((main, main_pub), (spare, spare_pub)) = (pair(), pair());
        let keys = UpdateKeys::parse(&[&main_pub, &spare_pub]).unwrap();
        let sums = b"aa  package.msi\n";
        assert_eq!(keys.verify(sums, &sign(&main, sums)), Ok(()));
        assert_eq!(keys.verify(sums, &sign(&spare, sums)), Ok(()));
    }

    #[test]
    fn wrong_signatures_are_refused() {
        let ((main, main_pub), (stranger, _)) = (pair(), pair());
        let keys = UpdateKeys::parse(&[&main_pub, "# no spare key yet\n"]).unwrap();
        let sums = b"aa  package.msi\n";
        let good = sign(&main, sums);
        for (data, signature) in [
            (&b"bb  package.msi\n"[..], good.clone()),
            (sums, sign(&stranger, sums)),
            (sums, String::new()),
            (sums, "not a signature".to_owned()),
        ] {
            assert_eq!(
                keys.verify(data, &signature),
                Err(SignatureError::Invalid),
                "{signature}"
            );
        }
        assert_eq!(
            UpdateKeys::default().verify(sums, &good),
            Err(SignatureError::NoKeys)
        );
        assert_eq!(
            UpdateKeys::parse(&["untrusted comment: x\nnot-a-key"]).unwrap_err(),
            SignatureError::BadKey
        );
        assert!(UpdateKeys::parse(&["# empty", ""]).unwrap().is_empty());
    }

    #[test]
    fn broken_or_foreign_public_keys_do_not_pass() {
        let ((main, main_pub), (_, foreign_pub)) = (pair(), pair());
        let sums = b"aa  package.msi\n";
        let signature = sign(&main, sums);
        // Somebody else's key in the app: the author's releases are refused.
        let foreign = UpdateKeys::parse(&[&foreign_pub]).unwrap();
        assert_eq!(
            foreign.verify(sums, &signature),
            Err(SignatureError::Invalid)
        );
        // A damaged key file stops everything, also next to a good one.
        let line = main_pub.lines().last().unwrap();
        let secret = main.sk.to_box(None).unwrap().into_string();
        for broken in [
            line[..line.len() - 4].to_owned(),
            format!("{line}AAAA"),
            line.replacen("RW", "AA", 1),
            // A private key pasted in place of the public one.
            secret,
        ] {
            for files in [
                vec![broken.as_str()],
                vec![main_pub.as_str(), broken.as_str()],
            ] {
                assert_eq!(
                    UpdateKeys::parse(&files).unwrap_err(),
                    SignatureError::BadKey
                );
            }
        }
    }

    #[test]
    fn only_secure_or_local_urls() {
        assert!(allowed_url("https://github.com/x"));
        assert!(allowed_url("http://127.0.0.1:8099/x"));
        assert!(!allowed_url("http://example.com/x"));
        assert!(!allowed_url("file:///etc/passwd"));
    }
}
