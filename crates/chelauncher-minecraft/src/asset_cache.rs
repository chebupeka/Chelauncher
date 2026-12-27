//! Short-lived verification receipts for content-addressed asset objects only.
//! A receipt is never consulted for an index, a jar, logging config or native code.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use chelauncher_core::DownloadRequest;
use chelauncher_domain::{DomainError, Result};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_RECEIPT_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    bytes: u64,
    modified: SystemTime,
    created: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    fn read(path: &Path) -> Option<Self> {
        Self::from_metadata(&fs::symlink_metadata(path).ok()?)
    }

    fn from_metadata(meta: &fs::Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        if !meta.is_file() {
            return None;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                // reparse point
                return None;
            }
        }
        Some(Self {
            bytes: meta.len(),
            modified: meta.modified().ok()?,
            #[cfg(unix)]
            created: meta.created().unwrap_or(SystemTime::UNIX_EPOCH),
            #[cfg(not(unix))]
            created: meta.created().ok()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
        })
    }
}

// On Windows a directory listing already contains size, timestamps and
// attributes. Use one enumeration per shard instead of opening each object.
// For small batches (especially repairs), direct lookups cost less.
fn read_stamps<'a>(
    paths: impl ExactSizeIterator<Item = &'a Path>,
    cancellation: Option<&CancellationToken>,
) -> Vec<Option<Stamp>> {
    let cancelled = || cancellation.is_some_and(CancellationToken::is_cancelled);
    #[cfg(windows)]
    if paths.len() >= 512 {
        use std::collections::HashSet;
        let mut result = vec![None; paths.len()];
        let mut directories = HashSet::new();
        let mut wanted = HashMap::with_capacity(paths.len());
        for (i, path) in paths.enumerate() {
            if let Some(parent) = path.parent() {
                directories.insert(parent);
                wanted.insert(path, i);
            }
        }
        for directory in directories {
            if cancelled() {
                break;
            }
            let Ok(entries) = fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                if cancelled() {
                    break;
                }
                if let Some(&index) = wanted.get(entry.path().as_path()) {
                    result[index] = entry
                        .metadata()
                        .ok()
                        .as_ref()
                        .and_then(Stamp::from_metadata);
                }
            }
        }
        return result;
    }
    paths
        .map(|path| if cancelled() { None } else { Stamp::read(path) })
        .collect()
}

#[derive(Debug, Serialize, Deserialize)]
struct Receipt {
    // Partial updates must not keep extending the maximum age of unchanged entries.
    checked: SystemTime,
    objects: HashMap<String, Stamp>,
}

impl Receipt {
    fn load(path: &Path) -> Option<Self> {
        let metadata = fs::symlink_metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_RECEIPT_BYTES {
            return None;
        }
        let receipt: Self = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (receipt.checked.elapsed().ok()? < MAX_AGE).then_some(receipt)
    }

    fn save(&self, path: &Path) -> Option<()> {
        let data = serde_json::to_vec(self).ok()?;
        if data.len() as u64 > MAX_RECEIPT_BYTES {
            return None;
        }
        fs::create_dir_all(path.parent()?).ok()?;
        let temp = path.with_extension(format!("{}.part", Uuid::new_v4()));
        if fs::write(&temp, data)
            .and_then(|()| fs::rename(&temp, path))
            .is_err()
        {
            let _ = fs::remove_file(temp);
            return None;
        }
        Some(())
    }
}

#[derive(Debug)]
pub(crate) struct PendingVerification {
    path: PathBuf,
    receipt: Receipt,
    pending: Vec<(PathBuf, String, u64, Option<Stamp>)>,
}

impl PendingVerification {
    /// One blocking task for the batch, without submitting thousands of tiny
    /// stat calls to Tokio. All misses still go through the regular downloader.
    pub async fn filter(
        path: PathBuf,
        mut requests: Vec<DownloadRequest>,
        cancellation: CancellationToken,
    ) -> Result<(Vec<DownloadRequest>, Self)> {
        tokio::task::spawn_blocking(move || {
            let receipt = Receipt::load(&path).unwrap_or_else(|| Receipt {
                checked: SystemTime::now(),
                objects: HashMap::new(),
            });
            let before = requests.len();
            let mut pending = Vec::new();
            let stamps = read_stamps(
                requests.iter().map(|request| request.destination.as_path()),
                Some(&cancellation),
            );
            let mut stamps = stamps.into_iter();
            requests.retain(|request| {
                let stamp = stamps.next().flatten();
                if cancellation.is_cancelled() {
                    return true;
                }
                let (Some(hash), Some(size)) = (&request.expected_hash, request.expected_size)
                else {
                    return true;
                };
                if stamp.is_some_and(|s| {
                    s.bytes == size && receipt.objects.get(&hash.value) == Some(&s)
                }) {
                    return false;
                }
                pending.push((request.destination.clone(), hash.value.clone(), size, stamp));
                true
            });
            if cancellation.is_cancelled() {
                return Err(DomainError::Conflict("asset check cancelled".into()));
            }
            tracing::debug!(
                reused = before - requests.len(),
                remaining = requests.len(),
                "asset verification"
            );
            Ok((
                requests,
                Self {
                    path,
                    receipt,
                    pending,
                },
            ))
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }

    /// Called only after *all* outstanding files passed their hash checks.
    pub async fn finish(mut self) {
        if self.pending.is_empty() {
            return;
        }
        let _ = tokio::task::spawn_blocking(move || {
            let stamps = read_stamps(self.pending.iter().map(|item| item.0.as_path()), None);
            for ((_, hash, size, before), after) in self.pending.into_iter().zip(stamps) {
                self.receipt.objects.remove(&hash);
                if let Some(after) = after
                    && after.bytes == size
                    && before.is_none_or(|stamp| stamp == after)
                {
                    self.receipt.objects.insert(hash, after);
                }
            }
            self.receipt.save(&self.path)
        })
        .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chelauncher_core::{ExpectedHash, HashAlgorithm};

    fn request(path: &Path) -> DownloadRequest {
        DownloadRequest {
            url: "https://resources.download.minecraft.net/aa/example"
                .parse()
                .unwrap(),
            destination: path.to_path_buf(),
            expected_size: Some(4),
            expected_hash: Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: "a".repeat(40),
            }),
            headers: std::collections::BTreeMap::default(),
            sensitive_header_names: vec![],
        }
    }

    #[test]
    fn large_batches_preserve_request_order_and_reject_missing_or_non_files() {
        let temp = tempfile::tempdir().unwrap();
        let paths = (0..520)
            .rev()
            .map(|i| {
                let directory = temp.path().join(format!("{:02x}", i % 4));
                fs::create_dir_all(&directory).unwrap();
                let path = directory.join(format!("{i:040x}"));
                match i {
                    37 => fs::create_dir(&path).unwrap(),
                    3 | 153 | 519 => fs::write(&path, format!("{i}")).unwrap(),
                    _ => {}
                }
                path
            })
            .collect::<Vec<_>>();
        let stamps = read_stamps(paths.iter().map(PathBuf::as_path), None);
        let direct = paths
            .iter()
            .map(|path| Stamp::read(path))
            .collect::<Vec<_>>();
        assert_eq!(stamps, direct);
        assert_eq!(stamps.iter().flatten().count(), 3);
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(
            read_stamps(paths.iter().map(PathBuf::as_path), Some(&cancelled))
                .iter()
                .all(Option::is_none)
        );
    }

    #[tokio::test]
    async fn only_completed_checks_of_the_same_object_are_reusable() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("object");
        let path = temp.path().join("cache.json");
        let filter = || {
            PendingVerification::filter(
                path.clone(),
                vec![request(&file)],
                CancellationToken::new(),
            )
        };
        fs::write(&file, b"abcd").unwrap();
        assert_eq!(filter().await.unwrap().0.len(), 1);
        assert!(!path.exists());
        let (misses, check) = filter().await.unwrap();
        assert_eq!(misses.len(), 1);
        check.finish().await;
        assert!(filter().await.unwrap().0.is_empty());
        let mut changed = request(&file);
        changed.expected_hash.as_mut().unwrap().value = "b".repeat(40);
        let (misses, _) =
            PendingVerification::filter(path.clone(), vec![changed], CancellationToken::new())
                .await
                .unwrap();
        assert_eq!(misses.len(), 1);
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(120))
            .unwrap();
        assert_eq!(filter().await.unwrap().0.len(), 1);
        fs::write(&file, b"short").unwrap();
        assert_eq!(filter().await.unwrap().0.len(), 1);
        fs::remove_file(&file).unwrap();
        assert_eq!(filter().await.unwrap().0.len(), 1);
    }

    #[tokio::test]
    async fn file_replaced_during_validation_requires_another_check() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("object");
        let receipt = temp.path().join("cache.json");
        fs::write(&file, b"abcd").unwrap();
        let filter = || {
            PendingVerification::filter(
                receipt.clone(),
                vec![request(&file)],
                CancellationToken::new(),
            )
        };
        let (_, batch) = filter().await.unwrap();
        fs::write(&file, b"dcba").unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(90))
            .unwrap();
        batch.finish().await;
        assert_eq!(filter().await.unwrap().0.len(), 1);
    }

    /// Opt-in, read-only local benchmark. The only output goes to a temporary directory.
    #[tokio::test]
    #[ignore = "set CHELAUNCHER_TEST_ASSET_INDEX to a complete installed assets/indexes/*.json"]
    async fn benchmark_installed_asset_validation() {
        use chelauncher_platform::hash::verify_file;
        use futures_util::{StreamExt, stream};
        use std::{collections::HashSet, time::Instant};

        let index = PathBuf::from(std::env::var_os("CHELAUNCHER_TEST_ASSET_INDEX").unwrap());
        let objects = index.parent().unwrap().parent().unwrap().join("objects");
        let assets: crate::metadata::AssetIndex =
            serde_json::from_slice(&fs::read(index).unwrap()).unwrap();
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut total = 0;
        for asset in assets.objects.into_values() {
            if !seen.insert(asset.hash.clone()) {
                continue;
            }
            assert!(asset.hash.len() == 40 && asset.hash.bytes().all(|b| b.is_ascii_hexdigit()));
            let mut item = request(&objects.join(&asset.hash[..2]).join(&asset.hash));
            item.expected_hash.as_mut().unwrap().value = asset.hash;
            item.expected_size = Some(asset.size);
            total += asset.size;
            items.push(item);
        }
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("verification.json");
        let filter =
            || PendingVerification::filter(path.clone(), items.clone(), CancellationToken::new());
        let (cold, batch) = filter().await.unwrap();
        assert_eq!(cold.len(), items.len());
        let full = || {
            stream::iter(&items).for_each_concurrent(8, |item| async move {
                assert!(
                    verify_file(&item.destination, item.expected_hash.as_ref().unwrap())
                        .await
                        .unwrap()
                );
            })
        };
        full().await;
        batch.finish().await;
        let mut times = [Vec::new(), Vec::new()];
        for ix in [0, 1, 1, 0, 1, 0, 0, 1, 0, 1] {
            let start = Instant::now();
            if ix == 0 {
                full().await;
            } else {
                let (misses, check) = filter().await.unwrap();
                assert!(misses.is_empty());
                check.finish().await;
            }
            times[ix].push(start.elapsed().as_millis());
        }
        for group in &mut times {
            group.sort_unstable();
        }
        println!(
            "{} files, {total} bytes. Median full SHA-1 {} ms, cached {} ms, times {times:?}",
            items.len(),
            times[0][2],
            times[1][2]
        );
    }

    #[tokio::test]
    async fn stale_corrupt_and_cancelled_batches_never_mark_objects_verified() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("object");
        let path = temp.path().join("cache.json");
        fs::write(&file, b"abcd").unwrap();
        fs::write(&path, b"incomplete").unwrap();
        let filter = || {
            PendingVerification::filter(
                path.clone(),
                vec![request(&file)],
                CancellationToken::new(),
            )
        };
        let (misses, mut check) = filter().await.unwrap();
        assert_eq!(misses.len(), 1);
        check.receipt.checked = SystemTime::now() - MAX_AGE;
        check.finish().await;
        assert_eq!(filter().await.unwrap().0.len(), 1);
        let token = CancellationToken::new();
        token.cancel();
        assert!(
            PendingVerification::filter(path, vec![request(&file)], token)
                .await
                .is_err()
        );
    }
}
