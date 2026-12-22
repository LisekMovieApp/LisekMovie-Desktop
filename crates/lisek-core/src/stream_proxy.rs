//! Loopback proxy for media streams of HTTPS servers.
//!
//! A media engine (libmpv/FFmpeg) has its own TLS stack: it does not know a
//! certificate the user pinned for a self-signed server, and on some systems
//! it has no CA store at all. So for `https` servers the player talks plain
//! HTTP to this proxy on `127.0.0.1`, and the proxy fetches from the server
//! with the client's own TLS checks (pinned certificate included). See
//! `docs/ADR-001-ui-framework.md` ("TLS for libmpv").
//!
//! - Listens on `127.0.0.1` with a random port; nothing else can reach it.
//! - Every URL starts with a random per-proxy path segment, so other local
//!   programs cannot guess URLs and use the session's tickets.
//! - Only `GET` and `HEAD`; `Range` is forwarded, so seeking works.
//! - One request per connection (`Connection: close`); FFmpeg handles that.
//! - Paths are relative to the server's base URL and keep their query, so
//!   relative HLS child URLs resolve through the proxy too.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::address::ServerAddress;
use crate::client::ApiClient;
use crate::error::ApiError;

/// Headers copied from the server's answer to the player.
const PASSED_HEADERS: [&str; 6] = [
    "content-type",
    "content-length",
    "content-range",
    "accept-ranges",
    "last-modified",
    "etag",
];

/// Largest request head accepted from the player.
const MAX_HEAD: usize = 16 * 1024;

/// A running proxy. Dropping it stops listening; open transfers end with it.
#[derive(Debug)]
pub struct StreamProxy {
    address: SocketAddr,
    secret: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for StreamProxy {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Upstream {
    http: reqwest::Client,
    server: ServerAddress,
    secret: String,
    client: ApiClient,
    /// Adds the session header to every upstream request (music streams),
    /// so the token never reaches the media engine.
    with_session: bool,
}

impl StreamProxy {
    /// Starts a proxy for `client`'s server. Must be called inside a Tokio
    /// runtime.
    pub async fn start(client: &ApiClient) -> Result<Self, ApiError> {
        Self::start_inner(client, false).await
    }

    /// Like [`StreamProxy::start`], but every upstream request also carries
    /// the client's session header. For streams that take the session
    /// rather than a ticket (music). Also worth it for plain `http`
    /// servers: the token stays out of the player's URLs and logs.
    pub async fn start_with_session(client: &ApiClient) -> Result<Self, ApiError> {
        client.session_header()?;
        Self::start_inner(client, true).await
    }

    async fn start_inner(client: &ApiClient, with_session: bool) -> Result<Self, ApiError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|e| ApiError::Setup(format!("stream proxy: {e}")))?;
        let address = listener
            .local_addr()
            .map_err(|e| ApiError::Setup(format!("stream proxy: {e}")))?;
        let secret = random_segment();
        let upstream = Arc::new(Upstream {
            http: client.streaming_http()?,
            server: client.address().clone(),
            secret: secret.clone(),
            client: client.clone(),
            with_session,
        });
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let upstream = upstream.clone();
                tokio::spawn(async move {
                    if let Err(error) = serve(stream, &upstream).await {
                        tracing::debug!(%error, "stream proxy connection ended");
                    }
                });
            }
        });
        Ok(Self {
            address,
            secret,
            task,
        })
    }

    /// Local URL for a server-relative URL such as
    /// `/api/playback/{s}/stream?ticket=…`. Contains the ticket: do not log.
    pub fn local_url(&self, relative: &str) -> String {
        format!(
            "http://{}/{}/{}",
            self.address,
            self.secret,
            relative.trim_start_matches('/')
        )
    }
}

fn random_segment() -> String {
    let mut bytes = [0u8; 16];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut bytes)
        .expect("system random source");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

async fn serve(mut stream: TcpStream, upstream: &Upstream) -> std::io::Result<()> {
    let head = read_head(&mut stream).await?;
    let Some(request) = parse_head(&head) else {
        return respond(&mut stream, 400, "Bad Request").await;
    };
    if request.method != "GET" && request.method != "HEAD" {
        return respond(&mut stream, 405, "Method Not Allowed").await;
    }
    let prefix = format!("/{}/", upstream.secret);
    let Some(relative) = request.target.strip_prefix(&prefix) else {
        return respond(&mut stream, 404, "Not Found").await;
    };
    let url = upstream.server.join(relative);
    let method = if request.method == "HEAD" {
        reqwest::Method::HEAD
    } else {
        reqwest::Method::GET
    };
    let mut builder = upstream.http.request(method, url);
    if upstream.with_session {
        // Read for every request: the token changes while the app runs.
        let Ok(session) = upstream.client.session_header() else {
            return respond(&mut stream, 401, "Unauthorized").await;
        };
        builder = builder.header(reqwest::header::AUTHORIZATION, session);
    }
    if let Some(range) = request.range {
        builder = builder.header(reqwest::header::RANGE, range);
    }
    let sent = match builder.build() {
        Ok(request) => upstream.client.execute_with(&upstream.http, request).await,
        Err(error) => Err(ApiError::from_reqwest(&error)),
    };
    let mut response = match sent {
        Ok(response) => response,
        Err(error) => {
            tracing::debug!(%error, "stream proxy upstream failed");
            return respond(&mut stream, 502, "Bad Gateway").await;
        }
    };

    let status = response.status();
    let mut out = format!(
        "HTTP/1.1 {} {}\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    );
    for name in PASSED_HEADERS {
        if let Some(value) = response.headers().get(name).and_then(|v| v.to_str().ok()) {
            out.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    out.push_str("connection: close\r\n\r\n");
    stream.write_all(out.as_bytes()).await?;
    if request.method == "GET" {
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| std::io::Error::other(e.to_string()))?
        {
            stream.write_all(&chunk).await?;
        }
    }
    stream.shutdown().await
}

async fn respond(stream: &mut TcpStream, status: u16, reason: &str) -> std::io::Result<()> {
    let out =
        format!("HTTP/1.1 {status} {reason}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    stream.write_all(out.as_bytes()).await?;
    stream.shutdown().await
}

async fn read_head(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut head = Vec::with_capacity(1024);
    let mut buf = [0u8; 1024];
    loop {
        let n = stream.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        head.extend_from_slice(&buf[..n]);
        if head.windows(4).any(|w| w == b"\r\n\r\n") || head.len() > MAX_HEAD {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&head).into_owned())
}

#[derive(Debug, PartialEq, Eq)]
struct Request<'a> {
    method: &'a str,
    target: &'a str,
    range: Option<&'a str>,
}

fn parse_head(head: &str) -> Option<Request<'_>> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?, first.next()?);
    let range = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("range"))
        .map(|(_, value)| value.trim());
    Some(Request {
        method,
        target,
        range,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_request_head() {
        let head =
            "GET /abc/api/x?ticket=t HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=10-\r\n\r\n";
        assert_eq!(
            parse_head(head),
            Some(Request {
                method: "GET",
                target: "/abc/api/x?ticket=t",
                range: Some("bytes=10-"),
            })
        );
        assert_eq!(parse_head("").map(|r| r.method), None);
    }

    #[test]
    fn secret_is_random_hex() {
        let (a, b) = (random_segment(), random_segment());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    }
}
