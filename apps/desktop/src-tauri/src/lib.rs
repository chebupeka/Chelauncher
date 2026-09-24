use std::sync::Arc;

use chelauncher_content::{CurseForgeApiKey, CurseForgeProvider};
use chelauncher_core::{
    ContentProvider, CreateInstanceRequest, InstanceService, MinecraftMetadataProvider,
    ProfileService,
};
use chelauncher_domain::{
    DomainError,
    content::{ContentFile, ContentPage, ContentProject, ContentSearchQuery},
    instance::{InstanceManifest, InstanceOrigin, LoaderSpec, LoaderType},
    profile::Profile,
    version::MinecraftVersionSummary,
};
use chelauncher_minecraft::OfficialMinecraftMetadataProvider;
use chelauncher_platform::AppPaths;
use chelauncher_storage::SqliteStore;
use serde::Serialize;
use tauri::State;
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
struct AppState {
    profiles: ProfileService,
    instances: InstanceService,
    minecraft: Arc<dyn MinecraftMetadataProvider>,
    curseforge: Option<Arc<dyn ContentProvider>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CommandError {
    code: String,
    message_key: String,
    technical_details: String,
}

impl From<chelauncher_domain::DomainError> for CommandError {
    fn from(error: chelauncher_domain::DomainError) -> Self {
        Self {
            code: format!("{:?}", error.code()),
            message_key: error.user_message_key().into(),
            technical_details: error.to_string(),
        }
    }
}

#[tauri::command]
async fn list_profiles(state: State<'_, AppState>) -> Result<Vec<Profile>, CommandError> {
    state.profiles.list().await.map_err(Into::into)
}

#[tauri::command]
async fn create_offline_profile(
    state: State<'_, AppState>,
    nickname: String,
) -> Result<Profile, CommandError> {
    state
        .profiles
        .create_offline(nickname)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn list_instances(state: State<'_, AppState>) -> Result<Vec<InstanceManifest>, CommandError> {
    state.instances.list().await.map_err(Into::into)
}

#[tauri::command]
async fn create_vanilla_instance(
    state: State<'_, AppState>,
    display_name: String,
    directory_name: String,
    minecraft_version: String,
) -> Result<InstanceManifest, CommandError> {
    state
        .instances
        .create(CreateInstanceRequest {
            display_name,
            directory_name,
            minecraft_version,
            loader: LoaderSpec::vanilla(),
            origin: InstanceOrigin::Local,
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn list_minecraft_versions(
    state: State<'_, AppState>,
) -> Result<Vec<MinecraftVersionSummary>, CommandError> {
    state
        .minecraft
        .version_catalog(true, CancellationToken::new())
        .await
        .map(|catalog| catalog.versions)
        .map_err(Into::into)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn curseforge_configured(state: State<'_, AppState>) -> bool {
    state.curseforge.is_some()
}

#[tauri::command]
async fn search_curseforge(
    state: State<'_, AppState>,
    query: ContentSearchQuery,
) -> Result<ContentPage<ContentProject>, CommandError> {
    let provider = state
        .curseforge
        .as_ref()
        .ok_or(DomainError::AuthenticationRequired("CurseForge"))?;
    provider
        .search(&query, CancellationToken::new())
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn list_curseforge_files(
    state: State<'_, AppState>,
    project_id: String,
    minecraft_version: Option<String>,
    loader: Option<LoaderType>,
) -> Result<Vec<ContentFile>, CommandError> {
    let provider = state
        .curseforge
        .as_ref()
        .ok_or(DomainError::AuthenticationRequired("CurseForge"))?;
    provider
        .files(
            &project_id,
            minecraft_version.as_deref(),
            loader,
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

/// Starts the desktop application and composes all infrastructure adapters.
///
/// # Panics
///
/// Panics during startup when the operating system has no application-data
/// directory, local state cannot be initialized, or Tauri cannot create its
/// main window. Runtime/domain failures are returned to the UI as typed errors.
pub fn run() {
    let paths = AppPaths::discover().expect("application data path must be available");
    let state = tauri::async_runtime::block_on(async {
        paths.ensure_layout().await?;
        let store =
            Arc::new(SqliteStore::open(paths.database.clone(), paths.instances.clone()).await?);
        let minecraft = Arc::new(OfficialMinecraftMetadataProvider::new(
            paths.cache.join("metadata/version_manifest_v2.json"),
        )?);
        let curseforge = std::env::var("CHELAUNCHER_CURSEFORGE_API_KEY")
            .ok()
            .and_then(|value| CurseForgeApiKey::new(value).ok())
            .and_then(|key| CurseForgeProvider::new(key).ok())
            .map(|provider| Arc::new(provider) as Arc<dyn ContentProvider>);
        Ok::<AppState, chelauncher_domain::DomainError>(AppState {
            profiles: ProfileService::new(store.clone()),
            instances: InstanceService::new(store, minecraft.clone()),
            minecraft,
            curseforge,
        })
    })
    .expect("launcher core initialization failed");

    tauri::Builder::default()
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            list_profiles,
            create_offline_profile,
            list_instances,
            create_vanilla_instance,
            list_minecraft_versions,
            curseforge_configured,
            search_curseforge,
            list_curseforge_files,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Chelauncher");
}
