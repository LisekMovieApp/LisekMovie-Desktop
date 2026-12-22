//! Servers that announce themselves on the local network (`_lisek._tcp`,
//! mDNS / DNS-SD). This module reads the announcements and checks them; the
//! application listens for them with whatever its platform offers.
//!
//! Anyone on the network can announce anything, so an announcement is only a
//! hint: addresses outside the local network are dropped, names are cleaned,
//! and the address has to answer as the announced server.

use std::net::IpAddr;

use crate::address::{NetworkScope, ServerAddress, ip_scope};
use crate::client::ApiClient;
use crate::client_info::ClientInfo;
use crate::error::ErrorKind;

/// The announced service type.
pub const SERVICE_TYPE: &str = "_lisek._tcp.local.";

/// Longest server name shown.
const NAME_CHARS: usize = 60;
/// Most addresses of one announcement that are tried.
const MAX_ADDRESSES: usize = 6;

/// An announcement, before anything was asked of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Announcement {
    pub server_id: Option<String>,
    pub name: String,
    pub version: Option<String>,
    /// Where the server may be reached, IPv4 first.
    pub addresses: Vec<ServerAddress>,
}

/// A server on the local network that answered as announced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundServer {
    /// The server id, or the address when the server sent no id.
    pub key: String,
    pub name: String,
    pub address: ServerAddress,
}

impl Announcement {
    /// Reads an announcement: the instance name, the addresses and port it
    /// resolved to, and its TXT record. `None` when no address in it can be
    /// used.
    pub fn read<'a>(
        instance: &str,
        ips: impl IntoIterator<Item = IpAddr>,
        port: u16,
        txt: impl Fn(&str) -> Option<&'a str>,
    ) -> Option<Self> {
        if port == 0 {
            return None;
        }
        let scheme = match txt("scheme") {
            Some("https") => "https",
            // Absent on servers that do not say.
            Some("http") | None => "http",
            Some(_) => return None,
        };
        let mut ips: Vec<IpAddr> = ips.into_iter().filter(|ip| usable(*ip)).collect();
        ips.sort_by_key(|ip| (ip.is_ipv6(), *ip));
        ips.dedup();
        let addresses: Vec<ServerAddress> = ips
            .into_iter()
            .take(MAX_ADDRESSES)
            .filter_map(|ip| {
                let host = match ip {
                    IpAddr::V4(ip) => ip.to_string(),
                    IpAddr::V6(ip) => format!("[{ip}]"),
                };
                ServerAddress::parse(&format!("{scheme}://{host}:{port}")).ok()
            })
            .collect();
        if addresses.is_empty() {
            return None;
        }
        let name = clean(txt("name").unwrap_or_default());
        let name = if name.is_empty() {
            clean(instance)
        } else {
            name
        };
        Some(Self {
            server_id: txt("id").map(clean).filter(|id| !id.is_empty()),
            name: if name.is_empty() {
                "LisekMovie".to_owned()
            } else {
                name
            },
            version: txt("version").map(clean).filter(|v| !v.is_empty()),
            addresses,
        })
    }

    /// Asks the announced addresses for `/api/client/hello`. `None` when none
    /// of them is the announced LisekMovie server. A server whose certificate
    /// the system does not trust is kept: choosing it shows the certificate
    /// question.
    pub async fn check(self, info: &ClientInfo) -> Option<FoundServer> {
        for address in self.addresses {
            let Ok(client) = ApiClient::new(address.clone(), info.clone()) else {
                continue;
            };
            let name = match client.hello().await {
                Ok(Some(hello)) if hello.product.as_deref() == Some("lisek-server") => {
                    let other = self
                        .server_id
                        .as_ref()
                        .zip(hello.server_id.as_ref())
                        .is_some_and(|(said, is)| said != is);
                    if other {
                        continue;
                    }
                    hello
                        .server_name
                        .map(|n| clean(&n))
                        .filter(|n| !n.is_empty())
                }
                Err(error) if error.kind() == ErrorKind::CertificateUntrusted => None,
                _ => continue,
            };
            return Some(FoundServer {
                key: self
                    .server_id
                    .clone()
                    .unwrap_or_else(|| address.as_str().to_owned()),
                name: name.unwrap_or(self.name),
                address,
            });
        }
        None
    }
}

/// An address on the local network that can be written in a URL (link-local
/// IPv6 needs the interface as well, so it cannot).
fn usable(ip: IpAddr) -> bool {
    if ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    if matches!(ip, IpAddr::V6(v6) if v6.is_unicast_link_local()) {
        return false;
    }
    ip_scope(ip) != NetworkScope::Public
}

/// A name from the network as one line of plain text.
fn clean(text: &str) -> String {
    let line: String = text
        .chars()
        // Also the invisible characters that reorder text.
        .filter(|c| {
            !c.is_control()
                && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}')
        })
        .take(NAME_CHARS)
        .collect();
    line.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txt(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<&'static str> {
        let pairs = pairs.to_vec();
        move |key| pairs.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
    }

    fn ips(list: &[&str]) -> Vec<IpAddr> {
        list.iter().map(|ip| ip.parse().unwrap()).collect()
    }

    #[test]
    fn full_record() {
        let found = Announcement::read(
            "Dom",
            ips(&["fd00::5", "192.168.1.20", "fe80::1"]),
            8096,
            txt(&[
                ("id", "abc"),
                ("name", "Dom"),
                ("version", "1.2.0"),
                ("api", "1"),
                ("path", "/api"),
                ("scheme", "http"),
            ]),
        )
        .unwrap();
        assert_eq!(found.server_id.as_deref(), Some("abc"));
        assert_eq!(found.version.as_deref(), Some("1.2.0"));
        let addresses: Vec<&str> = found.addresses.iter().map(ServerAddress::as_str).collect();
        assert_eq!(addresses.len(), 2);
        assert!(addresses[0].starts_with("http://192.168.1.20:8096"));
        assert!(addresses[1].starts_with("http://[fd00::5]:8096"));
    }

    #[test]
    fn bare_and_https_records() {
        let bare = Announcement::read("Salon", ips(&["192.168.1.20"]), 8096, txt(&[])).unwrap();
        assert_eq!(bare.name, "Salon");
        assert_eq!(bare.server_id, None);
        let https =
            Announcement::read("", ips(&["192.168.1.20"]), 443, txt(&[("scheme", "https")]))
                .unwrap();
        assert_eq!(https.name, "LisekMovie");
        assert!(https.addresses[0].is_encrypted());
    }

    #[test]
    fn unusable_records() {
        // Not on this network, no port, unknown scheme, nothing resolved.
        assert!(Announcement::read("x", ips(&["8.8.8.8"]), 8096, txt(&[])).is_none());
        assert!(Announcement::read("x", ips(&["192.168.1.20"]), 0, txt(&[])).is_none());
        let file = txt(&[("scheme", "file")]);
        assert!(Announcement::read("x", ips(&["192.168.1.20"]), 80, file).is_none());
        assert!(Announcement::read("x", ips(&["fe80::1"]), 80, txt(&[])).is_none());
        assert!(Announcement::read("x", [], 80, txt(&[])).is_none());
    }

    #[test]
    fn names_are_one_plain_line() {
        assert_eq!(clean(" Dom\n\u{202e}<b>x</b>\u{7} "), "Dom<b>x</b>");
        assert_eq!(clean(&"ą".repeat(500)).chars().count(), NAME_CHARS);
    }
}
