use std::time::Duration;

use async_trait::async_trait;
use chelauncher_core::MinecraftMetadataProvider;
use chelauncher_domain::{
    DomainError, Result,
    version::{MinecraftReleaseType, MinecraftVersionCatalog, MinecraftVersionSummary},
};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::metadata_cache::MetadataCache;

const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const MAX_MANIFEST_BYTES: usize = 8 * 1024 * 1024;
const CACHE_KEY: &str = "version_manifest_v2";

#[derive(Debug, Clone)]
pub struct OfficialMinecraftMetadataProvider {
    client: SharedClient,
    cache: MetadataCache,
}

impl OfficialMinecraftMetadataProvider {
    pub fn new(cache: MetadataCache) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(45))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self { client, cache })
    }

    async fn fetch(&self, cancellation: &CancellationToken) -> Result<MinecraftVersionCatalog> {
        let response = send_with_retry(
            self.client.current().get(VERSION_MANIFEST_URL),
            cancellation,
        )
        .await
        .map_err(|error| match error {
            SendError::Cancelled => DomainError::Conflict("metadata request cancelled".into()),
            SendError::Failed(error) => DomainError::ExternalServiceUnavailable(error.to_string()),
        })?;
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
        if !allow_stale_cache {
            return self.fetch(&cancellation).await;
        }
        let this = self.clone();
        self.cache
            .get(
                CACHE_KEY,
                move || async move { this.fetch(&cancellation).await },
            )
            .await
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
