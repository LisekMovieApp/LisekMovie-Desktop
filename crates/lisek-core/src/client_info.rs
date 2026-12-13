//! How this client introduces itself to a server (login body, the
//! `Authorization` header's informational fields and, since server API 1,
//! the `X-Lisek-*` headers on every request).

use serde::{Deserialize, Serialize};

/// Identity of the client application and the device it runs on.
///
/// The server stores it with each session and device (shown in the user's
/// "My devices" and to administrators); none of it is used for
/// authorization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// Application name, e.g. `LisekMovie Desktop`.
    pub client: String,
    /// Human-readable device name, e.g. the host name.
    pub device: String,
    /// Stable random id of this installation (generated once, stored locally).
    pub device_id: String,
    /// Application version.
    pub version: String,
    /// `windows`, `linux` or `macos` (see [`ClientInfo::current_platform`]).
    #[serde(default = "ClientInfo::current_platform")]
    pub platform: String,
    /// `x86`, `x64`, `arm` or `arm64` (see [`ClientInfo::current_arch`]).
    #[serde(default = "ClientInfo::current_arch")]
    pub arch: String,
    /// Operating system version, if known (e.g. `11`, `14.5`).
    #[serde(default)]
    pub os_version: Option<String>,
}

impl ClientInfo {
    /// Builds the identity with this crate's version and the platform and
    /// architecture this binary was built for.
    pub fn new(
        client: impl Into<String>,
        device: impl Into<String>,
        device_id: impl Into<String>,
    ) -> Self {
        Self {
            client: client.into(),
            device: device.into(),
            device_id: device_id.into(),
            version: crate::VERSION.to_owned(),
            platform: Self::current_platform(),
            arch: Self::current_arch(),
            os_version: None,
        }
    }

    /// The server's platform name for the operating system of this build.
    pub fn current_platform() -> String {
        platform_name(std::env::consts::OS).to_owned()
    }

    /// The server's architecture name for this build.
    pub fn current_arch() -> String {
        arch_name(std::env::consts::ARCH).to_owned()
    }

    /// The `X-Lisek-*` request headers (name, value), values reduced to
    /// printable ASCII so they are always valid header values. Empty values
    /// are left out.
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![
            ("x-lisek-client", header_value(&self.client)),
            ("x-lisek-client-version", header_value(&self.version)),
            ("x-lisek-platform", header_value(&self.platform)),
            ("x-lisek-arch", header_value(&self.arch)),
            ("x-lisek-device-id", header_value(&self.device_id)),
        ];
        // A name with letters outside ASCII ("Pokój") is not sent as a header
        // (it would arrive mangled); the login body carries it in full.
        if self.device.is_ascii() {
            out.push(("x-lisek-device-name", header_value(&self.device)));
        }
        if let Some(os) = &self.os_version {
            out.push(("x-lisek-os-version", header_value(os)));
        }
        out.retain(|(_, v)| !v.is_empty());
        out
    }
}

fn platform_name(os: &str) -> &str {
    match os {
        "windows" => "windows",
        "macos" => "macos",
        "linux" | "freebsd" | "openbsd" | "netbsd" => "linux",
        other => other,
    }
}

fn arch_name(arch: &str) -> &str {
    match arch {
        "x86_64" => "x64",
        "x86" => "x86",
        "aarch64" => "arm64",
        "arm" => "arm",
        other => other,
    }
}

/// Printable ASCII only, at most 128 characters, trimmed.
fn header_value(value: &str) -> String {
    let kept: String = value
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(128)
        .collect();
    kept.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_uses_crate_version() {
        let info = ClientInfo::new("LisekMovie Desktop", "host", "id");
        assert_eq!(info.version, crate::VERSION);
        assert_eq!(info.client, "LisekMovie Desktop");
        assert!(["windows", "linux", "macos"].contains(&info.platform.as_str()));
    }

    #[test]
    fn platform_and_arch_names_match_the_server() {
        assert_eq!(platform_name("windows"), "windows");
        assert_eq!(platform_name("macos"), "macos");
        assert_eq!(platform_name("linux"), "linux");
        assert_eq!(arch_name("x86_64"), "x64");
        assert_eq!(arch_name("aarch64"), "arm64");
        assert_eq!(arch_name("x86"), "x86");
    }

    #[test]
    fn headers_are_printable_ascii() {
        let mut info = ClientInfo::new("LisekMovie Desktop", "Biuro\r\nX-Evil: 1", "abc");
        info.os_version = Some("11".into());
        let headers = info.headers();
        let name = headers
            .iter()
            .find(|(k, _)| *k == "x-lisek-device-name")
            .unwrap();
        assert_eq!(name.1, "BiuroX-Evil: 1");
        let polish = ClientInfo::new("LisekMovie Desktop", "Pokój", "abc");
        assert!(
            !polish
                .headers()
                .iter()
                .any(|(k, _)| *k == "x-lisek-device-name")
        );
        assert!(
            headers
                .iter()
                .all(|(_, v)| v.chars().all(|c| c.is_ascii_graphic() || c == ' '))
        );
        assert!(
            headers
                .iter()
                .any(|(k, v)| *k == "x-lisek-os-version" && v == "11")
        );
        let empty = ClientInfo::new("LisekMovie Desktop", "", "");
        assert!(
            !empty
                .headers()
                .iter()
                .any(|(k, _)| *k == "x-lisek-device-id")
        );
    }

    #[test]
    fn old_saved_identity_still_loads() {
        let info: ClientInfo = serde_json::from_str(
            r#"{"client":"LisekMovie Desktop","device":"pc","device_id":"x","version":"0.4.2"}"#,
        )
        .unwrap();
        assert_eq!(info.platform, ClientInfo::current_platform());
    }
}
