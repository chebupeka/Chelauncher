use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use chelauncher_core::{
    DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm, LoaderInstallRequest,
    LoaderLaunchMetadata, LoaderProvider, LoaderVersion,
};
use chelauncher_domain::{DomainError, Result, instance::LoaderType};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::forge::safe_relative;

const MAX_META_BYTES: usize = 4 * 1024 * 1024;
/// Resolved loader profiles live with the shared libraries, as game files rather than a cache.
const SAVED_PROFILES: &str = "chelauncher-profiles";

/// Fabric and Quilt publish the same metadata shape; only the host and API version differ.
#[derive(Debug, Clone, Copy)]
struct Flavor {
    loader_type: LoaderType,
    meta_base: &'static str,
    api: &'static str,
    name: &'static str,
}

const FABRIC: Flavor = Flavor {
    loader_type: LoaderType::Fabric,
    meta_base: "https://meta.fabricmc.net/",
    api: "v2",
    name: "Fabric",
};

const QUILT: Flavor = Flavor {
    loader_type: LoaderType::Quilt,
    meta_base: "https://meta.quiltmc.org/",
    api: "v3",
    name: "Quilt",
};

#[derive(Clone)]
pub struct FabricLoaderProvider {
    client: SharedClient,
    downloads: Arc<dyn DownloadManager>,
    libraries_root: PathBuf,
    flavor: Flavor,
}

impl std::fmt::Debug for FabricLoaderProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("FabricLoaderProvider")
            .field("flavor", &self.flavor.name)
            .field("libraries_root", &self.libraries_root)
            .finish_non_exhaustive()
    }
}

impl FabricLoaderProvider {
    pub fn new(downloads: Arc<dyn DownloadManager>, libraries_root: PathBuf) -> Result<Self> {
        Self::with_flavor(downloads, libraries_root, FABRIC)
    }

    pub fn quilt(downloads: Arc<dyn DownloadManager>, libraries_root: PathBuf) -> Result<Self> {
        Self::with_flavor(downloads, libraries_root, QUILT)
    }

    fn with_flavor(
        downloads: Arc<dyn DownloadManager>,
        libraries_root: PathBuf,
        flavor: Flavor,
    ) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            client,
            downloads,
            libraries_root,
            flavor,
        })
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        path_segments: &[&str],
        cancellation: &CancellationToken,
    ) -> Result<T> {
        let mut url = Url::parse(self.flavor.meta_base)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        url.path_segments_mut()
            .map_err(|()| DomainError::Internal("loader metadata base URL is invalid".into()))?
            .pop_if_empty()
            .push(self.flavor.api)
            .extend(path_segments);
        let response = send_with_retry(self.client.current().get(url), cancellation)
            .await
            .map_err(|error| match error {
                SendError::Cancelled => DomainError::Conflict("loader request cancelled".into()),
                SendError::Failed(error) => {
                    DomainError::ExternalServiceUnavailable(error.to_string())
                }
            })?;
        let response = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        let bytes = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("loader request cancelled".into())),
            bytes = response.bytes() => bytes.map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?,
        };
        if bytes.len() > MAX_META_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("{} metadata", self.flavor.name),
                reason: "response exceeds the safety limit".into(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: format!("{} metadata", self.flavor.name),
            reason: error.to_string(),
        })
    }

    /// A published loader build never changes, so its profile is resolved online once
    /// (library hashes included) and read from disk from then on: a game whose files are
    /// already downloaded starts without the internet.
    async fn profile(
        &self,
        minecraft_version: &str,
        loader_version: &str,
        cancellation: &CancellationToken,
    ) -> Result<(SavedProfile, Vec<DownloadRequest>)> {
        let path = self.saved_profile_path(minecraft_version, loader_version)?;
        if let Some(saved) = read_saved_profile(&path).await
            && let Ok(requests) = saved.requests(&self.libraries_root)
        {
            return Ok((saved, requests));
        }
        let profile: FabricProfile = self
            .get_json(
                &[
                    "versions",
                    "loader",
                    minecraft_version,
                    loader_version,
                    "profile",
                    "json",
                ],
                cancellation,
            )
            .await?;
        if profile.inherits_from != minecraft_version || profile.main_class.trim().is_empty() {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("{} profile", self.flavor.name),
                reason: "profile is incompatible with the requested Minecraft version".into(),
            });
        }
        let requests = stream::iter(&profile.libraries)
            .then(|library| self.library_request(library, cancellation))
            .try_collect::<Vec<_>>()
            .await?;
        let saved = SavedProfile {
            main_class: profile.main_class,
            game_args: profile.arguments.game,
            jvm_args: profile.arguments.jvm,
            libraries: requests
                .iter()
                .map(|request| SavedLibrary::from_request(request, &self.libraries_root))
                .collect::<Result<_>>()?,
        };
        // Not saving only means asking the network again on the next launch.
        let _ = write_saved_profile(&path, &saved).await;
        Ok((saved, requests))
    }

    fn saved_profile_path(&self, minecraft_version: &str, loader_version: &str) -> Result<PathBuf> {
        let name = format!("{minecraft_version}-{loader_version}.json");
        if [minecraft_version, loader_version].iter().any(|part| {
            part.is_empty() || part.contains(['/', '\\', ':', '\0']) || part.contains("..")
        }) {
            return Err(DomainError::InvalidInput {
                field: "loaderVersion",
                reason: "version contains unsafe characters".into(),
            });
        }
        Ok(self
            .libraries_root
            .join(SAVED_PROFILES)
            .join(self.flavor.name.to_lowercase())
            .join(name))
    }

    async fn library_request(
        &self,
        library: &FabricLibrary,
        cancellation: &CancellationToken,
    ) -> Result<DownloadRequest> {
        let relative = maven_path(&library.name)?;
        let relative_url = relative.to_string_lossy().replace('\\', "/");
        let url =
            library
                .url
                .join(&relative_url)
                .map_err(|error| DomainError::IntegrityFailure {
                    artifact: library.name.clone(),
                    reason: error.to_string(),
                })?;
        let expected_hash = if let Some(value) = &library.sha256 {
            validate_hash(value, 64)?;
            ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value: value.clone(),
            }
        } else if let Some(value) = &library.sha1 {
            validate_hash(value, 40)?;
            ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: value.clone(),
            }
        } else {
            ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: self.sidecar_sha1(&url, cancellation).await?,
            }
        };
        Ok(DownloadRequest {
            url,
            destination: self.libraries_root.join(relative),
            expected_size: library.size,
            expected_hash: Some(expected_hash),
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        })
    }

    async fn sidecar_sha1(
        &self,
        artifact_url: &Url,
        cancellation: &CancellationToken,
    ) -> Result<String> {
        let url = Url::parse(&format!("{artifact_url}.sha1"))
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        let response = send_with_retry(self.client.current().get(url), cancellation)
            .await
            .map_err(|error| match error {
                SendError::Cancelled => DomainError::Conflict("loader request cancelled".into()),
                SendError::Failed(error) => {
                    DomainError::ExternalServiceUnavailable(error.to_string())
                }
            })?;
        let text = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?
            .text()
            .await
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        if text.len() > 1024 {
            return Err(DomainError::IntegrityFailure {
                artifact: "loader Maven SHA-1".into(),
                reason: "sidecar response is too large".into(),
            });
        }
        let hash = text
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_string();
        validate_hash(&hash, 40)?;
        Ok(hash)
    }
}

#[async_trait]
impl LoaderProvider for FabricLoaderProvider {
    fn loader_type(&self) -> LoaderType {
        self.flavor.loader_type
    }

    async fn versions(
        &self,
        minecraft_version: &str,
        cancellation: CancellationToken,
    ) -> Result<Vec<LoaderVersion>> {
        let entries: Vec<FabricVersionEntry> = self
            .get_json(&["versions", "loader", minecraft_version], &cancellation)
            .await?;
        let mut versions = entries
            .into_iter()
            .map(|entry| {
                // Quilt omits the flag; its prereleases carry a suffix such as `-beta.3`.
                let stable = entry
                    .loader
                    .stable
                    .unwrap_or_else(|| !entry.loader.version.contains('-'));
                LoaderVersion {
                    version: entry.loader.version,
                    stable,
                }
            })
            .collect::<Vec<_>>();
        // Quilt lists builds in no particular order; newest first, releases before prereleases.
        versions.sort_by(|left, right| {
            version_numbers(&right.version)
                .cmp(&version_numbers(&left.version))
                .then(right.stable.cmp(&left.stable))
        });
        Ok(versions)
    }

    async fn game_versions(&self, cancellation: CancellationToken) -> Result<Vec<String>> {
        let entries: Vec<GameVersionEntry> =
            self.get_json(&["versions", "game"], &cancellation).await?;
        Ok(entries
            .into_iter()
            .filter(|entry| entry.stable)
            .map(|entry| entry.version)
            .collect())
    }

    async fn install(
        &self,
        request: &LoaderInstallRequest,
        cancellation: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        let loader_version =
            request
                .loader_version
                .as_deref()
                .ok_or_else(|| DomainError::InvalidInput {
                    field: "loaderVersion",
                    reason: "the loader requires an explicit version".into(),
                })?;
        let (profile, requests) = self
            .profile(&request.minecraft_version, loader_version, &cancellation)
            .await?;
        self.downloads.plan(requests.len());
        let downloads = self.downloads.clone();
        let token = cancellation.clone();
        let libraries = stream::iter(requests)
            .map(move |request| {
                let downloads = downloads.clone();
                let token = token.clone();
                async move { downloads.download(&request, token).await }
            })
            .buffer_unordered(8)
            .try_collect()
            .await?;
        Ok(LoaderLaunchMetadata {
            main_class: Some(profile.main_class),
            libraries,
            jvm_args: profile.jvm_args,
            game_args: profile.game_args,
        })
    }
}

/// What a launch needs from one loader build, with every library hash already resolved.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedProfile {
    main_class: String,
    #[serde(default)]
    game_args: Vec<String>,
    #[serde(default)]
    jvm_args: Vec<String>,
    libraries: Vec<SavedLibrary>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedLibrary {
    url: Url,
    /// Relative to the shared libraries folder, with `/` separators.
    path: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

impl SavedProfile {
    /// The saved file is read back as untrusted: paths must stay inside the libraries
    /// folder and every library needs a well-formed hash.
    fn requests(&self, libraries_root: &Path) -> Result<Vec<DownloadRequest>> {
        if self.main_class.trim().is_empty() {
            return Err(DomainError::IntegrityFailure {
                artifact: "saved loader profile".into(),
                reason: "main class is missing".into(),
            });
        }
        self.libraries
            .iter()
            .map(|library| library.request(libraries_root))
            .collect()
    }
}

impl SavedLibrary {
    fn from_request(request: &DownloadRequest, libraries_root: &Path) -> Result<Self> {
        let path = request
            .destination
            .strip_prefix(libraries_root)
            .map_err(|_| {
                DomainError::Internal("loader library is outside the libraries folder".into())
            })?
            .to_string_lossy()
            .replace('\\', "/");
        let (sha1, sha256) = match &request.expected_hash {
            Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value,
            }) => (Some(value.clone()), None),
            Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value,
            }) => (None, Some(value.clone())),
            None => (None, None),
        };
        Ok(Self {
            url: request.url.clone(),
            path,
            sha1,
            sha256,
            size: request.expected_size,
        })
    }

    fn request(&self, libraries_root: &Path) -> Result<DownloadRequest> {
        let expected_hash = if let Some(value) = &self.sha256 {
            validate_hash(value, 64)?;
            ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value: value.clone(),
            }
        } else if let Some(value) = &self.sha1 {
            validate_hash(value, 40)?;
            ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: value.clone(),
            }
        } else {
            return Err(DomainError::IntegrityFailure {
                artifact: self.path.clone(),
                reason: "saved loader library has no hash".into(),
            });
        };
        Ok(DownloadRequest {
            url: self.url.clone(),
            destination: libraries_root.join(safe_relative(&self.path)?),
            expected_size: self.size,
            expected_hash: Some(expected_hash),
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        })
    }
}

async fn read_saved_profile(path: &Path) -> Option<SavedProfile> {
    let bytes = tokio::fs::read(path).await.ok()?;
    if bytes.len() > MAX_META_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// Written beside and then moved into place, so an interrupted write never leaves half a profile.
async fn write_saved_profile(path: &Path, profile: &SavedProfile) -> std::io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| std::io::Error::other("profile path has no folder"))?;
    tokio::fs::create_dir_all(parent).await?;
    let json = serde_json::to_vec_pretty(profile).map_err(std::io::Error::other)?;
    let partial = path.with_extension("json.part");
    tokio::fs::write(&partial, json).await?;
    tokio::fs::rename(&partial, path).await
}

#[derive(Debug, Deserialize)]
struct FabricVersionEntry {
    loader: FabricLoaderVersion,
}

#[derive(Debug, Deserialize)]
struct FabricLoaderVersion {
    version: String,
    #[serde(default)]
    stable: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct GameVersionEntry {
    version: String,
    #[serde(default)]
    stable: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FabricProfile {
    inherits_from: String,
    main_class: String,
    #[serde(default)]
    arguments: FabricArguments,
    #[serde(default)]
    libraries: Vec<FabricLibrary>,
}

#[derive(Debug, Default, Deserialize)]
struct FabricArguments {
    #[serde(default)]
    game: Vec<String>,
    #[serde(default)]
    jvm: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct FabricLibrary {
    name: String,
    url: Url,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha256: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

pub(crate) fn maven_path(coordinate: &str) -> Result<PathBuf> {
    let parts: Vec<_> = coordinate.split(':').collect();
    if !(3..=4).contains(&parts.len())
        || parts.iter().any(|part| {
            part.is_empty() || *part == "." || *part == ".." || part.contains(['/', '\\'])
        })
    {
        return Err(DomainError::IntegrityFailure {
            artifact: coordinate.into(),
            reason: "invalid Maven coordinate".into(),
        });
    }
    let group = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts
        .get(3)
        .map_or(String::new(), |value| format!("-{value}"));
    Ok(Path::new(&group)
        .join(artifact)
        .join(version)
        .join(format!("{artifact}-{version}{classifier}.jar")))
}

/// `1.20.1` → `[1, 20, 1]`, `47.4.28-beta` → `[47, 4, 28]`, so versions compare numerically.
pub(crate) fn version_numbers(version: &str) -> Vec<u32> {
    version
        .split(['-', '+'])
        .next()
        .unwrap_or_default()
        .split('.')
        .map_while(|part| part.parse().ok())
        .collect()
}

pub(crate) fn validate_hash(value: &str, expected_length: usize) -> Result<()> {
    if value.len() == expected_length && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(DomainError::IntegrityFailure {
            artifact: "loader library hash".into(),
            reason: "hash has an invalid format".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_coordinates_become_safe_shared_library_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.16.10").unwrap(),
            PathBuf::from("net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar")
        );
        assert!(maven_path("net.fabricmc:../escape:1").is_err());
        assert!(maven_path("broken").is_err());
    }

    #[test]
    fn profile_requires_matching_inheritance() {
        let profile: FabricProfile = serde_json::from_str(
            r#"{
                "inheritsFrom":"1.21.1",
                "mainClass":"net.fabricmc.loader.impl.launch.knot.KnotClient",
                "arguments":{"game":[],"jvm":[]},
                "libraries":[]
            }"#,
        )
        .unwrap();
        assert_eq!(profile.inherits_from, "1.21.1");
        assert!(profile.main_class.ends_with("KnotClient"));
    }

    /// Hands back each destination as if the file were already on disk.
    struct LocalFiles(std::sync::Mutex<Vec<PathBuf>>);

    #[async_trait]
    impl DownloadManager for LocalFiles {
        async fn download(
            &self,
            request: &DownloadRequest,
            _: CancellationToken,
        ) -> Result<PathBuf> {
            self.0.lock().unwrap().push(request.destination.clone());
            Ok(request.destination.clone())
        }
    }

    fn install_request(loader_version: &str) -> LoaderInstallRequest {
        LoaderInstallRequest {
            minecraft_version: "1.20.1".into(),
            loader_version: Some(loader_version.into()),
            instance_directory: PathBuf::from("unused"),
            java_executable: None,
        }
    }

    #[tokio::test]
    async fn saved_profile_starts_the_game_without_the_network() {
        let temp = tempfile::tempdir().unwrap();
        let libraries = temp.path().join("libraries");
        let saved = libraries.join("chelauncher-profiles/quilt/1.20.1-0.26.4.json");
        std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
        std::fs::write(
            &saved,
            format!(
                r#"{{"mainClass":"org.quiltmc.loader.impl.launch.knot.KnotClient","gameArgs":[],"jvmArgs":["-Dx=1"],
                   "libraries":[{{"url":"https://maven.quiltmc.org/repository/release/org/quiltmc/quilt-loader/0.26.4/quilt-loader-0.26.4.jar",
                   "path":"org/quiltmc/quilt-loader/0.26.4/quilt-loader-0.26.4.jar","sha1":"{}"}}]}}"#,
                "a".repeat(40)
            ),
        )
        .unwrap();
        let downloads = Arc::new(LocalFiles(std::sync::Mutex::new(Vec::new())));
        // The meta host is never reached: a request to it would fail this offline test.
        let mut quilt = FabricLoaderProvider::quilt(downloads.clone(), libraries.clone()).unwrap();
        quilt.flavor.meta_base = "https://unreachable.invalid/";

        let metadata = quilt
            .install(&install_request("0.26.4"), CancellationToken::new())
            .await
            .unwrap();

        assert_eq!(
            metadata.main_class.as_deref(),
            Some("org.quiltmc.loader.impl.launch.knot.KnotClient")
        );
        assert_eq!(metadata.jvm_args, vec!["-Dx=1".to_string()]);
        assert_eq!(
            downloads.0.lock().unwrap().as_slice(),
            [libraries.join("org/quiltmc/quilt-loader/0.26.4/quilt-loader-0.26.4.jar")]
        );
    }

    #[test]
    fn saved_libraries_round_trip_and_stay_inside_the_libraries_folder() {
        let root = PathBuf::from("libraries");
        let request = DownloadRequest {
            url: Url::parse("https://maven.fabricmc.net/net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar").unwrap(),
            destination: root.join("net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar"),
            expected_size: Some(10),
            expected_hash: Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value: "b".repeat(64),
            }),
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        };
        let saved = SavedLibrary::from_request(&request, &root).unwrap();
        assert_eq!(
            saved.path,
            "net/fabricmc/fabric-loader/0.16.10/fabric-loader-0.16.10.jar"
        );
        assert!(saved.request(&root).unwrap() == request);

        let escaping = SavedLibrary {
            path: "../escape.jar".into(),
            ..saved
        };
        assert!(escaping.request(&root).is_err());
        let unhashed = SavedLibrary {
            sha256: None,
            path: "a/b.jar".into(),
            ..escaping
        };
        assert!(unhashed.request(&root).is_err());
    }

    #[test]
    fn unsafe_versions_never_name_a_profile_file() {
        let quilt = FabricLoaderProvider::quilt(
            Arc::new(LocalFiles(std::sync::Mutex::new(Vec::new()))),
            PathBuf::from("libraries"),
        )
        .unwrap();
        assert!(quilt.saved_profile_path("1.20.1", "../../evil").is_err());
        assert!(quilt.saved_profile_path("1.20.1", "0.26.4").is_ok());
    }

    #[tokio::test]
    #[ignore = "needs network access to meta.quiltmc.org"]
    async fn live_quilt_versions() {
        struct NoDownloads;
        #[async_trait]
        impl DownloadManager for NoDownloads {
            async fn download(&self, _: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
                unreachable!()
            }
        }
        let quilt =
            FabricLoaderProvider::quilt(Arc::new(NoDownloads), PathBuf::from("unused")).unwrap();
        assert!(
            quilt
                .game_versions(CancellationToken::new())
                .await
                .unwrap()
                .contains(&"1.20.1".to_string())
        );
        assert!(
            quilt
                .versions("1.20.1", CancellationToken::new())
                .await
                .unwrap()
                .iter()
                .any(|version| version.stable)
        );
    }
}
