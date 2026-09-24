use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use async_trait::async_trait;
use chelauncher_domain::{
    Result,
    content::{ContentFile, ContentPage, ContentProject, ContentSearchQuery},
    instance::{InstanceManifest, LoaderSpec, LoaderType},
    launch::{LaunchPlan, ProcessExit},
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
    async fn save_manifest(&self, instance: &InstanceManifest) -> Result<()>;
    async fn clone_atomic(&self, source: Uuid, clone: &InstanceManifest) -> Result<()>;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRequest {
    pub url: Url,
    pub destination: PathBuf,
    pub expected_size: Option<u64>,
    pub expected_hash: Option<ExpectedHash>,
    pub headers: BTreeMap<String, String>,
    pub sensitive_header_names: Vec<String>,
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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntime {
    pub executable: PathBuf,
    pub major_version: u16,
    pub managed: bool,
}

#[async_trait]
pub trait JavaRuntimeManager: Send + Sync {
    async fn resolve(
        &self,
        required_major: u16,
        custom_executable: Option<&str>,
        cancellation: CancellationToken,
    ) -> Result<JavaRuntime>;
}

#[async_trait]
pub trait LaunchPlanner: Send + Sync {
    async fn create_plan(
        &self,
        instance: &InstanceManifest,
        session: &Session,
        java: &JavaRuntime,
        memory_mib: u32,
    ) -> Result<LaunchPlan>;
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
