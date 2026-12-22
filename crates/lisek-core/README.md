# lisek-core

Platform-independent core of the LisekMovie clients: server addresses, server detection,
the HTTP API client, authentication and the data types the server sends. It is used by the
desktop client in this repository and is meant to be reused by the Android client.

Rules for this crate:

- No UI toolkit, media engine or OS-specific code. Anything platform-specific (secret
  storage, config paths, playback) is a trait the application implements.
- The public API below is kept stable. Breaking changes are listed in the changelog and
  bump the minor version while the crate is `0.x`.
- Secrets never appear in `Debug` output or logs: [`SessionToken`] and [`ApiClient`] redact
  the token, and the password passed to `login` is not stored.

## Main types

| Item | What it is |
|---|---|
| `ServerAddress` | Normalized base URL (`scheme://host[:port][/prefix]`). `candidates(input)` turns what the user typed into the URLs to try; `security()` says whether the "unencrypted" warning applies. |
| `Security`, `NetworkScope` | `Encrypted`, `LocalUnencrypted` (LAN/VPN/loopback `http`, no warning) or `PublicUnencrypted` (warning). Judged from the address only, no DNS lookup. |
| `connect(input, info)` | Tries every candidate address and returns the first LisekMovie server as a `ServerProbe`. Never falls back from a failed TLS check to plain `http`. |
| `probe(address, info)` | Checks one known address. |
| `ServerProbe` | Identity, `ApiLevel`, features, `setup_required`, `database_connected`. |
| `ServerIdentity` | Address, optional `server_id` and name, version. `key()` de-duplicates servers. |
| `ApiLevel` | `Legacy0` = compatibility mode "API 0" for servers up to `1.0.0-beta` (no `/api/system/info`); `V1` once servers report `api_version`. |
| `ApiClient` | Client for one server: `health`, `status`, `system_info`, `login`, `me`, `change_password`, `logout`, the browsing calls below and `get_json`. Cheap to clone. `with_pinned_certificate` accepts only one certificate (self-signed home servers). |
| Browsing (`browse`) | `home`, `watch_list` ("Continue watching" comes from `/api/me/list`), `libraries`, `library_items(id, &LibraryQuery)` (page, size, sort, letter, title filter), `library_letters`, `library_row` (recent, recommended, popular, collections), `media_item`, `item_details`, `item_people`, `item_collection` (`None` on `204`), `collection`, `season_cards`, `season`, `search` (queries shorter than 2 characters return empty results without a request). Models are lenient: missing or `null` fields decode to defaults. |
| `image(path, etag, last_modified)` | Fetches a `*_url` image with the session in the header (never `?token=`); returns `ImageResponse::Fresh { bytes, etag, last_modified }` or `NotModified` for a conditional request. |
| `tls` | `fingerprint`, `display_fingerprint`, `parse_fingerprint`; `CertificateIssue::{Untrusted, Changed}` carried by `ApiError::Certificate`. |
| `probe_pinned(address, info, sha256)` | `probe` for a server whose certificate the user accepted. |
| `ClientInfo` | Client name, device name, installation id and version; sent at login and in the `Authorization` header. |
| `SessionToken` | Opaque access or refresh token with redacted `Debug`. |
| `Session`, `Tokens`, `TokenKeeper` | One signed-in session shared by all clients of a server (`ApiClient::with_session`). When the server refuses an expired access token (`401 invalid_token`), the client renews the session once for all waiting calls, hands the new tokens to the `TokenKeeper` and sends the call again. Servers without refresh tokens keep the classic 30-day session. |
| `ApiError`, `ErrorKind` | Every failure. `kind()` gives a stable category for the UI (`InvalidCredentials`, `SessionExpired`, `PasswordChangeRequired`, `RateLimited` with `retry_after()`, `ServerNotReady`, `Connection`, `CertificateUntrusted`, `CertificateChanged`, ...). Both enums are `#[non_exhaustive]`: always keep a `_` arm. Status codes are mapped first, `error_code` second; a JSON body is never required. |
| `SecretStore` | Trait for storing tokens (OS keyring on desktop, Android Keystore on Android). |

## Example

```rust
use lisek_core::{connect, ApiClient, ClientInfo, ErrorKind, Security};

async fn sign_in(typed: &str, user: &str, password: &str) -> Result<(), Box<dyn std::error::Error>> {
    let info = ClientInfo::new("LisekMovie Desktop", "my-pc", "installation-uuid");

    // "192.168.1.10:8096", "https://media.example.com/lisek", ...
    let server = connect(typed, &info).await?;
    if server.security() == Security::PublicUnencrypted {
        // show the "unencrypted connection" warning
    }
    if !server.is_ready() {
        // setup not finished or database down: explain instead of the login form
    }

    let mut client = ApiClient::new(server.identity.address.clone(), info)?;
    match client.login(user, password).await {
        Ok(login) if login.user.must_change_password => { /* show password change */ }
        Ok(_) => {
            // to stay signed in after a restart, share a `Session` with a
            // `TokenKeeper` that writes to a SecretStore (`with_session`)
        }
        Err(e) if e.kind() == ErrorKind::InvalidCredentials => { /* wrong password */ }
        Err(e) if e.kind() == ErrorKind::RateLimited => { /* wait e.retry_after() */ }
        Err(e) => return Err(e.into()),
    }
    let me = client.me().await?;
    println!("signed in as {}", me.user.username);
    Ok(())
}
```

## Runtime and TLS

The client is async and uses `reqwest` with `rustls` (`ring` crypto, no OpenSSL, no
`aws-lc`). It needs a Tokio runtime. Certificates are checked against the operating
system's trust store via `rustls-platform-verifier`. On Android that verifier must be
initialized once from Java/Kotlin (see the `rustls-platform-verifier` documentation).
Per-server pinning: when the system rejects a certificate, the error is
`ApiError::Certificate(CertificateIssue::Untrusted { sha256, .. })` (`ErrorKind::CertificateUntrusted`).
After the user compares and accepts the fingerprint, create the client with
`ApiClient::with_pinned_certificate(.., Some(sha256))`. A pinned server that later presents another
certificate fails with `CertificateIssue::Changed` until the user decides again. `connect` never falls
back from a certificate error to plain `http`.

## Tests

```sh
cargo test -p lisek-core                 # unit tests + mock HTTP server
```

Tests against a real server run when `LISEK_TEST_URL`, `LISEK_TEST_USER` and
`LISEK_TEST_PASS` are set (for example from a local, git-ignored `.env`). Without them they
are skipped. With them set and the server unreachable, they fail instead of falling back to
mocks.
