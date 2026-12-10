//! Version lists on disk: answered at once from the last copy and refreshed in the background
//! once old, so a slow Forge or Mojang server never makes the launcher wait twice.

use std::{
    collections::HashMap,
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use chelauncher_core::{LoaderInstallRequest, LoaderLaunchMetadata, LoaderProvider, LoaderVersion};
use chelauncher_domain::{DomainError, Result, instance::LoaderType};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio_util::sync::CancellationToken;
use tracing::warn;

#[derive(Debug, Clone)]
pub struct MetadataCache {
    directory: PathBuf,
    ttl: Duration,
    /// One fetch per key at a time: a request that finds nothing waits for the one under way.
    locks: Arc<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>>,
}

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    fetched_at: DateTime<Utc>,
    value: T,
}

impl MetadataCache {
    pub fn new(directory: PathBuf, ttl: Duration) -> Self {
        Self {
            directory,
            ttl,
            locks: Arc::default(),
        }
    }

    /// The saved copy when there is one, fetched in the background once older than the TTL;
    /// without a copy the caller waits for the network.
    pub async fn get<T, F, Fut>(&self, key: &str, fetch: F) -> Result<T>
    where
        T: Serialize + DeserializeOwned + Send + Sync + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        if let Some(entry) = self.read::<T>(key).await {
            if self.expired(&entry) {
                self.refresh_in_background(key, fetch);
            }
            return Ok(entry.value);
        }
        let lock = self.lock(key)?;
        let _guard = lock.lock().await;
        // Whoever held the lock has just saved it.
        if let Some(entry) = self.read::<T>(key).await {
            return Ok(entry.value);
        }
        let value = fetch().await?;
        self.write(key, &value).await;
        Ok(value)
    }

    fn refresh_in_background<T, F, Fut>(&self, key: &str, fetch: F)
    where
        T: Serialize + Send + Sync + 'static,
        F: FnOnce() -> Fut + Send + 'static,
        Fut: Future<Output = Result<T>> + Send + 'static,
    {
        let Ok(lock) = self.lock(key) else { return };
        // Already being fetched.
        let Ok(guard) = lock.try_lock_owned() else {
            return;
        };
        let cache = self.clone();
        let key = key.to_owned();
        tokio::spawn(async move {
            let _guard = guard;
            match fetch().await {
                Ok(value) => cache.write(&key, &value).await,
                Err(error) => warn!(%key, %error, "keeping the saved version list"),
            }
        });
    }

    fn expired<T>(&self, entry: &Entry<T>) -> bool {
        Utc::now()
            .signed_duration_since(entry.fetched_at)
            .to_std()
            .unwrap_or_default()
            > self.ttl
    }

    fn lock(&self, key: &str) -> Result<Arc<tokio::sync::Mutex<()>>> {
        Ok(self
            .locks
            .lock()
            .map_err(|_| DomainError::Internal("metadata cache lock is poisoned".into()))?
            .entry(key.to_owned())
            .or_default()
            .clone())
    }

    fn path(&self, key: &str) -> PathBuf {
        let name: String = key
            .chars()
            .map(|char| {
                if char.is_ascii_alphanumeric() || matches!(char, '.' | '-' | '_') {
                    char
                } else {
                    '_'
                }
            })
            .collect();
        self.directory.join(format!("{name}.json"))
    }

    /// A missing or unreadable copy is the same as none: it is fetched again.
    async fn read<T: DeserializeOwned>(&self, key: &str) -> Option<Entry<T>> {
        let bytes = tokio::fs::read(self.path(key)).await.ok()?;
        serde_json::from_slice(&bytes)
            .inspect_err(|error| warn!(%key, %error, "ignoring an unreadable saved version list"))
            .ok()
    }

    /// Saving is best effort: the fetched list is still returned when the disk refuses it.
    async fn write<T: Serialize>(&self, key: &str, value: &T) {
        let path = self.path(key);
        let part = path.with_extension("json.part");
        let entry = Entry {
            fetched_at: Utc::now(),
            value,
        };
        let result = async {
            let json = serde_json::to_vec(&entry).map_err(std::io::Error::other)?;
            tokio::fs::create_dir_all(&self.directory).await?;
            tokio::fs::write(&part, json).await?;
            tokio::fs::rename(&part, &path).await
        }
        .await;
        if let Err(error) = result {
            warn!(%key, %error, "could not save the version list");
        }
    }
}

/// Keeps a loader's version lists in the [`MetadataCache`]; installing goes straight through.
pub struct CachedLoaderProvider {
    inner: Arc<dyn LoaderProvider>,
    cache: MetadataCache,
}

impl std::fmt::Debug for CachedLoaderProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CachedLoaderProvider")
            .field("loader_type", &self.inner.loader_type())
            .finish_non_exhaustive()
    }
}

impl CachedLoaderProvider {
    pub fn new(inner: Arc<dyn LoaderProvider>, cache: MetadataCache) -> Self {
        Self { inner, cache }
    }

    fn key(&self, list: &str) -> String {
        format!("{:?}-{list}", self.inner.loader_type()).to_lowercase()
    }
}

#[async_trait]
impl LoaderProvider for CachedLoaderProvider {
    fn loader_type(&self) -> LoaderType {
        self.inner.loader_type()
    }

    async fn versions(
        &self,
        minecraft_version: &str,
        cancellation: CancellationToken,
    ) -> Result<Vec<LoaderVersion>> {
        let inner = self.inner.clone();
        let version = minecraft_version.to_owned();
        self.cache
            .get(
                &self.key(&format!("builds-{minecraft_version}")),
                move || async move { inner.versions(&version, cancellation).await },
            )
            .await
    }

    async fn install(
        &self,
        request: &LoaderInstallRequest,
        cancellation: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        self.inner.install(request, cancellation).await
    }

    async fn game_versions(&self, cancellation: CancellationToken) -> Result<Vec<String>> {
        let inner = self.inner.clone();
        self.cache
            .get(&self.key("games"), move || async move {
                inner.game_versions(cancellation).await
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[tokio::test]
    async fn saved_list_is_answered_without_the_network() {
        let temp = tempfile::tempdir().unwrap();
        let cache = MetadataCache::new(temp.path().to_path_buf(), Duration::from_secs(3600));
        let calls = Arc::new(AtomicUsize::new(0));
        for value in [1_u32, 2] {
            let calls = calls.clone();
            let answer = cache
                .get("list", move || async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    Ok(value)
                })
                .await
                .unwrap();
            assert_eq!(answer, 1);
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn old_list_is_answered_at_once_and_replaced_in_the_background() {
        let temp = tempfile::tempdir().unwrap();
        let cache = MetadataCache::new(temp.path().to_path_buf(), Duration::ZERO);
        cache.get("list", || async { Ok(1_u32) }).await.unwrap();
        tokio::time::sleep(Duration::from_millis(5)).await;
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let old = cache
            .get("list", move || async move {
                let _ = sender.send(());
                Ok(2_u32)
            })
            .await
            .unwrap();
        assert_eq!(old, 1);
        receiver.await.unwrap();
        // The background task saves right after fetching.
        for _ in 0..100 {
            if cache
                .read::<u32>("list")
                .await
                .is_some_and(|entry| entry.value == 2)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("the refreshed list was never saved");
    }

    #[tokio::test]
    async fn concurrent_first_requests_fetch_once() {
        let temp = tempfile::tempdir().unwrap();
        let cache = MetadataCache::new(temp.path().to_path_buf(), Duration::from_secs(3600));
        let calls = Arc::new(AtomicUsize::new(0));
        let slow = |calls: Arc<AtomicUsize>| async move {
            calls.fetch_add(1, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(50)).await;
            Ok(7_u32)
        };
        let (left, right) = tokio::join!(
            cache.get("list", {
                let calls = calls.clone();
                move || slow(calls)
            }),
            cache.get("list", {
                let calls = calls.clone();
                move || slow(calls)
            }),
        );
        assert_eq!((left.unwrap(), right.unwrap()), (7, 7));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn failures_are_not_saved() {
        let temp = tempfile::tempdir().unwrap();
        let cache = MetadataCache::new(temp.path().to_path_buf(), Duration::from_secs(3600));
        assert!(
            cache
                .get::<u32, _, _>("list", || async {
                    Err(DomainError::ExternalServiceUnavailable("offline".into()))
                })
                .await
                .is_err()
        );
        assert_eq!(cache.get("list", || async { Ok(3_u32) }).await.unwrap(), 3);
    }
}
