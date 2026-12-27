use std::{io::Read, path::Path};

use chelauncher_core::{ExpectedHash, HashAlgorithm};
use chelauncher_domain::{DomainError, Result};
use sha1::Sha1;
use sha2::Sha256;

pub async fn verify_file(path: &Path, expected: &ExpectedHash) -> Result<bool> {
    file_matches(path, expected)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))
}

/// Like [`verify_file`], but keeps the OS error, so a file locked by a scanner can be retried.
pub(crate) async fn file_matches(path: &Path, expected: &ExpectedHash) -> std::io::Result<bool> {
    let actual = read_hash(path, &expected.algorithm).await?;
    Ok(actual.eq_ignore_ascii_case(&expected.value))
}

pub async fn hash_file(path: &Path, algorithm: &HashAlgorithm) -> Result<String> {
    read_hash(path, algorithm)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))
}

async fn read_hash(path: &Path, algorithm: &HashAlgorithm) -> std::io::Result<String> {
    let path = path.to_path_buf();
    let algorithm = algorithm.clone();
    // One dispatch per file. Each tokio::fs read otherwise queues another
    // blocking operation and copies the data through a second buffer.
    tokio::task::spawn_blocking(move || hash_sync(&path, &algorithm))
        .await
        .map_err(std::io::Error::other)?
}

fn hash_sync(path: &Path, algorithm: &HashAlgorithm) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0_u8; 128 * 1024];

    match algorithm {
        HashAlgorithm::Sha1 => {
            let mut hasher = Sha1::default();
            loop {
                let read = file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                sha1::Digest::update(&mut hasher, &buffer[..read]);
            }
            Ok(hex::encode(sha1::Digest::finalize(hasher)))
        }
        HashAlgorithm::Sha256 => {
            let mut hasher = Sha256::default();
            loop {
                let read = file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                sha2::Digest::update(&mut hasher, &buffer[..read]);
            }
            Ok(hex::encode(sha2::Digest::finalize(hasher)))
        }
    }
}
