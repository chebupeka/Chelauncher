use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use async_trait::async_trait;
use chelauncher_domain::{
    Result,
    content::{ContentDetails, ContentFile, ContentPage, ContentProject, ContentSearchQuery},
    instance::{InstanceManifest, LoaderSpec, LoaderType},
    launch::{LaunchPlan, LaunchStage, ProcessExit},
    profile::{Profile, Session},
    settings::GlobalSettings,
    version::MinecraftVersionCatalog,
};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

#[async_trait]
pub trait ProfileRepository: Send + Sync {
    async fn list(&self) -> Result<Vec<Profile>>;
    async fn get(&self, id: Uuid) -> Result<Option<Profile>>;
    async fn save(&self, profile: &Profile) -> Result<()>;
    async fn delete(&self, id: Uuid) -> Result<()>;
}

#[async_trait]
pub trait InstanceRepository: Send + Sync {
    async fn list(&self) -> Result<Vec<InstanceManifest>>;
    async fn get(&self, id: Uuid) -> Result<Option<InstanceManifest>>;
    async fn create_atomic(&self, instance: &InstanceManifest) -> Result<()>;
    /// Publishes a fully prepared instance only after all content is available.
    async fn create_from_directory_atomic(
        &self,
        _instance: &InstanceManifest,
        _prepared: &std::path::Path,
    ) -> Result<()> {
        Err(chelauncher_domain::DomainError::Internal(
            "repository does not support prepared instances".into(),
        ))
    }
    async fn save_manifest(&self, instance: &InstanceManifest) -> Result<()>;
    async fn clone_atomic(&self, source: Uuid, clone: &InstanceManifest) -> Result<()>;
    /// Removes the instance record together with its whole folder.
    async fn delete(&self, id: Uuid) -> Result<()>;
}

#[async_trait]
pub trait SettingsRepository: Send + Sync {
    async fn load(&self) -> Result<GlobalSettings>;
    async fn save(&self, settings: &GlobalSettings) -> Result<()>;
}

#[async_trait]
pub trait AuthenticationProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn create_session(&self, profile: &Profile) -> Result<Session>;
}

#[async_trait]
pub trait MinecraftMetadataProvider: Send + Sync {
    async fn version_catalog(
        &self,
        allow_stale_cache: bool,
        cancellation: CancellationToken,
    ) -> Result<MinecraftVersionCatalog>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinecraftInstallation {
    pub version_id: String,
    pub metadata_path: PathBuf,
    pub client_jar: PathBuf,
    pub libraries: Vec<PathBuf>,
    pub libraries_root: PathBuf,
    pub natives_directory: PathBuf,
    pub assets_root: PathBuf,
    pub asset_index_name: String,
    pub legacy_assets_directory: Option<PathBuf>,
    pub map_legacy_assets_to_resources: bool,
    pub logging_config: Option<PathBuf>,
    pub main_class: String,
    pub required_java_major: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssetVerification {
    Full,
    ReuseVerified,
}

#[async_trait]
pub trait MinecraftInstaller: Send + Sync {
    async fn install(
        &self,
        version_id: &str,
        assets: AssetVerification,
        cancellation: CancellationToken,
    ) -> Result<MinecraftInstallation>;
}

#[async_trait]
pub trait InstanceAssetManager: Send + Sync {
    async fn prepare(
        &self,
        installation: &MinecraftInstallation,
        game_directory: &std::path::Path,
        cancellation: CancellationToken,
    ) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoaderVersion {
    pub version: String,
    pub stable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderInstallRequest {
    pub minecraft_version: String,
    pub loader_version: Option<String>,
    pub instance_directory: PathBuf,
    /// Java chosen for this game; loaders with their own installer run it with this runtime.
    pub java_executable: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoaderLaunchMetadata {
    pub main_class: Option<String>,
    pub libraries: Vec<PathBuf>,
    pub jvm_args: Vec<String>,
    pub game_args: Vec<String>,
}

#[async_trait]
pub trait LoaderProvider: Send + Sync {
    fn loader_type(&self) -> LoaderType;
    async fn versions(
        &self,
        minecraft_version: &str,
        cancellation: CancellationToken,
    ) -> Result<Vec<LoaderVersion>>;
    async fn install(
        &self,
        request: &LoaderInstallRequest,
        cancellation: CancellationToken,
    ) -> Result<LoaderLaunchMetadata>;

    /// Minecraft versions this loader has builds for, used to fill version lists.
    async fn game_versions(&self, _cancellation: CancellationToken) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

pub trait LoaderRegistry: Send + Sync {
    fn provider(&self, loader_type: LoaderType) -> Result<Arc<dyn LoaderProvider>>;
}

#[async_trait]
pub trait ContentProvider: Send + Sync {
    fn id(&self) -> &'static str;
    async fn search(
        &self,
        query: &ContentSearchQuery,
        cancellation: CancellationToken,
    ) -> Result<ContentPage<ContentProject>>;
    async fn project(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentProject>;
    /// The project page: full description, screenshots and supported versions.
    async fn details(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentDetails> {
        let project = self.project(project_id, cancellation).await?;
        Ok(ContentDetails {
            description_html: String::new(),
            project,
            authors: Vec::new(),
            categories: Vec::new(),
            gallery: Vec::new(),
            minecraft_versions: Vec::new(),
            loaders: Vec::new(),
            updated_at: None,
        })
    }
    async fn files(
        &self,
        project_id: &str,
        minecraft_version: Option<&str>,
        loader: Option<LoaderType>,
        cancellation: CancellationToken,
    ) -> Result<Vec<ContentFile>>;
    async fn file(
        &self,
        project_id: &str,
        file_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentFile>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyCandidate {
    pub project_id: String,
    pub selected_file: ContentFile,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyPlan {
    pub ordered: Vec<DependencyCandidate>,
    pub already_satisfied: Vec<String>,
}

#[async_trait]
pub trait DependencyResolver: Send + Sync {
    async fn resolve_required(
        &self,
        roots: &[ContentFile],
        installed_project_ids: &[String],
        minecraft_version: &str,
        loader: LoaderType,
        cancellation: CancellationToken,
    ) -> Result<DependencyPlan>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HashAlgorithm {
    Sha1,
    Sha256,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedHash {
    pub algorithm: HashAlgorithm,
    pub value: String,
}

#[derive(Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    pub url: Url,
    pub destination: PathBuf,
    pub expected_size: Option<u64>,
    pub expected_hash: Option<ExpectedHash>,
    pub headers: BTreeMap<String, String>,
    pub sensitive_header_names: Vec<String>,
}

impl std::fmt::Debug for DownloadRequest {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let headers = self
            .headers
            .iter()
            .map(|(name, value)| {
                let value = if self
                    .sensitive_header_names
                    .iter()
                    .any(|sensitive| sensitive.eq_ignore_ascii_case(name))
                {
                    "[REDACTED]"
                } else {
                    value.as_str()
                };
                (name.as_str(), value)
            })
            .collect::<BTreeMap<_, _>>();
        formatter
            .debug_struct("DownloadRequest")
            .field("url", &self.url)
            .field("destination", &self.destination)
            .field("expected_size", &self.expected_size)
            .field("expected_hash", &self.expected_hash)
            .field("headers", &headers)
            .field("sensitive_header_names", &self.sensitive_header_names)
            .finish()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
}

#[async_trait]
pub trait DownloadManager: Send + Sync {
    async fn download(
        &self,
        request: &DownloadRequest,
        cancellation: CancellationToken,
    ) -> Result<PathBuf>;

    /// Announces a batch so progress can be shown as a share of known files.
    fn plan(&self, _files: usize) {}
}

/// Shared download counters the UI reads while the game is being prepared.
#[derive(Debug, Default)]
pub struct DownloadActivity {
    counters: std::sync::Mutex<DownloadCounters>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadCounters {
    pub files_planned: u64,
    pub files_done: u64,
    /// Grows for the whole session so the UI can compute speed from differences.
    pub bytes_received: u64,
}

impl DownloadActivity {
    pub fn plan(&self, files: usize) {
        self.update(|counters| counters.files_planned += files as u64);
    }

    pub fn received(&self, bytes: u64) {
        self.update(|counters| counters.bytes_received += bytes);
    }

    pub fn file_done(&self) {
        self.update(|counters| {
            counters.files_done += 1;
            // Single unannounced downloads still count as a planned file.
            counters.files_planned = counters.files_planned.max(counters.files_done);
        });
    }

    /// Starts a new share for the next stage while keeping the byte total.
    pub fn reset_files(&self) {
        self.update(|counters| {
            counters.files_planned = 0;
            counters.files_done = 0;
        });
    }

    pub fn snapshot(&self) -> DownloadCounters {
        *self
            .counters
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut DownloadCounters)) {
        change(
            &mut self
                .counters
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
    }
}

/// Receives the current step of game preparation.
pub trait LaunchProgress: Send + Sync {
    fn stage(&self, stage: LaunchStage);
}

#[derive(Debug, Default, Clone, Copy)]
pub struct SilentLaunchProgress;

impl LaunchProgress for SilentLaunchProgress {
    fn stage(&self, _stage: LaunchStage) {}
}

#[async_trait]
pub trait ArchiveExtractor: Send + Sync {
    async fn extract_zip(
        &self,
        archive: &std::path::Path,
        destination: &std::path::Path,
        excluded_prefixes: &[String],
        cancellation: CancellationToken,
    ) -> Result<()>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntime {
    pub executable: PathBuf,
    pub major_version: u16,
    pub managed: bool,
    pub tested_profile: chelauncher_domain::settings::JvmProfile,
}

/// What a game needs from Java.
#[derive(Debug, Clone, Copy)]
pub struct JavaRequirement<'a> {
    /// `javaVersion.majorVersion` of the Minecraft version.
    pub major: u16,
    pub minecraft_version: &'a str,
    /// Some loader builds only start on particular Java updates.
    pub loader: &'a LoaderSpec,
    /// Only normal optimized starts may reuse a probe of an unchanged managed Java.
    pub probe_profile: Option<chelauncher_domain::settings::JvmProfile>,
}

#[async_trait]
pub trait JavaRuntimeManager: Send + Sync {
    async fn resolve(
        &self,
        requirement: JavaRequirement<'_>,
        custom_executable: Option<&str>,
        cancellation: CancellationToken,
    ) -> Result<JavaRuntime>;
}

#[async_trait]
pub trait LaunchPlanner: Send + Sync {
    async fn create_plan(&self, request: LaunchRequest<'_>) -> Result<LaunchPlan>;
}

#[derive(Debug, Clone, Copy)]
pub struct LaunchRequest<'a> {
    pub instance: &'a InstanceManifest,
    pub session: &'a Session,
    pub java: &'a JavaRuntime,
    pub memory_mib: u32,
    pub vanilla_mode: chelauncher_domain::settings::VanillaMode,
    pub measure_vanilla: bool,
    pub installation: &'a MinecraftInstallation,
    pub loader: &'a LoaderLaunchMetadata,
    pub game_directory: &'a std::path::Path,
}

#[async_trait]
pub trait ProcessRunner: Send + Sync {
    async fn run(&self, plan: &LaunchPlan, cancellation: CancellationToken) -> Result<ProcessExit>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeRequirement {
    pub component_id: String,
    pub minecraft_version: String,
    pub loader: LoaderSpec,
}

#[async_trait]
pub trait RuntimeComponentManager: Send + Sync {
    async fn ensure(
        &self,
        requirement: &RuntimeRequirement,
        cancellation: CancellationToken,
    ) -> Result<Vec<PathBuf>>;
}
