use std::{ffi::OsString, path::Path, time::Duration};

use async_trait::async_trait;
use chelauncher_core::{DownloadManager, DownloadRequest};
use chelauncher_domain::{DomainError, Result};
use futures_util::StreamExt;
use reqwest::{
    Client,
    header::{HeaderMap, HeaderName, HeaderValue},
};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::hash::verify_file;

#[derive(Debug, Clone)]
pub struct HttpDownloadManager {
    client: Client,
    max_attempts: u8,
}

impl HttpDownloadManager {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(10 * 60))
            .redirect(reqwest::redirect::Policy::limited(10))
            .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        Ok(Self {
            client,
            max_attempts: 3,
        })
    }

    async fn download_once(
        &self,
        request: &DownloadRequest,
        part_path: &Path,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let headers = request_headers(request)?;
        let response = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("download cancelled".into())),
            response = self.client.get(request.url.clone()).headers(headers).send() => {
                response.map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?
            }
        };
        let response = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;

        if let (Some(expected), Some(actual)) = (request.expected_size, response.content_length())
            && expected != actual
        {
            return Err(DomainError::IntegrityFailure {
                artifact: request.destination.display().to_string(),
                reason: format!("expected {expected} bytes but server announced {actual}"),
            });
        }

        let mut file = tokio::fs::File::create(part_path)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let mut downloaded = 0_u64;
        let mut stream = response.bytes_stream();
        loop {
            let chunk = tokio::select! {
                () = cancellation.cancelled() => return Err(DomainError::Conflict("download cancelled".into())),
                chunk = stream.next() => chunk,
            };
            let Some(chunk) = chunk else { break };
            let chunk = chunk
                .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
            downloaded = downloaded.saturating_add(chunk.len() as u64);
            if let Some(expected) = request.expected_size
                && downloaded > expected
            {
                return Err(DomainError::IntegrityFailure {
                    artifact: request.destination.display().to_string(),
                    reason: "download exceeded declared size".into(),
                });
            }
            file.write_all(&chunk)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        file.flush()
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;

        if let Some(expected) = request.expected_size
            && downloaded != expected
        {
            return Err(DomainError::IntegrityFailure {
                artifact: request.destination.display().to_string(),
                reason: format!("expected {expected} bytes but received {downloaded}"),
            });
        }
        if let Some(expected) = &request.expected_hash
            && !verify_file(part_path, expected).await?
        {
            return Err(DomainError::IntegrityFailure {
                artifact: request.destination.display().to_string(),
                reason: "cryptographic hash mismatch".into(),
            });
        }
        Ok(())
    }
}

#[async_trait]
impl DownloadManager for HttpDownloadManager {
    async fn download(
        &self,
        request: &DownloadRequest,
        cancellation: CancellationToken,
    ) -> Result<std::path::PathBuf> {
        if request.url.scheme() != "https" {
            return Err(DomainError::InvalidInput {
                field: "download.url",
                reason: "only HTTPS downloads are accepted".into(),
            });
        }
        if request.destination.file_name().is_none() {
            return Err(DomainError::InvalidInput {
                field: "download.destination",
                reason: "destination must name a file".into(),
            });
        }
        if tokio::fs::try_exists(&request.destination)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?
        {
            let valid = match &request.expected_hash {
                Some(expected) => verify_file(&request.destination, expected).await?,
                None => request.expected_size.is_none_or(|size| {
                    std::fs::metadata(&request.destination)
                        .is_ok_and(|metadata| metadata.len() == size)
                }),
            };
            if valid {
                return Ok(request.destination.clone());
            }
        }

        let parent = request
            .destination
            .parent()
            .ok_or_else(|| DomainError::InvalidInput {
                field: "download.destination",
                reason: "destination has no parent directory".into(),
            })?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let part_path = part_path(&request.destination);
        let _ = tokio::fs::remove_file(&part_path).await;

        let mut last_error = String::new();
        for attempt in 1..=self.max_attempts {
            info!(url = %request.url, attempt, "starting download");
            match self.download_once(request, &part_path, &cancellation).await {
                Ok(()) => {
                    if tokio::fs::try_exists(&request.destination)
                        .await
                        .map_err(|error| DomainError::Io(error.to_string()))?
                    {
                        tokio::fs::remove_file(&request.destination)
                            .await
                            .map_err(|error| DomainError::Io(error.to_string()))?;
                    }
                    tokio::fs::rename(&part_path, &request.destination)
                        .await
                        .map_err(|error| DomainError::Io(error.to_string()))?;
                    return Ok(request.destination.clone());
                }
                Err(error) => {
                    last_error = error.to_string();
                    let _ = tokio::fs::remove_file(&part_path).await;
                    if cancellation.is_cancelled() {
                        return Err(error);
                    }
                    warn!(url = %request.url, attempt, error = %last_error, "download attempt failed");
                    if attempt < self.max_attempts {
                        tokio::time::sleep(Duration::from_millis(250 * u64::from(attempt))).await;
                    }
                }
            }
        }
        Err(DomainError::ExternalServiceUnavailable(format!(
            "download failed after {} attempts: {last_error}",
            self.max_attempts
        )))
    }
}

fn part_path(destination: &Path) -> std::path::PathBuf {
    let mut filename = destination
        .file_name()
        .map_or_else(|| OsString::from("download"), OsString::from);
    filename.push(".part");
    destination.with_file_name(filename)
}

fn request_headers(request: &DownloadRequest) -> Result<HeaderMap> {
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let name =
            HeaderName::from_bytes(name.as_bytes()).map_err(|error| DomainError::InvalidInput {
                field: "download.headers",
                reason: error.to_string(),
            })?;
        let value = HeaderValue::from_str(value).map_err(|error| DomainError::InvalidInput {
            field: "download.headers",
            reason: error.to_string(),
        })?;
        headers.insert(name, value);
    }
    Ok(headers)
}
