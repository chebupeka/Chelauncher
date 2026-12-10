use std::{
    fs, io,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use chelauncher_core::ArchiveExtractor;
use chelauncher_domain::{DomainError, Result};
use tokio_util::sync::CancellationToken;
use zip::ZipArchive;

use crate::safe_path::checked_join;

const MAX_ENTRIES: usize = 100_000;
const MAX_EXTRACTED_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy)]
pub struct SafeZipExtractor;

#[async_trait]
impl ArchiveExtractor for SafeZipExtractor {
    async fn extract_zip(
        &self,
        archive: &Path,
        destination: &Path,
        excluded_prefixes: &[String],
        cancellation: CancellationToken,
    ) -> Result<()> {
        let archive = archive.to_path_buf();
        let destination = destination.to_path_buf();
        let excluded = excluded_prefixes.to_vec();
        tokio::task::spawn_blocking(move || {
            extract_sync(&archive, &destination, &excluded, &cancellation)
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }
}

fn extract_sync(
    archive_path: &Path,
    destination: &Path,
    excluded_prefixes: &[String],
    cancellation: &CancellationToken,
) -> Result<()> {
    let file = fs::File::open(archive_path).map_err(io_error)?;
    let mut archive = ZipArchive::new(file).map_err(zip_error)?;
    if archive.len() > MAX_ENTRIES {
        return Err(DomainError::IntegrityFailure {
            artifact: archive_path.display().to_string(),
            reason: "archive contains too many entries".into(),
        });
    }
    fs::create_dir_all(destination).map_err(io_error)?;
    let mut extracted_bytes = 0_u64;

    for index in 0..archive.len() {
        if cancellation.is_cancelled() {
            return Err(DomainError::Conflict("archive extraction cancelled".into()));
        }
        let mut entry = archive.by_index(index).map_err(zip_error)?;
        let normalized_name = entry.name().replace('\\', "/");
        if excluded_prefixes
            .iter()
            .any(|prefix| normalized_name.starts_with(prefix))
        {
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170_000 == 0o120_000)
        {
            return Err(DomainError::IntegrityFailure {
                artifact: archive_path.display().to_string(),
                reason: format!("symbolic link entry is forbidden: {normalized_name}"),
            });
        }
        extracted_bytes = extracted_bytes.saturating_add(entry.size());
        if extracted_bytes > MAX_EXTRACTED_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: archive_path.display().to_string(),
                reason: "archive exceeds extracted-size safety limit".into(),
            });
        }
        let target = checked_join(destination, Path::new(&normalized_name))?;
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(io_error)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        let part = part_path(&target);
        let mut output = fs::File::create(&part).map_err(io_error)?;
        io::copy(&mut entry, &mut output).map_err(io_error)?;
        output.sync_all().map_err(io_error)?;
        if target.exists() {
            fs::remove_file(&target).map_err(io_error)?;
        }
        fs::rename(part, target).map_err(io_error)?;
    }
    Ok(())
}

fn part_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    path.with_file_name(name)
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[allow(clippy::needless_pass_by_value)]
fn zip_error(error: zip::result::ZipError) -> DomainError {
    DomainError::IntegrityFailure {
        artifact: "ZIP archive".into(),
        reason: error.to_string(),
    }
}
