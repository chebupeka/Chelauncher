//! authlib-injector: the Java agent that sends the game's skin lookups to a server of our choice.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use chelauncher_core::{DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm};
use chelauncher_domain::{DomainError, Result};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use serde::Deserialize;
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
    /// The site is asked once per launcher run; later launches reuse the answer.
    resolved: Arc<tokio::sync::Mutex<Option<PathBuf>>>,
}

impl std::fmt::Debug for AuthlibInjector {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthlibInjector")
            .field("directory", &self.directory)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Deserialize)]
struct Artifact {
    version: String,
    download_url: Url,
    checksums: Checksums,
}

#[derive(Debug, Deserialize)]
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

    /// The agent JAR: the newest release, or the one downloaded earlier when the site is unreachable.
    pub async fn jar(&self, cancellation: CancellationToken) -> Result<PathBuf> {
        let mut resolved = self.resolved.lock().await;
        if let Some(path) = resolved.as_ref()
            && tokio::fs::try_exists(path).await.unwrap_or(false)
        {
            return Ok(path.clone());
        }
        let path = match self.download_latest(&cancellation).await {
            Ok(path) => path,
            Err(error) => self.downloaded().await.ok_or(error)?,
        };
        *resolved = Some(path.clone());
        Ok(path)
    }

    async fn download_latest(&self, cancellation: &CancellationToken) -> Result<PathBuf> {
        let artifact = self.latest(cancellation).await?;
        let target = self.directory.join(artifact.filename()?);
        if !tokio::fs::try_exists(&target).await.unwrap_or(false) {
            self.downloads
                .download(
                    &DownloadRequest {
                        url: artifact.download_url,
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
        }
        Ok(target)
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

    /// The most recently downloaded JAR; only verified downloads ever get a `.jar` name.
    async fn downloaded(&self) -> Option<PathBuf> {
        let mut entries = tokio::fs::read_dir(&self.directory).await.ok()?;
        let mut newest: Option<(std::time::SystemTime, PathBuf)> = None;
        while let Ok(Some(entry)) = entries.next_entry().await {
            let path = entry.path();
            if !is_agent_jar(&path) {
                continue;
            }
            let modified = entry
                .metadata()
                .await
                .and_then(|metadata| metadata.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            if newest.as_ref().is_none_or(|(time, _)| modified > *time) {
                newest = Some((modified, path));
            }
        }
        newest.map(|(_, path)| path)
    }
}

fn is_agent_jar(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.starts_with(PREFIX)
                && Path::new(name)
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
        })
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

    #[test]
    fn recognizes_downloaded_agents_only() {
        assert!(is_agent_jar(Path::new("authlib-injector-1.2.8.jar")));
        assert!(!is_agent_jar(Path::new("authlib-injector-1.2.8.jar.part")));
        assert!(!is_agent_jar(Path::new("other.jar")));
    }
}
