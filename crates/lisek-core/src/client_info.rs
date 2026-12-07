//! How this client introduces itself to a server (login body and the
//! `Authorization` header's informational fields).

use serde::{Deserialize, Serialize};

/// Identity of the client application and the device it runs on.
///
/// The server stores `client`, `device` and `device_id` with each session
/// (shown to administrators); none of it is used for authorization.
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
}

impl ClientInfo {
    /// Builds the identity with this crate's version.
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_uses_crate_version() {
        let info = ClientInfo::new("LisekMovie Desktop", "host", "id");
        assert_eq!(info.version, crate::VERSION);
        assert_eq!(info.client, "LisekMovie Desktop");
    }
}
