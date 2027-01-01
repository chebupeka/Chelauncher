//! Only a pinned key may authorize a stable, strictly newer Windows build.
//! Never accept an arbitrary update URL from the network or renderer.
use crate::{
    AppState,
    library_fs::hash_file,
    tuning::{conflict, io, read_bounded, write_atomic},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use chelauncher_core::{DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm};
use chelauncher_domain::Result;
use chelauncher_platform::SharedClient;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{fs, path::Path, time::Duration};
use tokio_util::sync::CancellationToken;

pub(super) const VERSION: &str = env!("CARGO_PKG_VERSION");
pub(super) const ASSET: &str = "Chelauncher-Windows-x64.exe";
const REPOSITORY: &str = match option_env!("CHELAUNCHER_RELEASE_REPOSITORY") {
    Some(v) => v,
    None => "chebupeka/Chelauncher",
};
const PIN: &str = include_str!("../../release-public.hex");
const MAX_JSON: usize = 16 * 1024;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Release {
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
    signature: String,
}
impl Release {
    fn payload(&self) -> String {
        format!(
            "chelauncher-update-v1\n{REPOSITORY}\nwindows-x86_64\n{}\n{}\n{}\n",
            self.version, self.bytes, self.sha256
        )
    }

    fn validate(&self, key: &VerifyingKey) -> Result<bool> {
        let version = Version::parse(&self.version).map_err(conflict)?;
        if !version.build.is_empty()
            || !version.pre.is_empty()
            || !(1024 * 1024..=250 * 1024 * 1024).contains(&self.bytes)
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || !REPOSITORY
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            || REPOSITORY.split('/').count() != 2
        {
            return Err(conflict("Обновление не подходит для этого лаунчера."));
        }
        let bytes = STANDARD.decode(&self.signature).map_err(conflict)?;
        let signature = Signature::from_slice(&bytes).map_err(conflict)?;
        key.verify_strict(self.payload().as_bytes(), &signature)
            .map_err(|_| {
                conflict("Не удалось подтвердить подпись обновления. Установка остановлена.")
            })?;
        Ok(version > Version::parse(VERSION).map_err(conflict)?)
    }

    pub(super) fn verified(data: &[u8]) -> Result<(Self, bool)> {
        let release: Self = serde_json::from_slice(data).map_err(conflict)?;
        let mut bytes = [0; 32];
        hex::decode_to_slice(PIN.trim(), &mut bytes).map_err(conflict)?;
        let key = VerifyingKey::from_bytes(&bytes).map_err(conflict)?;
        let newer = release.validate(&key)?;
        Ok((release, newer))
    }

    pub fn parse(data: &[u8]) -> Result<Option<Self>> {
        let (release, newer) = Self::verified(data)?;
        Ok(newer.then_some(release))
    }

    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&read_bounded(path, MAX_JSON as u64)?)?
            .ok_or_else(|| conflict("Эта версия уже установлена или устарела."))
    }
    pub fn check(&self, path: &Path) -> Result<()> {
        if fs::metadata(path).map_err(io)?.len() != self.bytes || hash_file(path)? != self.sha256 {
            return Err(conflict(
                "Обновление повреждено. Текущая версия не изменена.",
            ));
        }
        Ok(())
    }

    pub async fn download(
        &self,
        state: &AppState,
        dir: &Path,
        cancel: CancellationToken,
    ) -> Result<()> {
        let request = DownloadRequest {
            url: format!(
                "https://github.com/{REPOSITORY}/releases/download/v{}/{ASSET}",
                self.version
            )
            .parse()
            .map_err(conflict)?,
            destination: dir.join("candidate.exe"),
            expected_size: Some(self.bytes),
            expected_hash: Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value: self.sha256.clone(),
            }),
            headers: std::collections::BTreeMap::new(),
            sensitive_header_names: vec![],
        };
        let downloaded = state.server_downloads.download(&request, cancel).await?;
        self.check(&downloaded)?;
        write_atomic(
            &dir.join("candidate.json"),
            &serde_json::to_vec(self).map_err(conflict)?,
        )
    }
}

pub(super) async fn latest() -> Result<Option<Release>> {
    let client = SharedClient::new(|builder| {
        builder
            .https_only(true)
            .timeout(Duration::from_secs(18))
            .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
    })?;
    let mut response = client
        .current()
        .get(format!(
            "https://github.com/{REPOSITORY}/releases/latest/download/Chelauncher-Update.json"
        ))
        .send()
        .await
        .map_err(conflict)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    response.error_for_status_ref().map_err(conflict)?;
    let mut buf = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(conflict)? {
        if buf.len() + chunk.len() > MAX_JSON {
            return Err(conflict("Неверное описание обновления."));
        }
        buf.extend_from_slice(&chunk);
    }
    Release::parse(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    #[test]
    fn verify_metadata_before_any_download() {
        let key = SigningKey::from_bytes(&[3; 32]);
        let mut release = Release {
            version: "999.0.1".into(),
            bytes: 12 * 1024 * 1024,
            sha256: "aa".repeat(32),
            signature: String::new(),
        };
        release.signature = STANDARD.encode(key.sign(release.payload().as_bytes()).to_bytes());
        assert!(release.validate(&key.verifying_key()).unwrap());
        assert!(
            Release::parse(&serde_json::to_vec(&release).unwrap()).is_err(),
            "a test key is never trusted in production"
        );
        release.bytes += 1;
        assert!(release.validate(&key.verifying_key()).is_err());
        release.version = "0.0.1".into();
        release.signature = STANDARD.encode(key.sign(release.payload().as_bytes()).to_bytes());
        assert!(!release.validate(&key.verifying_key()).unwrap());
        release.version = "999.0.1-beta".into();
        assert!(release.validate(&key.verifying_key()).is_err());
    }
}
