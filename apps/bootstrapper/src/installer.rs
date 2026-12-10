use std::{
    fs::File,
    io::{self, Write},
    time::Duration,
};

use reqwest::{Client, StatusCode};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use thiserror::Error;
use tokio::process::Command;
use url::Url;

const REPOSITORY: &str = match option_env!("CHELAUNCHER_RELEASE_REPOSITORY") {
    Some(repository) => repository,
    None => "chebupeka/Chelauncher",
};
const SETUP_NAME: &str = "Chelauncher-Setup.exe";
const MAX_SETUP_SIZE: u64 = 512 * 1024 * 1024;

#[derive(Debug, Error)]
pub enum InstallError {
    #[error("Проверьте подключение к интернету и попробуйте снова. ({0})")]
    Network(#[from] reqwest::Error),
    #[error("GitHub не предоставил публичный релиз Chelauncher.")]
    ReleaseUnavailable,
    #[error("В релизе отсутствует установщик с контрольной суммой SHA-256.")]
    InvalidRelease,
    #[error("Файл загружен не полностью или повреждён. Попробуйте снова.")]
    InvalidDownload,
    #[error("При работе с установщиком возникла ошибка. ({0})")]
    Io(#[from] io::Error),
    #[error("Установка прервана. ({0})")]
    SetupFailed(std::process::ExitStatus),
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    size: u64,
    digest: Option<String>,
}

impl Release {
    fn setup(&self) -> Result<(&ReleaseAsset, &str, Url), InstallError> {
        let version = self
            .tag_name
            .strip_prefix('v')
            .and_then(|tag| Version::parse(tag).ok())
            .filter(|version| version.pre.is_empty())
            .ok_or(InstallError::InvalidRelease)?;
        let asset = self
            .assets
            .iter()
            .find(|asset| asset.name == SETUP_NAME && (1..=MAX_SETUP_SIZE).contains(&asset.size))
            .ok_or(InstallError::InvalidRelease)?;
        let checksum = asset
            .digest
            .as_deref()
            .and_then(|value| value.strip_prefix("sha256:"))
            .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or(InstallError::InvalidRelease)?;
        let url = Url::parse(&format!(
            "https://github.com/{REPOSITORY}/releases/download/v{version}/{SETUP_NAME}"
        ))
        .map_err(|_| InstallError::InvalidRelease)?;
        Ok((asset, checksum, url))
    }
}

pub fn releases_url() -> String {
    format!("https://github.com/{REPOSITORY}/releases/latest")
}

pub async fn run() -> Result<(), InstallError> {
    let client = Client::builder()
        .https_only(true)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(30 * 60))
        .user_agent(concat!(
            "Chelauncher-Downloader/",
            env!("CARGO_PKG_VERSION")
        ))
        .build()?;

    println!("Проверяю последнюю версию на GitHub…");
    let response = client
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    if response.status() == StatusCode::NOT_FOUND {
        return Err(InstallError::ReleaseUnavailable);
    }
    let release: Release = response.error_for_status()?.json().await?;
    let (asset, checksum, url) = release.setup()?;

    let temporary_directory = tempfile::tempdir()?;
    let installer = temporary_directory.path().join(SETUP_NAME);
    let mut file = File::create_new(&installer)?;
    let mut response = client.get(url).send().await?.error_for_status()?;
    let mut hasher = Sha256::new();
    let mut downloaded = 0;
    let mut percentage = 0;

    print!("\rЗагрузка {} — 0%", release.tag_name);
    io::stdout().flush()?;
    while let Some(chunk) = response.chunk().await? {
        downloaded += chunk.len() as u64;
        if downloaded > asset.size {
            return Err(InstallError::InvalidDownload);
        }
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        let progress = downloaded * 100 / asset.size;
        if progress != percentage {
            percentage = progress;
            print!("\rЗагрузка {} — {percentage}%", release.tag_name);
            io::stdout().flush()?;
        }
    }
    drop(file);

    if downloaded != asset.size || !hex::encode(hasher.finalize()).eq_ignore_ascii_case(checksum) {
        return Err(InstallError::InvalidDownload);
    }

    println!("\nОткрываю установщик Chelauncher…");
    let status = Command::new(installer).status().await?;
    if !status.success() {
        return Err(InstallError::SetupFailed(status));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_a_valid_digest_and_uses_the_versioned_setup_url() {
        let mut release = Release {
            tag_name: "v1.2.3".into(),
            assets: vec![ReleaseAsset {
                name: SETUP_NAME.into(),
                size: 128,
                digest: Some(format!("sha256:{}", "ab".repeat(32))),
            }],
        };
        let (_, digest, url) = release.setup().unwrap();
        assert_eq!(digest, "ab".repeat(32));
        assert_eq!(url.host_str(), Some("github.com"));
        assert!(
            url.path()
                .ends_with("/releases/download/v1.2.3/Chelauncher-Setup.exe")
        );

        release.assets[0].digest = Some("sha256:invalid".into());
        assert!(matches!(release.setup(), Err(InstallError::InvalidRelease)));
    }
}
