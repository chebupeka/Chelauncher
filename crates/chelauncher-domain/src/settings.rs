use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{DomainError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JavaPreference {
    Auto,
    Custom { executable: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub instances_directory: PathBuf,
    pub memory_mib: u32,
    pub java: JavaPreference,
    pub concurrent_downloads: u8,
    pub check_updates_on_startup: bool,
}

impl GlobalSettings {
    pub fn validate(&self, physical_memory_mib: Option<u64>) -> Result<()> {
        if self.memory_mib < 1024 {
            return Err(DomainError::InvalidInput {
                field: "memoryMib",
                reason: "must be at least 1024 MiB".into(),
            });
        }
        if let Some(total) = physical_memory_mib
            && u64::from(self.memory_mib) > total.saturating_sub(1024)
        {
            return Err(DomainError::InvalidInput {
                field: "memoryMib",
                reason: "must leave at least 1024 MiB for the operating system".into(),
            });
        }
        if !(1..=16).contains(&self.concurrent_downloads) {
            return Err(DomainError::InvalidInput {
                field: "concurrentDownloads",
                reason: "must be between 1 and 16".into(),
            });
        }
        Ok(())
    }
}
