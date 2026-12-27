use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{DomainError, Result};

pub const INSTANCE_MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LoaderType {
    Vanilla,
    Fabric,
    Forge,
    NeoForge,
    Quilt,
}

impl LoaderType {
    /// Quilt runs Fabric mods, so its instances accept files published for Fabric.
    pub fn accepts(self, file_loader: LoaderType) -> bool {
        self == file_loader || (self == LoaderType::Quilt && file_loader == LoaderType::Fabric)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderSpec {
    pub loader_type: LoaderType,
    pub version: Option<String>,
}

impl LoaderSpec {
    pub fn vanilla() -> Self {
        Self {
            loader_type: LoaderType::Vanilla,
            version: None,
        }
    }

    pub fn validate(&self) -> Result<()> {
        match (self.loader_type, self.version.as_deref()) {
            (LoaderType::Vanilla, None) => Ok(()),
            (LoaderType::Vanilla, Some(_)) => Err(DomainError::InvalidInput {
                field: "loader.version",
                reason: "Vanilla must not have a loader version".into(),
            }),
            (_, Some(version)) if !version.trim().is_empty() => Ok(()),
            _ => Err(DomainError::InvalidInput {
                field: "loader.version",
                reason: "a mod loader requires a non-empty version".into(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstanceOrigin {
    Local,
    CurseForge { project_id: u64, file_id: u64 },
    Imported { format: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstanceState {
    Ready,
    Installing,
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModSource {
    CurseForge,
    Manual,
    Imported,
    Modrinth,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub id: Uuid,
    pub project_id: Option<u64>,
    pub file_id: Option<u64>,
    pub display_name: String,
    pub filename: String,
    pub version: Option<String>,
    pub source: ModSource,
    pub required_dependencies: Vec<Uuid>,
    pub manually_installed: bool,
    pub enabled: bool,
    pub sha256: Option<String>,
    /// Modrinth identifiers are text, so they live beside the numeric `CurseForge` ones.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modrinth_project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modrinth_version_id: Option<String>,
    /// Project title, used to recognize the same mod published on another site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
}

impl InstalledMod {
    /// Provider-qualified project key, such as `curseforge:394468` or `modrinth:AANobbMI`.
    pub fn project_key(&self) -> Option<String> {
        match (&self.modrinth_project_id, self.project_id) {
            (Some(id), _) => Some(format!("modrinth:{id}")),
            (None, Some(id)) => Some(format!("curseforge:{id}")),
            (None, None) => None,
        }
    }
}

/// Lowercase letters and digits only, so "Fabric API" and "fabric-api" compare equal.
pub fn normalized_project_name(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceChangeSet {
    pub added_mods: Vec<Uuid>,
    pub removed_source_file_ids: Vec<u64>,
    pub disabled_mods: Vec<Uuid>,
    pub override_hashes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceOverrides {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pinned_mods: Vec<Uuid>,
    pub memory_mib: Option<u32>,
    pub java_executable: Option<String>,
    pub extra_jvm_args: Vec<String>,
    pub extra_game_args: Vec<String>,
    /// FPS boost: launch with garbage collector settings tuned for smooth frames.
    #[serde(default)]
    pub performance_flags: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceManifest {
    pub manifest_version: u32,
    pub id: Uuid,
    pub display_name: String,
    pub directory_name: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub minecraft_version: String,
    pub loader: LoaderSpec,
    pub origin: InstanceOrigin,
    pub icon: Option<String>,
    pub state: InstanceState,
    pub managed_mods: Vec<InstalledMod>,
    pub changes: InstanceChangeSet,
    pub overrides: InstanceOverrides,
}

impl InstanceManifest {
    pub fn validate(&self) -> Result<()> {
        if self.manifest_version != INSTANCE_MANIFEST_VERSION {
            return Err(DomainError::InvalidInput {
                field: "manifestVersion",
                reason: format!(
                    "unsupported version {}; expected {INSTANCE_MANIFEST_VERSION}",
                    self.manifest_version
                ),
            });
        }
        if self.display_name.trim().is_empty() {
            return Err(DomainError::InvalidInput {
                field: "displayName",
                reason: "must not be empty".into(),
            });
        }
        if !is_safe_directory_name(&self.directory_name) {
            return Err(DomainError::InvalidInput {
                field: "directoryName",
                reason: "must be one safe path segment".into(),
            });
        }
        if self.minecraft_version.trim().is_empty() {
            return Err(DomainError::InvalidInput {
                field: "minecraftVersion",
                reason: "must not be empty".into(),
            });
        }
        self.loader.validate()
    }
}

fn is_safe_directory_name(value: &str) -> bool {
    let stem = value.split('.').next().unwrap_or_default();
    let reserved = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
        "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    !value.is_empty()
        && value != "."
        && value != ".."
        && !reserved.iter().any(|name| stem.eq_ignore_ascii_case(name))
        && !value.ends_with([' ', '.'])
        && !value.chars().any(|character| {
            matches!(
                character,
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_rejects_loader_version() {
        let loader = LoaderSpec {
            loader_type: LoaderType::Vanilla,
            version: Some("1".into()),
        };
        assert!(loader.validate().is_err());
    }

    #[test]
    fn directory_name_rejects_traversal() {
        assert!(!is_safe_directory_name("../pack"));
        assert!(!is_safe_directory_name("pack\\nested"));
        assert!(!is_safe_directory_name("CON"));
        assert!(!is_safe_directory_name("nul.txt"));
        assert!(is_safe_directory_name("BetterMC-1.20.1"));
    }
}
