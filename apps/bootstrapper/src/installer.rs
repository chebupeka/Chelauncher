use std::{
    fs::File,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use reqwest::{Client, StatusCode};
use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::{NamedTempFile, TempDir};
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
    #[error("Не удалось связаться с GitHub. Проверьте подключение к интернету.")]
    Network(#[from] reqwest::Error),
    #[error("GitHub временно ограничил запросы. Попробуйте через несколько минут.")]
    RateLimited,
    #[error("GitHub не предоставил публичный релиз Chelauncher.")]
    ReleaseUnavailable,
    #[error("В релизе отсутствует установщик с контрольной суммой SHA-256.")]
    InvalidRelease,
    #[error("Файл загружен не полностью или повреждён. Попробуйте снова.")]
    InvalidDownload,
    #[error("Не удалось сохранить или открыть файл. Проверьте место на диске и права доступа.")]
    Io(#[from] io::Error),
    #[error("Установка прервана. Можно попробовать ещё раз.")]
    SetupFailed(std::process::ExitStatus),
}

#[derive(Debug, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Progress {
    Checking,
    Download {
        version: String,
        done: u64,
        total: u64,
    },
    Verifying,
    Installing,
    Error {
        message: String,
    },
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
        let mut setups = self.assets.iter().filter(|asset| asset.name == SETUP_NAME);
        let asset = setups
            .next()
            .filter(|asset| (1..=MAX_SETUP_SIZE).contains(&asset.size) && setups.next().is_none())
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

fn check_payload(
    size: u64,
    hash: Sha256,
    expected: u64,
    checksum: &str,
) -> Result<(), InstallError> {
    if size != expected || !hex::encode(hash.finalize()).eq_ignore_ascii_case(checksum) {
        return Err(InstallError::InvalidDownload);
    }
    Ok(())
}

#[derive(Debug)]
pub struct VerifiedInstaller {
    path: PathBuf,
    // Keep the file around until the installer has exited, including on Windows.
    _directory: TempDir,
}

impl VerifiedInstaller {
    pub fn save(self, path: &Path) -> Result<(), InstallError> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut output = NamedTempFile::new_in(parent)?;
        io::copy(&mut File::open(self.path)?, &mut output)?;
        output.as_file().sync_all()?;
        output
            .persist_noclobber(path)
            .map_err(|error| error.error)?;
        Ok(())
    }

    pub async fn install(self) -> Result<(), InstallError> {
        let status = Command::new(&self.path).status().await?;
        if !status.success() {
            return Err(InstallError::SetupFailed(status));
        }
        Ok(())
    }
}

pub async fn download(report: impl Fn(Progress)) -> Result<VerifiedInstaller, InstallError> {
    report(Progress::Checking);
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
    if matches!(
        response.status(),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS
    ) {
        return Err(InstallError::RateLimited);
    }
    let release: Release = response.error_for_status()?.json().await?;
    let (asset, checksum, url) = release.setup()?;

    let temporary_directory = tempfile::tempdir()?;
    let installer = temporary_directory.path().join(SETUP_NAME);
    let mut file = File::create_new(&installer)?;
    let update = |done| {
        report(Progress::Download {
            version: release.tag_name.clone(),
            done,
            total: asset.size,
        });
    };
    update(0);
    let mut response = client.get(url).send().await?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|size| size != asset.size)
    {
        return Err(InstallError::InvalidDownload);
    }
    let mut hasher = Sha256::new();
    let mut downloaded = 0;
    let mut last_update = Instant::now();

    while let Some(chunk) = response.chunk().await? {
        downloaded += chunk.len() as u64;
        if downloaded > asset.size {
            return Err(InstallError::InvalidDownload);
        }
        file.write_all(&chunk)?;
        hasher.update(&chunk);
        if downloaded == asset.size || last_update.elapsed() >= Duration::from_millis(70) {
            update(downloaded);
            last_update = Instant::now();
        }
    }
    report(Progress::Verifying);
    file.sync_all()?;
    drop(file);

    check_payload(downloaded, hasher, asset.size, checksum)?;

    Ok(VerifiedInstaller {
        path: installer,
        _directory: temporary_directory,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // This opt-in release check never starts a process. Both the temporary
    // download and the saved copy disappear when the test returns.
    #[tokio::test]
    #[ignore = "requires a published release and network access to GitHub"]
    async fn verify_public_download_without_installing() {
        use std::{cell::RefCell, io::Read};

        let last = RefCell::new(None);
        let file = download(|progress| {
            if let Progress::Download {
                version,
                done,
                total,
            } = progress
            {
                last.replace(Some((version, done, total)));
            }
        })
        .await
        .unwrap();
        let (version, done, total) = last.into_inner().unwrap();
        assert_eq!(done, total);
        if let Ok(expected) = std::env::var("CHELAUNCHER_EXPECTED_RELEASE") {
            assert_eq!(version, expected);
        }
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("installer payload.bin");
        file.save(&output).unwrap();
        let mut saved = File::open(output).unwrap();
        assert_eq!(saved.metadata().unwrap().len(), total);
        let mut signature = [0; 2];
        saved.read_exact(&mut signature).unwrap();
        assert_eq!(signature, *b"MZ");
        println!("Verified {version}, {done} bytes, no installation");
    }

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

    #[test]
    fn refuses_ambiguous_unstable_and_out_of_range_downloads() {
        let asset = |size| ReleaseAsset {
            name: SETUP_NAME.into(),
            size,
            digest: Some(format!("sha256:{}", "12".repeat(32))),
        };
        for (tag, assets) in [
            ("v1.2.3-beta", vec![asset(100)]),
            ("v1.2.3/other", vec![asset(100)]),
            ("v1.2.3", vec![asset(0)]),
            ("v1.2.3", vec![asset(MAX_SETUP_SIZE + 1)]),
            ("v1.2.3", vec![asset(100), asset(100)]),
        ] {
            let release = Release {
                tag_name: tag.into(),
                assets,
            };
            assert!(matches!(release.setup(), Err(InstallError::InvalidRelease)));
        }
    }

    #[test]
    fn requires_both_size_and_digest_to_match() {
        let checksum = hex::encode(Sha256::digest(b"setup"));
        let correct = Sha256::new().chain_update(b"setup");
        let invalid = Sha256::new().chain_update(b"other");
        assert!(check_payload(5, correct.clone(), 5, &checksum).is_ok());
        assert!(check_payload(5, correct, 6, &checksum).is_err());
        assert!(check_payload(5, invalid, 5, &checksum).is_err());
    }

    #[test]
    fn download_only_does_not_replace_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(SETUP_NAME);
        let fixture = || {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().join(SETUP_NAME);
            std::fs::write(&path, b"test setup").unwrap();
            VerifiedInstaller {
                path,
                _directory: temp,
            }
        };
        fixture().save(&file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"test setup");
        std::fs::write(&file, b"keep").unwrap();
        assert!(fixture().save(&file).is_err());
        assert_eq!(std::fs::read(file).unwrap(), b"keep");
    }
}
