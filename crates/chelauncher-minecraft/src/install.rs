use std::{
    collections::{BTreeMap, HashSet},
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use async_trait::async_trait;
use chelauncher_core::{
    ArchiveExtractor, AssetVerification, DownloadManager, DownloadRequest, ExpectedHash,
    HashAlgorithm, MinecraftInstallation, MinecraftInstaller, MinecraftMetadataProvider,
};
use chelauncher_domain::{DomainError, Result};
use futures_util::{StreamExt, TryStreamExt, stream};
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::{
    asset_cache::PendingVerification,
    metadata::{AssetIndex, DownloadArtifact, VersionMetadata},
    rules::{RuleContext, rules_allow},
};

const MAX_METADATA_BYTES: u64 = 32 * 1024 * 1024;
const ASSET_BASE_URL: &str = "https://resources.download.minecraft.net/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinecraftDirectories {
    pub assets: PathBuf,
    pub libraries: PathBuf,
    pub versions: PathBuf,
}

impl MinecraftDirectories {
    pub fn from_minecraft_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            assets: root.join("assets"),
            libraries: root.join("libraries"),
            versions: root.join("versions"),
        }
    }
}

struct AssetPlan {
    name: String,
    index: AssetIndex,
    requests: Vec<DownloadRequest>,
    receipt: Option<PendingVerification>,
}

struct InstalledLibraries {
    classpath: Vec<PathBuf>,
    natives: Vec<(PathBuf, Vec<String>)>,
}

#[derive(Clone)]
pub struct VanillaMinecraftInstaller {
    metadata_provider: Arc<dyn MinecraftMetadataProvider>,
    downloads: Arc<dyn DownloadManager>,
    extractor: Arc<dyn ArchiveExtractor>,
    directories: MinecraftDirectories,
    parallel_downloads: usize,
}

impl std::fmt::Debug for VanillaMinecraftInstaller {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("VanillaMinecraftInstaller")
            .field("directories", &self.directories)
            .field("parallel_downloads", &self.parallel_downloads)
            .finish_non_exhaustive()
    }
}

impl VanillaMinecraftInstaller {
    pub fn new(
        metadata_provider: Arc<dyn MinecraftMetadataProvider>,
        downloads: Arc<dyn DownloadManager>,
        extractor: Arc<dyn ArchiveExtractor>,
        directories: MinecraftDirectories,
    ) -> Self {
        Self {
            metadata_provider,
            downloads,
            extractor,
            directories,
            parallel_downloads: 8,
        }
    }

    async fn download_many(
        &self,
        mut requests: Vec<DownloadRequest>,
        cancellation: &CancellationToken,
    ) -> Result<Vec<PathBuf>> {
        // Mojang lists some libraries and natives twice, and assets share hashes.
        // The first failure still ends the stage: it comes after the per-file retries,
        // and interrupted neighbours keep their partial files for the next attempt.
        let mut seen = HashSet::new();
        requests.retain(|request| seen.insert(request.destination.clone()));
        self.downloads.plan(requests.len());
        let downloads = self.downloads.clone();
        let cancellation = cancellation.clone();
        stream::iter(requests)
            .map(move |request| {
                let downloads = downloads.clone();
                let cancellation = cancellation.clone();
                async move { downloads.download(&request, cancellation).await }
            })
            .buffer_unordered(self.parallel_downloads)
            .try_collect()
            .await
    }

    async fn load_metadata(
        &self,
        version_id: &str,
        cancellation: &CancellationToken,
    ) -> Result<(VersionMetadata, PathBuf)> {
        let catalog = self
            .metadata_provider
            .version_catalog(true, cancellation.clone())
            .await?;
        let summary = catalog
            .versions
            .iter()
            .find(|version| version.id == version_id)
            .ok_or_else(|| DomainError::NotFound {
                entity: "Minecraft version",
                id: version_id.into(),
            })?;
        let version_directory = self.directories.versions.join(version_id);
        let metadata_path = version_directory.join(format!("{version_id}.json"));
        let expected_hash = summary.metadata_sha1.as_ref().map(|value| ExpectedHash {
            algorithm: HashAlgorithm::Sha1,
            value: value.clone(),
        });
        self.downloads
            .download(
                &DownloadRequest {
                    url: summary.metadata_url.clone(),
                    destination: metadata_path.clone(),
                    expected_size: None,
                    expected_hash,
                    headers: BTreeMap::new(),
                    sensitive_header_names: Vec::new(),
                },
                cancellation.clone(),
            )
            .await?;
        let bytes = tokio::fs::read(&metadata_path)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        if bytes.len() as u64 > MAX_METADATA_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: metadata_path.display().to_string(),
                reason: "version metadata exceeds safety size limit".into(),
            });
        }
        let metadata: VersionMetadata =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: metadata_path.display().to_string(),
                reason: error.to_string(),
            })?;
        if metadata.id != version_id || metadata.inherits_from.is_some() {
            return Err(DomainError::IntegrityFailure {
                artifact: metadata_path.display().to_string(),
                reason: "Vanilla metadata has an unexpected id or inheritance".into(),
            });
        }
        Ok((metadata, metadata_path))
    }

    async fn prepare_assets(
        &self,
        metadata: &VersionMetadata,
        verification: AssetVerification,
        cancellation: &CancellationToken,
    ) -> Result<AssetPlan> {
        let asset_name = metadata
            .assets
            .clone()
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: format!("Minecraft metadata {}", metadata.id),
                reason: "asset index name is missing".into(),
            })?;
        validate_storage_key(&asset_name)?;
        let artifact =
            metadata
                .asset_index
                .as_ref()
                .ok_or_else(|| DomainError::IntegrityFailure {
                    artifact: format!("Minecraft metadata {}", metadata.id),
                    reason: "asset index download is missing".into(),
                })?;
        let index_path = self
            .directories
            .assets
            .join("indexes")
            .join(format!("{asset_name}.json"));
        self.downloads
            .download(
                &artifact_request(artifact, index_path.clone()),
                cancellation.clone(),
            )
            .await?;
        let bytes = tokio::fs::read(&index_path)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        let index: AssetIndex =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: index_path.display().to_string(),
                reason: error.to_string(),
            })?;
        let mut requests = Vec::with_capacity(index.objects.len());
        // A single content-addressed file may have several logical names.
        // Deduplicate before collecting stamps so every receipt maps to one file.
        let mut seen = HashSet::with_capacity(index.objects.len());
        for object in index.objects.values() {
            if !seen.insert(&object.hash) {
                continue;
            }
            validate_sha1(&object.hash)?;
            let prefix = &object.hash[..2];
            let url = Url::parse(&format!("{ASSET_BASE_URL}{prefix}/{}", object.hash))
                .map_err(|error| DomainError::Internal(error.to_string()))?;
            requests.push(DownloadRequest {
                url,
                destination: self
                    .directories
                    .assets
                    .join("objects")
                    .join(prefix)
                    .join(&object.hash),
                expected_size: Some(object.size),
                expected_hash: Some(ExpectedHash {
                    algorithm: HashAlgorithm::Sha1,
                    value: object.hash.clone(),
                }),
                headers: BTreeMap::new(),
                sensitive_header_names: Vec::new(),
            });
        }
        let receipt = if verification == AssetVerification::ReuseVerified
            && !index.virtual_
            && !index.map_to_resources
        {
            validate_sha1(&artifact.sha1)?;
            let path = self
                .directories
                .assets
                .join(".chelauncher-verified-v1")
                .join(format!("{}.json", artifact.sha1));
            let (remaining, check) =
                PendingVerification::filter(path, requests, cancellation.clone()).await?;
            requests = remaining;
            Some(check)
        } else {
            None
        };
        Ok(AssetPlan {
            name: asset_name,
            index,
            requests,
            receipt,
        })
    }

    async fn install_assets(
        &self,
        plan: AssetPlan,
        cancellation: &CancellationToken,
    ) -> Result<(String, Option<PathBuf>, bool)> {
        let AssetPlan {
            name: asset_name,
            index,
            requests,
            receipt,
        } = plan;
        self.download_many(requests, cancellation).await?;
        if let Some(receipt) = receipt {
            receipt.finish().await;
        }
        let legacy_directory = if index.virtual_ || index.map_to_resources {
            Some(
                self.materialize_legacy_assets(&asset_name, &index, cancellation)
                    .await?,
            )
        } else {
            None
        };
        Ok((asset_name, legacy_directory, index.map_to_resources))
    }

    async fn materialize_legacy_assets(
        &self,
        asset_name: &str,
        index: &AssetIndex,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf> {
        let virtual_root = self.directories.assets.join("virtual");
        let destination = virtual_root.join(asset_name);
        let staging = virtual_root.join(format!(".{asset_name}-{}", Uuid::new_v4()));
        tokio::fs::create_dir_all(&staging)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        for (logical_name, object) in &index.objects {
            if cancellation.is_cancelled() {
                let _ = tokio::fs::remove_dir_all(&staging).await;
                return Err(DomainError::Conflict(
                    "legacy asset materialization cancelled".into(),
                ));
            }
            let source = self
                .directories
                .assets
                .join("objects")
                .join(&object.hash[..2])
                .join(&object.hash);
            let target = checked_asset_join(&staging, logical_name)?;
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent)
                    .await
                    .map_err(|error| DomainError::Io(error.to_string()))?;
            }
            if tokio::fs::hard_link(&source, &target).await.is_err() {
                tokio::fs::copy(&source, &target)
                    .await
                    .map_err(|error| DomainError::Io(error.to_string()))?;
            }
        }
        replace_directory(&staging, &destination).await?;
        Ok(destination)
    }

    async fn install_libraries(
        &self,
        metadata: &VersionMetadata,
        mut requests: Vec<DownloadRequest>,
        cancellation: &CancellationToken,
    ) -> Result<InstalledLibraries> {
        let context = RuleContext::current();
        let mut classpath = Vec::new();
        let mut natives = Vec::new();
        for library in &metadata.libraries {
            if !rules_allow(&library.rules, &context)? {
                continue;
            }
            if let Some(artifact) = &library.downloads.artifact {
                let relative =
                    artifact
                        .path
                        .as_deref()
                        .ok_or_else(|| DomainError::IntegrityFailure {
                            artifact: library.name.clone(),
                            reason: "library download path is missing".into(),
                        })?;
                let destination = checked_relative_join(&self.directories.libraries, relative)?;
                requests.push(artifact_request(artifact, destination.clone()));
                classpath.push(destination);
            }
            if let Some(classifier) =
                native_classifier(library.natives.get(&context.os_name), &context.os_arch)
            {
                let artifact = library
                    .downloads
                    .classifiers
                    .get(&classifier)
                    .ok_or_else(|| DomainError::IntegrityFailure {
                        artifact: library.name.clone(),
                        reason: format!("native classifier {classifier} is missing"),
                    })?;
                let relative =
                    artifact
                        .path
                        .as_deref()
                        .ok_or_else(|| DomainError::IntegrityFailure {
                            artifact: library.name.clone(),
                            reason: "native download path is missing".into(),
                        })?;
                let destination = checked_relative_join(&self.directories.libraries, relative)?;
                requests.push(artifact_request(artifact, destination.clone()));
                let mut excluded = vec!["META-INF/".into()];
                if let Some(extract) = &library.extract {
                    excluded.extend(extract.exclude.clone());
                }
                natives.push((destination, excluded));
            }
        }
        self.download_many(requests, cancellation).await?;
        Ok(InstalledLibraries { classpath, natives })
    }

    async fn install_files(
        &self,
        metadata: &VersionMetadata,
        verification: AssetVerification,
        core: Vec<DownloadRequest>,
        cancellation: &CancellationToken,
    ) -> Result<((String, Option<PathBuf>, bool), InstalledLibraries)> {
        if verification == AssetVerification::ReuseVerified && self.parallel_downloads > 1 {
            // Reserve one slot for the index. Hash the client and libraries
            // while checking resource metadata. Keep writes to the receipt and
            // legacy directories out of the cancellable join.
            let mut worker = self.clone();
            worker.parallel_downloads -= 1;
            let (plan, libraries) = tokio::try_join!(
                self.prepare_assets(metadata, verification, cancellation),
                worker.install_libraries(metadata, core, cancellation),
            )?;
            return Ok((self.install_assets(plan, cancellation).await?, libraries));
        }
        let plan = self
            .prepare_assets(metadata, verification, cancellation)
            .await?;
        let assets = self.install_assets(plan, cancellation).await?;
        let libraries = self
            .install_libraries(metadata, Vec::new(), cancellation)
            .await?;
        self.download_many(core, cancellation).await?;
        Ok((assets, libraries))
    }
}

#[async_trait]
impl MinecraftInstaller for VanillaMinecraftInstaller {
    async fn install(
        &self,
        version_id: &str,
        assets: AssetVerification,
        cancellation: CancellationToken,
    ) -> Result<MinecraftInstallation> {
        let (metadata, metadata_path) = self.load_metadata(version_id, &cancellation).await?;
        let client =
            metadata
                .downloads
                .client
                .as_ref()
                .ok_or_else(|| DomainError::IntegrityFailure {
                    artifact: format!("Minecraft metadata {version_id}"),
                    reason: "client download is missing".into(),
                })?;
        let version_directory = self.directories.versions.join(version_id);
        let client_jar = version_directory.join(format!("{version_id}.jar"));
        let mut core_requests = vec![artifact_request(client, client_jar.clone())];
        let logging_config = metadata.logging.as_ref().map(|logging| {
            let path = self
                .directories
                .assets
                .join("log_configs")
                .join(&logging.client.file.id);
            core_requests.push(DownloadRequest {
                url: logging.client.file.url.clone(),
                destination: path.clone(),
                expected_size: Some(logging.client.file.size),
                expected_hash: Some(ExpectedHash {
                    algorithm: HashAlgorithm::Sha1,
                    value: logging.client.file.sha1.clone(),
                }),
                headers: BTreeMap::new(),
                sensitive_header_names: Vec::new(),
            });
            path
        });
        let (
            (asset_index_name, legacy_assets_directory, map_legacy_assets_to_resources),
            InstalledLibraries {
                classpath: mut libraries,
                natives: native_archives,
            },
        ) = self
            .install_files(&metadata, assets, core_requests, &cancellation)
            .await?;

        let natives_directory = version_directory.join("natives");
        if !native_archives.is_empty() {
            let staging = version_directory.join(format!(".natives-{}", Uuid::new_v4()));
            tokio::fs::create_dir_all(&staging)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
            for (archive, excluded) in native_archives {
                if let Err(error) = self
                    .extractor
                    .extract_zip(&archive, &staging, &excluded, cancellation.clone())
                    .await
                {
                    let _ = tokio::fs::remove_dir_all(&staging).await;
                    return Err(error);
                }
            }
            if tokio::fs::try_exists(&natives_directory)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?
            {
                tokio::fs::remove_dir_all(&natives_directory)
                    .await
                    .map_err(|error| DomainError::Io(error.to_string()))?;
            }
            tokio::fs::rename(staging, &natives_directory)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        libraries.push(client_jar.clone());
        let required_java_major = metadata.required_java_major();
        Ok(MinecraftInstallation {
            version_id: version_id.into(),
            metadata_path,
            client_jar,
            libraries,
            libraries_root: self.directories.libraries.clone(),
            natives_directory,
            assets_root: self.directories.assets.clone(),
            asset_index_name,
            legacy_assets_directory,
            map_legacy_assets_to_resources,
            logging_config,
            main_class: metadata.main_class,
            required_java_major,
        })
    }
}

fn artifact_request(artifact: &DownloadArtifact, destination: PathBuf) -> DownloadRequest {
    DownloadRequest {
        url: artifact.url.clone(),
        destination,
        expected_size: Some(artifact.size),
        expected_hash: Some(ExpectedHash {
            algorithm: HashAlgorithm::Sha1,
            value: artifact.sha1.clone(),
        }),
        headers: BTreeMap::new(),
        sensitive_header_names: Vec::new(),
    }
}

fn validate_sha1(value: &str) -> Result<()> {
    if value.len() == 40 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(DomainError::IntegrityFailure {
            artifact: "Minecraft asset index".into(),
            reason: format!("invalid SHA-1 value: {value}"),
        })
    }
}

fn validate_storage_key(value: &str) -> Result<()> {
    if !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains(['/', '\\'])
        && !value.contains('\0')
    {
        Ok(())
    } else {
        Err(DomainError::IntegrityFailure {
            artifact: "Minecraft asset index name".into(),
            reason: "unsafe storage key".into(),
        })
    }
}

fn checked_asset_join(root: &Path, relative: &str) -> Result<PathBuf> {
    checked_relative_join(root, relative).map_err(|_| DomainError::IntegrityFailure {
        artifact: "Minecraft asset logical name".into(),
        reason: format!("unsafe relative path: {relative}"),
    })
}

async fn replace_directory(staging: &Path, destination: &Path) -> Result<()> {
    let backup = destination.with_file_name(format!(
        ".{}-backup-{}",
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        Uuid::new_v4()
    ));
    let had_existing = tokio::fs::try_exists(destination)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))?;
    if had_existing {
        tokio::fs::rename(destination, &backup)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
    }
    if let Err(error) = tokio::fs::rename(staging, destination).await {
        if had_existing {
            let _ = tokio::fs::rename(&backup, destination).await;
        }
        return Err(DomainError::Io(error.to_string()));
    }
    if had_existing {
        tokio::fs::remove_dir_all(backup)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
    }
    Ok(())
}

fn checked_relative_join(root: &Path, relative: &str) -> Result<PathBuf> {
    let path = Path::new(relative);
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
    {
        return Err(DomainError::IntegrityFailure {
            artifact: "Minecraft library path".into(),
            reason: format!("unsafe relative path: {relative}"),
        });
    }
    Ok(root.join(path))
}

fn native_classifier(template: Option<&String>, architecture: &str) -> Option<String> {
    let bits = if architecture == "x86" { "32" } else { "64" };
    template.map(|value| value.replace("${arch}", bits))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use chelauncher_domain::version::MinecraftVersionCatalog;

    use super::*;

    struct NoMetadata;

    #[async_trait]
    impl MinecraftMetadataProvider for NoMetadata {
        async fn version_catalog(
            &self,
            _: bool,
            _: CancellationToken,
        ) -> Result<MinecraftVersionCatalog> {
            Err(DomainError::Internal("not used".into()))
        }
    }

    struct NoExtraction;

    #[async_trait]
    impl ArchiveExtractor for NoExtraction {
        async fn extract_zip(
            &self,
            _: &Path,
            _: &Path,
            _: &[String],
            _: CancellationToken,
        ) -> Result<()> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct RecordedDownloads {
        planned: Mutex<usize>,
        destinations: Mutex<Vec<PathBuf>>,
    }

    #[async_trait]
    impl DownloadManager for RecordedDownloads {
        async fn download(
            &self,
            request: &DownloadRequest,
            _: CancellationToken,
        ) -> Result<PathBuf> {
            self.destinations
                .lock()
                .unwrap()
                .push(request.destination.clone());
            Ok(request.destination.clone())
        }

        fn plan(&self, files: usize) {
            *self.planned.lock().unwrap() += files;
        }
    }

    #[tokio::test]
    async fn repair_always_checks_the_index_and_all_assets_even_on_a_cache_hit() {
        let temp = tempfile::tempdir().unwrap();
        let directories = MinecraftDirectories::from_minecraft_root(temp.path());
        let index = directories.assets.join("indexes/test.json");
        let object = directories.assets.join("objects/aa").join("a".repeat(40));
        std::fs::create_dir_all(index.parent().unwrap()).unwrap();
        std::fs::create_dir_all(object.parent().unwrap()).unwrap();
        std::fs::write(&object, b"data").unwrap();
        std::fs::write(
            &index,
            serde_json::json!({
                "objects": {
                    "test": {"hash": "a".repeat(40), "size": 4},
                    "alias": {"hash": "a".repeat(40), "size": 4}
                }
            })
            .to_string(),
        )
        .unwrap();
        let metadata: VersionMetadata = serde_json::from_value(serde_json::json!({
            "id": "test", "mainClass": "Main", "assets": "test",
            "assetIndex": { "sha1": "b".repeat(40), "url": "https://example.org/index", "size": 10 }
        }))
        .unwrap();
        let downloads = Arc::new(RecordedDownloads::default());
        let installer = VanillaMinecraftInstaller::new(
            Arc::new(NoMetadata),
            downloads.clone(),
            Arc::new(NoExtraction),
            directories,
        );
        let token = CancellationToken::new();
        for (mode, count) in [
            (AssetVerification::ReuseVerified, 2),
            (AssetVerification::ReuseVerified, 1),
            (AssetVerification::Full, 2),
        ] {
            installer
                .install_files(&metadata, mode, Vec::new(), &token)
                .await
                .unwrap();
            let paths = std::mem::take(&mut *downloads.destinations.lock().unwrap());
            assert_eq!(paths[0], index);
            assert_eq!(paths.len(), count);
            if count == 2 {
                assert_eq!(paths[1], object);
            }
        }
        std::fs::remove_file(&object).unwrap();
        installer
            .install_files(
                &metadata,
                AssetVerification::ReuseVerified,
                Vec::new(),
                &token,
            )
            .await
            .unwrap();
        assert_eq!(*downloads.destinations.lock().unwrap(), vec![index, object]);
    }

    #[tokio::test]
    async fn overlapping_index_and_code_verification_obeys_the_download_limit() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Default)]
        struct Metered {
            active: AtomicUsize,
            peak: AtomicUsize,
            done: AtomicUsize,
        }

        #[async_trait]
        impl DownloadManager for Metered {
            async fn download(
                &self,
                request: &DownloadRequest,
                _: CancellationToken,
            ) -> Result<PathBuf> {
                let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
                self.peak.fetch_max(active, Ordering::SeqCst);
                tokio::task::yield_now().await;
                self.active.fetch_sub(1, Ordering::SeqCst);
                self.done.fetch_add(1, Ordering::SeqCst);
                Ok(request.destination.clone())
            }
        }

        let temp = tempfile::tempdir().unwrap();
        let directories = MinecraftDirectories::from_minecraft_root(temp.path());
        let index = directories.assets.join("indexes/test.json");
        std::fs::create_dir_all(index.parent().unwrap()).unwrap();
        std::fs::write(&index, r#"{"objects":{}}"#).unwrap();
        let metadata: VersionMetadata = serde_json::from_value(serde_json::json!({
            "id": "test", "mainClass": "Main", "assets": "test",
            "assetIndex": { "sha1": "b".repeat(40), "url": "https://example.org/index", "size": 10 },
            "libraries": [{
                "name": "a:library:1", "downloads": {"artifact": {
                    "path": "a/library/1/library.jar", "sha1": "c".repeat(40),
                    "url": "https://example.org/library.jar", "size": 16
                }}
            }]
        })).unwrap();
        for limit in [1, 2, 4] {
            let downloads = Arc::new(Metered::default());
            let mut installer = VanillaMinecraftInstaller::new(
                Arc::new(NoMetadata),
                downloads.clone(),
                Arc::new(NoExtraction),
                directories.clone(),
            );
            installer.parallel_downloads = limit;
            let core = (0..5)
                .map(|id| {
                    artifact_request(
                        metadata.asset_index.as_ref().unwrap(),
                        temp.path().join(format!("client-{id}.jar")),
                    )
                })
                .collect();
            let (_, files) = installer
                .install_files(
                    &metadata,
                    AssetVerification::ReuseVerified,
                    core,
                    &CancellationToken::new(),
                )
                .await
                .unwrap();
            assert_eq!(
                files.classpath,
                vec![directories.libraries.join("a/library/1/library.jar")]
            );
            assert_eq!(downloads.peak.load(Ordering::SeqCst), limit);
            assert_eq!(downloads.done.load(Ordering::SeqCst), 7);
        }
    }

    #[tokio::test]
    async fn files_listed_twice_are_downloaded_once() {
        let downloads = Arc::new(RecordedDownloads::default());
        let installer = VanillaMinecraftInstaller::new(
            Arc::new(NoMetadata),
            downloads.clone(),
            Arc::new(NoExtraction),
            MinecraftDirectories::from_minecraft_root("minecraft"),
        );
        let request = |path: &str| DownloadRequest {
            url: Url::parse("https://libraries.minecraft.net/library.jar").unwrap(),
            destination: PathBuf::from(path),
            expected_size: Some(1),
            expected_hash: None,
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        };

        // 1.13-1.18 describe each LWJGL library in two entries with the same artifact.
        installer
            .download_many(
                vec![
                    request("lwjgl-opengl.jar"),
                    request("text2speech.jar"),
                    request("lwjgl-opengl.jar"),
                ],
                &CancellationToken::new(),
            )
            .await
            .unwrap();

        let mut destinations = downloads.destinations.lock().unwrap().clone();
        destinations.sort();
        assert_eq!(
            destinations,
            [
                PathBuf::from("lwjgl-opengl.jar"),
                PathBuf::from("text2speech.jar")
            ]
        );
        assert_eq!(*downloads.planned.lock().unwrap(), 2);
    }

    #[test]
    fn library_paths_cannot_escape_shared_storage() {
        assert!(checked_relative_join(Path::new("libs"), "a/b.jar").is_ok());
        assert!(checked_relative_join(Path::new("libs"), "../../escape.jar").is_err());
        assert!(checked_relative_join(Path::new("libs"), "C:\\escape.jar").is_err());
    }

    #[test]
    fn native_classifier_substitutes_architecture() {
        assert_eq!(
            native_classifier(Some(&"natives-windows-${arch}".into()), "x86_64"),
            Some("natives-windows-64".into())
        );
    }

    #[test]
    fn asset_hash_is_strictly_validated() {
        assert!(validate_sha1("0123456789abcdef0123456789abcdef01234567").is_ok());
        assert!(validate_sha1("../bad").is_err());
    }

    #[test]
    fn asset_storage_names_cannot_escape_shared_storage() {
        assert!(validate_storage_key("pre-1.6").is_ok());
        assert!(validate_storage_key("../escape").is_err());
        assert!(checked_asset_join(Path::new("assets"), "music/calm1.ogg").is_ok());
        assert!(checked_asset_join(Path::new("assets"), "../../escape").is_err());
    }
}
