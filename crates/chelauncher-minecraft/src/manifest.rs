use std::{path::PathBuf, time::Duration};

use async_trait::async_trait;
use chelauncher_core::MinecraftMetadataProvider;
use chelauncher_domain::{
    DomainError, Result,
    version::{MinecraftReleaseType, MinecraftVersionCatalog, MinecraftVersionSummary},
};
use chrono::{DateTime, Utc};
use reqwest::Client;
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use tracing::warn;
use url::Url;

const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct OfficialMinecraftMetadataProvider {
    client: Client,
    cache_file: PathBuf,
    cache_ttl: Duration,
}

impl OfficialMinecraftMetadataProvider {
    pub fn new(cache_file: PathBuf) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        Ok(Self {
            client,
            cache_file,
            cache_ttl: Duration::from_secs(60 * 60),
        })
    }

    async fn read_cache(&self) -> Result<Option<MinecraftVersionCatalog>> {
        if !tokio::fs::try_exists(&self.cache_file)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?
        {
            return Ok(None);
        }
        let bytes = tokio::fs::read(&self.cache_file)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let catalog =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: self.cache_file.display().to_string(),
                reason: error.to_string(),
            })?;
        Ok(Some(catalog))
    }

    async fn write_cache(&self, catalog: &MinecraftVersionCatalog) -> Result<()> {
        let parent = self.cache_file.parent().ok_or_else(|| {
            DomainError::Internal("Minecraft metadata cache path has no parent".into())
        })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let part = self.cache_file.with_extension("json.part");
        let json = serde_json::to_vec(catalog)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        tokio::fs::write(&part, json)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        if tokio::fs::try_exists(&self.cache_file)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?
        {
            tokio::fs::remove_file(&self.cache_file)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        tokio::fs::rename(part, &self.cache_file)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        Ok(())
    }

    async fn fetch(&self, cancellation: &CancellationToken) -> Result<MinecraftVersionCatalog> {
        let response = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("metadata request cancelled".into())),
            response = self.client.get(VERSION_MANIFEST_URL).send() => {
                response.map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?
            }
        };
        let response = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        if response
            .content_length()
            .is_some_and(|length| length > MAX_MANIFEST_BYTES as u64)
        {
            return Err(DomainError::IntegrityFailure {
                artifact: "Minecraft version manifest".into(),
                reason: "response is larger than the configured safety limit".into(),
            });
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        if bytes.len() > MAX_MANIFEST_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: "Minecraft version manifest".into(),
                reason: "response is larger than the configured safety limit".into(),
            });
        }
        let raw: RawVersionManifest =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: "Minecraft version manifest".into(),
                reason: error.to_string(),
            })?;
        raw.normalize(Utc::now())
    }
}

#[async_trait]
impl MinecraftMetadataProvider for OfficialMinecraftMetadataProvider {
    async fn version_catalog(
        &self,
        allow_stale_cache: bool,
        cancellation: CancellationToken,
    ) -> Result<MinecraftVersionCatalog> {
        let cache = self.read_cache().await;
        let cached = match cache {
            Ok(cached) => cached,
            Err(error) => {
                warn!(error = %error, "ignoring invalid Minecraft metadata cache");
                None
            }
        };
        if let Some(catalog) = &cached {
            let age = Utc::now()
                .signed_duration_since(catalog.fetched_at)
                .to_std()
                .unwrap_or_default();
            if age <= self.cache_ttl {
                return Ok(catalog.clone());
            }
        }

        match self.fetch(&cancellation).await {
            Ok(catalog) => {
                self.write_cache(&catalog).await?;
                Ok(catalog)
            }
            Err(error) if allow_stale_cache && cached.is_some() => {
                warn!(error = %error, "using stale Minecraft metadata cache");
                let mut catalog = cached.expect("checked as present");
                catalog.stale = true;
                Ok(catalog)
            }
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug, Deserialize)]
struct RawVersionManifest {
    latest: RawLatest,
    versions: Vec<RawVersion>,
}

impl RawVersionManifest {
    fn normalize(self, fetched_at: DateTime<Utc>) -> Result<MinecraftVersionCatalog> {
        if self.versions.is_empty() {
            return Err(DomainError::IntegrityFailure {
                artifact: "Minecraft version manifest".into(),
                reason: "version list is empty".into(),
            });
        }
        let versions = self
            .versions
            .into_iter()
            .map(RawVersion::normalize)
            .collect::<Result<Vec<_>>>()?;
        Ok(MinecraftVersionCatalog {
            latest_release: self.latest.release,
            latest_snapshot: self.latest.snapshot,
            versions,
            fetched_at,
            stale: false,
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawLatest {
    release: String,
    snapshot: String,
}

#[derive(Debug, Deserialize)]
struct RawVersion {
    id: String,
    #[serde(rename = "type")]
    release_type: MinecraftReleaseType,
    url: Url,
    #[serde(default)]
    sha1: Option<String>,
    time: DateTime<Utc>,
    #[serde(rename = "releaseTime")]
    release_time: DateTime<Utc>,
    #[serde(rename = "complianceLevel")]
    compliance_level: Option<u8>,
}

impl RawVersion {
    fn normalize(self) -> Result<MinecraftVersionSummary> {
        if self.url.scheme() != "https" {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("Minecraft version {}", self.id),
                reason: "metadata URL is not HTTPS".into(),
            });
        }
        Ok(MinecraftVersionSummary {
            id: self.id,
            release_type: self.release_type,
            metadata_url: self.url,
            metadata_sha1: self.sha1,
            updated_at: self.time,
            released_at: self.release_time,
            compliance_level: self.compliance_level,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_manifest_shape() {
        let raw: RawVersionManifest = serde_json::from_str(
            r#"{
              "latest":{"release":"1.21.1","snapshot":"24w33a"},
              "versions":[{
                "id":"1.21.1","type":"release","url":"https://example.test/1.21.1.json",
                "sha1":"abc","time":"2024-08-08T12:00:00Z",
                "releaseTime":"2024-08-08T12:00:00Z","complianceLevel":1
              }]
            }"#,
        )
        .unwrap();
        let catalog = raw.normalize(Utc::now()).unwrap();
        assert_eq!(catalog.latest_release, "1.21.1");
        assert_eq!(
            catalog.versions[0].release_type,
            MinecraftReleaseType::Release
        );
    }
}
