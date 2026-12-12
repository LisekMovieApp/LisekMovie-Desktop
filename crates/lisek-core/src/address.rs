//! Server addresses: what the user types, what the client stores, and whether
//! the connection to it is encrypted and local.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// Port the LisekMovie web panel and API listen on by default.
pub const DEFAULT_PORT: u16 = 8096;

/// A normalized server base URL: `scheme://host[:port][/prefix]`, without a
/// trailing slash, query, fragment or credentials. API paths are joined onto it
/// (`{base}/api/...`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ServerAddress {
    url: Url,
}

/// Why an address cannot be used.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    /// Nothing was entered.
    #[error("the address is empty")]
    Empty,
    /// The text is not a URL or host name.
    #[error("not a valid address: {0}")]
    Invalid(String),
    /// Only `http` and `https` are supported.
    #[error("unsupported scheme {0:?}, use http or https")]
    UnsupportedScheme(String),
    /// User names or passwords in the address are not allowed (they would be
    /// stored in plain text with the server list).
    #[error("the address must not contain a user name or password")]
    Credentials,
}

/// How the connection to a server is protected, for the UI warning rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Security {
    /// `https`.
    Encrypted,
    /// `http` to this machine or a private network: allowed without warning.
    LocalUnencrypted,
    /// `http` to a public address: allowed, with an "unencrypted" warning.
    PublicUnencrypted,
}

/// Where a host lives, judged from the address alone (no DNS lookup).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkScope {
    /// `localhost`, `127.0.0.0/8`, `::1`.
    Loopback,
    /// RFC 1918, link-local, CGNAT/VPN ranges, IPv6 ULA, and local-only host
    /// names (`.local`, `.lan`, `.home.arpa`, `.internal`, single-label names).
    Private,
    /// Everything else.
    Public,
}

/// True when the typed address names a port, e.g. `10.0.0.5:80` or
/// `[fd00::1]:8096`. `Url::port` cannot tell: it hides a scheme's own port.
fn has_explicit_port(input: &str) -> bool {
    let rest = input.split_once("://").map_or(input, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host_port = host_port.rsplit(']').next().unwrap_or("");
    host_port
        .rsplit_once(':')
        .is_some_and(|(_, port)| !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
}

impl ServerAddress {
    /// Parses an address the user typed and returns the base URLs to try, in
    /// order. A port the user typed is used exactly. Without a scheme, `https`
    /// is tried before `http`, and a missing port also tries the default
    /// LisekMovie port (8096) over `http`. With a scheme but no port, `http`
    /// tries 8096 first, then 80; `https` tries 443 first, then 8096.
    ///
    /// Accepted input: `host`, `host:port`, `http(s)://host[:port][/prefix]`,
    /// with or without a trailing slash, `/api` or `/login` (pasted from the
    /// browser; both are removed).
    pub fn candidates(input: &str) -> Result<Vec<ServerAddress>, AddressError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(AddressError::Empty);
        }
        if let Some((scheme, _)) = input.split_once("://") {
            if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
                return Err(AddressError::UnsupportedScheme(scheme.to_owned()));
            }
            let typed = Self::parse(input)?;
            if has_explicit_port(input) {
                return Ok(vec![typed]);
            }
            let mut alt = typed.url.clone();
            alt.set_port(Some(DEFAULT_PORT))
                .map_err(|()| AddressError::Invalid(input.to_owned()))?;
            let alt = ServerAddress { url: alt };
            return Ok(if typed.url.scheme() == "https" {
                vec![typed, alt]
            } else {
                vec![alt, typed]
            });
        }

        let https = Self::parse(&format!("https://{input}"))?;
        let mut list = vec![https.clone()];
        // Parsed on its own, so a typed `:443` stays on the http candidate.
        let http = Self::parse(&format!("http://{input}"))?.url;
        let has_port = has_explicit_port(input);
        if !has_port {
            let mut with_port = http.clone();
            with_port
                .set_port(Some(DEFAULT_PORT))
                .map_err(|()| AddressError::Invalid(input.to_owned()))?;
            list.push(ServerAddress { url: with_port });
        }
        list.push(ServerAddress { url: http });
        Ok(list)
    }

    /// Parses a full base URL (with scheme) and normalizes it.
    pub fn parse(input: &str) -> Result<ServerAddress, AddressError> {
        let input = input.trim();
        if input.is_empty() {
            return Err(AddressError::Empty);
        }
        let mut url = Url::parse(input).map_err(|e| AddressError::Invalid(e.to_string()))?;
        match url.scheme() {
            "http" | "https" => {}
            other => return Err(AddressError::UnsupportedScheme(other.to_owned())),
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(AddressError::Credentials);
        }
        if url.host().is_none() {
            return Err(AddressError::Invalid(input.to_owned()));
        }
        url.set_query(None);
        url.set_fragment(None);

        let mut segments: Vec<String> = url
            .path_segments()
            .map(|s| s.filter(|s| !s.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default();
        while let Some(last) = segments.last() {
            if last.eq_ignore_ascii_case("api") || last.eq_ignore_ascii_case("login") {
                segments.pop();
            } else {
                break;
            }
        }
        url.set_path(&segments.join("/"));
        Ok(ServerAddress { url })
    }

    /// The base URL as text, without a trailing slash.
    pub fn as_str(&self) -> &str {
        self.url.as_str().trim_end_matches('/')
    }

    /// The base URL.
    pub fn url(&self) -> &Url {
        &self.url
    }

    /// Builds `{base}/{path}`; `path` is relative, e.g. `api/health`, and may
    /// end with an already encoded query (`api/search?q=a%20b`).
    pub fn join(&self, path: &str) -> Url {
        let mut url = self.url.clone();
        let base = url.path().trim_end_matches('/').to_owned();
        let (path, query) = match path.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (path, None),
        };
        url.set_path(&format!("{base}/{}", path.trim_start_matches('/')));
        url.set_query(query);
        url
    }

    /// `true` for `https`.
    pub fn is_encrypted(&self) -> bool {
        self.url.scheme() == "https"
    }

    /// Host name or IP literal, for display.
    pub fn host(&self) -> String {
        self.url.host_str().unwrap_or_default().to_owned()
    }

    /// Where the host lives, from the address alone.
    pub fn scope(&self) -> NetworkScope {
        match self.url.host() {
            Some(Host::Ipv4(ip)) => ip_scope(IpAddr::V4(ip)),
            Some(Host::Ipv6(ip)) => ip_scope(IpAddr::V6(ip)),
            Some(Host::Domain(name)) => name_scope(name),
            None => NetworkScope::Public,
        }
    }

    /// Connection protection, used for the "unencrypted" warning.
    pub fn security(&self) -> Security {
        if self.is_encrypted() {
            Security::Encrypted
        } else if self.scope() == NetworkScope::Public {
            Security::PublicUnencrypted
        } else {
            Security::LocalUnencrypted
        }
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl TryFrom<String> for ServerAddress {
    type Error = AddressError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        ServerAddress::parse(&value)
    }
}

impl From<ServerAddress> for String {
    fn from(value: ServerAddress) -> Self {
        value.as_str().to_owned()
    }
}

/// Classifies an IP address.
pub fn ip_scope(ip: IpAddr) -> NetworkScope {
    match ip {
        IpAddr::V4(v4) => v4_scope(v4),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4_scope(v4),
            None => v6_scope(v6),
        },
    }
}

fn v4_scope(ip: Ipv4Addr) -> NetworkScope {
    let [a, b, ..] = ip.octets();
    if ip.is_loopback() {
        NetworkScope::Loopback
    } else if ip.is_private()
        || ip.is_link_local()
        // 100.64.0.0/10: carrier-grade NAT, also used by VPN overlays.
        || (a == 100 && (64..128).contains(&b))
    {
        NetworkScope::Private
    } else {
        NetworkScope::Public
    }
}

fn v6_scope(ip: Ipv6Addr) -> NetworkScope {
    let first = ip.segments()[0];
    if ip.is_loopback() {
        NetworkScope::Loopback
    } else if (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80 {
        // fc00::/7 unique local, fe80::/10 link-local.
        NetworkScope::Private
    } else {
        NetworkScope::Public
    }
}

fn name_scope(name: &str) -> NetworkScope {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost" || name.ends_with(".localhost") {
        return NetworkScope::Loopback;
    }
    const LOCAL_SUFFIXES: [&str; 5] = [".local", ".lan", ".home.arpa", ".internal", ".intranet"];
    if !name.contains('.') || LOCAL_SUFFIXES.iter().any(|s| name.ends_with(s)) {
        NetworkScope::Private
    } else {
        NetworkScope::Public
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(list: Vec<ServerAddress>) -> Vec<String> {
        list.into_iter().map(String::from).collect()
    }

    #[test]
    fn host_and_port_without_scheme() {
        assert_eq!(
            strs(ServerAddress::candidates("192.168.1.10:8096").unwrap()),
            ["https://192.168.1.10:8096", "http://192.168.1.10:8096"]
        );
    }

    #[test]
    fn bare_host_also_tries_default_port() {
        assert_eq!(
            strs(ServerAddress::candidates(" media.example.com/ ").unwrap()),
            [
                "https://media.example.com",
                "http://media.example.com:8096",
                "http://media.example.com"
            ]
        );
    }

    #[test]
    fn explicit_scheme_is_kept() {
        assert_eq!(
            strs(ServerAddress::candidates("HTTP://NAS.local:8096/").unwrap()),
            ["http://nas.local:8096"]
        );
    }

    #[test]
    fn scheme_without_port_also_tries_default_port() {
        assert_eq!(
            strs(ServerAddress::candidates("http://192.168.1.20").unwrap()),
            ["http://192.168.1.20:8096", "http://192.168.1.20"]
        );
        assert_eq!(
            strs(ServerAddress::candidates("https://movies.example.com/lisek").unwrap()),
            [
                "https://movies.example.com/lisek",
                "https://movies.example.com:8096/lisek"
            ]
        );
    }

    #[test]
    fn typed_default_port_is_used_exactly() {
        assert_eq!(
            strs(ServerAddress::candidates("http://192.168.1.20:80").unwrap()),
            ["http://192.168.1.20"]
        );
        assert_eq!(
            strs(ServerAddress::candidates("nas.local:443").unwrap()),
            ["https://nas.local", "http://nas.local:443"]
        );
        assert!(!has_explicit_port("[fd00::1]"));
        assert!(has_explicit_port("[fd00::1]:9000"));
        assert!(!has_explicit_port("host/path:8096"));
    }

    #[test]
    fn pasted_browser_paths_are_removed() {
        let a = ServerAddress::parse("https://x.example.com/lisek/login?next=/home#top").unwrap();
        assert_eq!(a.as_str(), "https://x.example.com/lisek");
        let b = ServerAddress::parse("http://10.1.2.3:8096/api/").unwrap();
        assert_eq!(b.as_str(), "http://10.1.2.3:8096");
    }

    #[test]
    fn join_keeps_prefix() {
        let a = ServerAddress::parse("https://x.example.com/lisek/").unwrap();
        assert_eq!(
            a.join("api/health").as_str(),
            "https://x.example.com/lisek/api/health"
        );
        let b = ServerAddress::parse("http://h:1").unwrap();
        assert_eq!(b.join("/api/status").as_str(), "http://h:1/api/status");
        assert_eq!(
            b.join("api/search?q=a%20b&limit=5").as_str(),
            "http://h:1/api/search?q=a%20b&limit=5"
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(ServerAddress::candidates("  "), Err(AddressError::Empty));
        assert!(matches!(
            ServerAddress::candidates("ftp://x"),
            Err(AddressError::UnsupportedScheme(_))
        ));
        assert_eq!(
            ServerAddress::parse("http://user:pw@host"),
            Err(AddressError::Credentials)
        );
        assert!(ServerAddress::candidates("http://").is_err());
    }

    #[test]
    fn security_rules() {
        let sec = |s: &str| ServerAddress::parse(s).unwrap().security();
        assert_eq!(sec("https://example.com"), Security::Encrypted);
        assert_eq!(sec("http://192.168.0.5:8096"), Security::LocalUnencrypted);
        assert_eq!(sec("http://10.0.0.1"), Security::LocalUnencrypted);
        assert_eq!(sec("http://172.20.1.1"), Security::LocalUnencrypted);
        assert_eq!(sec("http://100.100.1.1"), Security::LocalUnencrypted);
        assert_eq!(sec("http://localhost:8096"), Security::LocalUnencrypted);
        assert_eq!(sec("http://[::1]:8096"), Security::LocalUnencrypted);
        assert_eq!(sec("http://[fd00::1]"), Security::LocalUnencrypted);
        assert_eq!(sec("http://nas.local"), Security::LocalUnencrypted);
        assert_eq!(sec("http://nas"), Security::LocalUnencrypted);
        assert_eq!(sec("http://8.8.8.8"), Security::PublicUnencrypted);
        assert_eq!(sec("http://media.example.com"), Security::PublicUnencrypted);
        assert_eq!(sec("http://[2001:db8::1]"), Security::PublicUnencrypted);
    }

    #[test]
    fn serde_round_trip() {
        let a = ServerAddress::parse("https://x.example.com/p").unwrap();
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, "\"https://x.example.com/p\"");
        let back: ServerAddress = serde_json::from_str(&json).unwrap();
        assert_eq!(back, a);
    }
}
