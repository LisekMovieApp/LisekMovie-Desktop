//! Per-installation data that is not a user setting.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::StorageError;
use crate::servers::write_atomic;

/// Random id of this installation, sent to servers as `device_id` so an
/// administrator can tell sessions apart. Contains nothing about the machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installation {
    /// UUID v4, generated on first start.
    pub device_id: String,
}

impl Installation {
    /// Loads `installation.json`, creating it on first start.
    pub fn load_or_create(config_dir: &Path) -> Result<Self, StorageError> {
        let path = config_dir.join("installation.json");
        if let Ok(bytes) = std::fs::read(&path)
            && let Ok(found) = serde_json::from_slice::<Installation>(&bytes)
            && !found.device_id.is_empty()
        {
            return Ok(found);
        }
        let created = Installation {
            device_id: uuid::Uuid::new_v4().to_string(),
        };
        let json =
            serde_json::to_vec_pretty(&created).map_err(|e| StorageError::Format(e.to_string()))?;
        write_atomic(&path, &json)?;
        Ok(created)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_id_is_stable() {
        let dir = std::env::temp_dir().join(format!("lisek-inst-{}", uuid::Uuid::new_v4()));
        let a = Installation::load_or_create(&dir).unwrap();
        let b = Installation::load_or_create(&dir).unwrap();
        assert_eq!(a, b);
        std::fs::remove_dir_all(dir).ok();
    }
}
