//! authlib-injector: the Java agent that sends the game's skin lookups to a server of our choice.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

use chelauncher_core::{DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm};
use chelauncher_domain::{DomainError, Result};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use url::Url;

const LATEST: &str = "https://authlib-injector.yushi.moe/artifact/latest.json";
const HOST: &str = "authlib-injector.yushi.moe";
const PREFIX: &str = "authlib-injector-";

#[derive(Clone)]
pub struct AuthlibInjector {
    directory: PathBuf,
    downloads: Arc<dyn DownloadManager>,
    client: SharedClient,
    resolved: Arc<tokio::sync::Mutex<Option<Artifact>>>,
}

impl std::fmt::Debug for AuthlibInjector {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthlibInjector")
            .field("directory", &self.directory)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Artifact {
    version: String,
    download_url: Url,
    checksums: Checksums,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct Checksums {
    sha256: String,
}

impl Artifact {
    fn filename(&self) -> Result<String> {
        let invalid = |reason: &str| DomainError::IntegrityFailure {
            artifact: "authlib-injector".into(),
            reason: reason.into(),
        };
        if self.version.is_empty()
            || !self.version.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-')
            })
        {
            return Err(invalid("unexpected version name"));
        }
        if self.download_url.scheme() != "https" || self.download_url.host_str() != Some(HOST) {
            return Err(invalid("download must come from the official HTTPS site"));
        }
        if self.checksums.sha256.len() != 64
            || !self
                .checksums
                .sha256
                .chars()
                .all(|character| character.is_ascii_hexdigit())
        {
            return Err(invalid("missing SHA-256 checksum"));
        }
        Ok(format!("{PREFIX}{}.jar", self.version))
    }
}

impl AuthlibInjector {
    pub fn new(directory: PathBuf, downloads: Arc<dyn DownloadManager>) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(30))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            directory,
            downloads,
            client,
            resolved: Arc::new(tokio::sync::Mutex::new(None)),
        })
    }

    /// An installed, verified skin agent can be used immediately. Check for an
    /// update once per launcher session without making game startup wait for it.
    pub async fn jar(&self, cancellation: CancellationToken) -> Result<PathBuf> {
        let mut resolved = self.resolved.lock().await;
        if let Some(artifact) = resolved.as_ref()
            && let Some(path) = self.verified(artifact).await
        {
            return Ok(path);
        }
        if let Some((artifact, path)) = self.downloaded().await {
            *resolved = Some(artifact);
            let agent = self.clone();
            tokio::spawn(async move {
                if let Ok((updated, _)) = agent.download_latest(&cancellation).await {
                    *agent.resolved.lock().await = Some(updated);
                }
            });
            return Ok(path);
        }
        let (artifact, path) = self.download_latest(&cancellation).await?;
        *resolved = Some(artifact);
        Ok(path)
    }

    async fn download_latest(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<(Artifact, PathBuf)> {
        let artifact = self.latest(cancellation).await?;
        let target = self.directory.join(artifact.filename()?);
        self.downloads
            .download(
                &DownloadRequest {
                    url: artifact.download_url.clone(),
                    destination: target.clone(),
                    expected_size: None,
                    expected_hash: Some(ExpectedHash {
                        algorithm: HashAlgorithm::Sha256,
                        value: artifact.checksums.sha256.to_ascii_lowercase(),
                    }),
                    headers: BTreeMap::new(),
                    sensitive_header_names: Vec::new(),
                },
                cancellation.clone(),
            )
            .await?;
        if let Ok(json) = serde_json::to_vec(&artifact) {
            let partial = self
                .directory
                .join(format!("{}.part", uuid::Uuid::new_v4()));
            if tokio::fs::write(&partial, json).await.is_ok() {
                let _ = tokio::fs::rename(&partial, self.directory.join("verified.json")).await;
            }
            let _ = tokio::fs::remove_file(partial).await;
        }
        Ok((artifact, target))
    }

    async fn latest(&self, cancellation: &CancellationToken) -> Result<Artifact> {
        let response = send_with_retry(self.client.current().get(LATEST), cancellation)
            .await
            .map_err(|error| match error {
                SendError::Cancelled => {
                    DomainError::Conflict("authlib-injector download cancelled".into())
                }
                SendError::Failed(error) => {
                    DomainError::ExternalServiceUnavailable(error.to_string())
                }
            })?;
        let bytes = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?
            .bytes()
            .await
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        if bytes.len() > 64 * 1024 {
            return Err(DomainError::IntegrityFailure {
                artifact: "authlib-injector metadata".into(),
                reason: "response exceeds the safety limit".into(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: "authlib-injector metadata".into(),
            reason: error.to_string(),
        })
    }

    async fn verified(&self, artifact: &Artifact) -> Option<PathBuf> {
        let path = self.directory.join(artifact.filename().ok()?);
        let expected = ExpectedHash {
            algorithm: HashAlgorithm::Sha256,
            value: artifact.checksums.sha256.clone(),
        };
        chelauncher_platform::hash::verify_file(&path, &expected)
            .await
            .ok()?
            .then_some(path)
    }

    async fn downloaded(&self) -> Option<(Artifact, PathBuf)> {
        let receipt = self.directory.join("verified.json");
        if tokio::fs::metadata(&receipt)
            .await
            .is_ok_and(|m| m.len() <= 65536)
            && let Ok(raw) = tokio::fs::read(receipt).await
            && let Ok(artifact) = serde_json::from_slice::<Artifact>(&raw)
            && let Some(path) = self.verified(&artifact).await
        {
            return Some((artifact, path));
        }
        // Existing installations predate the sidecar. Recognize the official
        // release by its published digest, never just by a matching filename.
        let known = Artifact {
            version: "1.2.8".into(),
            download_url: Url::parse(
                "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar",
            )
            .ok()?,
            checksums: Checksums {
                sha256: "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10".into(),
            },
        };
        let path = self.verified(&known).await?;
        Some((known, path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(version: &str, url: &str, sha256: &str) -> Artifact {
        Artifact {
            version: version.into(),
            download_url: Url::parse(url).unwrap(),
            checksums: Checksums {
                sha256: sha256.into(),
            },
        }
    }

    #[test]
    fn accepts_only_official_checksummed_releases() {
        let sha = "9c7f4343e6c82034958ffb48c14a2cb0c85928be7283103ce17da00c6d5a7b10";
        let official = "https://authlib-injector.yushi.moe/artifact/56/authlib-injector-1.2.8.jar";
        assert_eq!(
            artifact("1.2.8", official, sha).filename().unwrap(),
            "authlib-injector-1.2.8.jar"
        );
        assert!(
            artifact("1.2.8", "https://example.com/a.jar", sha)
                .filename()
                .is_err()
        );
        assert!(
            artifact("1.2.8", "http://authlib-injector.yushi.moe/a.jar", sha)
                .filename()
                .is_err()
        );
        assert!(artifact("../1.2.8", official, sha).filename().is_err());
        assert!(artifact("1.2.8", official, "abc").filename().is_err());
    }

    #[tokio::test]
    async fn cached_agent_must_still_match_its_receipt() {
        let temp = tempfile::tempdir().unwrap();
        let agent = AuthlibInjector::new(
            temp.path().to_owned(),
            Arc::new(chelauncher_platform::HttpDownloadManager::new().unwrap()),
        )
        .unwrap();
        let expected = artifact(
            "latest",
            "https://authlib-injector.yushi.moe/file",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        );
        let jar = temp.path().join(expected.filename().unwrap());
        std::fs::write(&jar, b"abc").unwrap();
        assert!(agent.downloaded().await.is_none());
        std::fs::write(
            temp.path().join("verified.json"),
            serde_json::to_vec(&expected).unwrap(),
        )
        .unwrap();
        assert_eq!(agent.downloaded().await.unwrap().1, jar);
        std::fs::write(jar, b"bad").unwrap();
        assert!(agent.downloaded().await.is_none());
    }
}
