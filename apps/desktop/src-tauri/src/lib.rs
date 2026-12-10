mod launch_status;
mod skin_server;
mod skins;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

use chelauncher_content::{
    AiModel, AssetRequest, BOOST_EXTRAS, BOOST_MODS, BoostMod, BoostOptions, BoostReport,
    ContentSources, CurseForgeConnection, CurseForgeInstaller, GeneratedModpack, ModUpdateReport,
    ModpackGenerator, ModpackRequest, ModrinthProvider, OpenRouterClient, RenderEngine,
    render_engines,
};
use chelauncher_core::{
    ContentProvider, CreateInstanceRequest, InstanceService, LaunchOptions, LaunchService,
    LaunchServiceDependencies, LoaderProvider, LoaderRegistry, LoaderVersion,
    MinecraftMetadataProvider, OfflineAuthenticationProvider, ProfileService, SettingsService,
};
use chelauncher_domain::{
    DomainError,
    content::{ContentDetails, ContentFile, ContentPage, ContentProject, ContentSearchQuery},
    instance::{InstanceManifest, InstanceOrigin, InstanceState, LoaderSpec, LoaderType},
    launch::{LaunchPlan, ProcessExit},
    profile::{Profile, SkinModel},
    settings::{GlobalSettings, recommended_memory_mib},
    version::MinecraftVersionSummary,
};
use chelauncher_minecraft::{
    AuthlibInjector, CachedLoaderProvider, FabricLoaderProvider, ForgeLoaderProvider,
    MetadataCache, MinecraftDirectories, MinecraftInstanceAssetManager,
    OfficialMinecraftMetadataProvider, StaticLoaderRegistry, TemurinJavaRuntimeManager,
    VanillaLaunchPlanner, VanillaLoaderProvider, VanillaMinecraftInstaller,
    installed::{self, InstalledVersion},
};
use chelauncher_platform::{
    AppPaths, ConnectionProbe, HttpDownloadManager, SafeZipExtractor, TokioProcessRunner,
};
use chelauncher_storage::SqliteStore;
use launch_status::{LaunchProgressView, LaunchStatus};
use serde::Serialize;
use skin_server::{Player, SkinKey, SkinServer};
use tauri::{Manager, State};
use tokio_util::sync::CancellationToken;

include!(concat!(env!("OUT_DIR"), "/bundled_curseforge_api_key.rs"));
include!(concat!(env!("OUT_DIR"), "/bundled_openrouter_api_key.rs"));

#[derive(Clone)]
struct AppState {
    profiles: ProfileService,
    instances: InstanceService,
    launch: LaunchService,
    loaders: Arc<dyn LoaderRegistry>,
    settings: SettingsService,
    minecraft: Arc<dyn MinecraftMetadataProvider>,
    curseforge: Arc<CurseForgeConnection>,
    content_installer: CurseForgeInstaller,
    /// `CurseForge` and Modrinth together; each fills the other's gaps.
    sources: ContentSources,
    modpack_generator: Option<ModpackGenerator>,
    openrouter: Option<Arc<OpenRouterClient>>,
    generation: Arc<std::sync::Mutex<Option<CancellationToken>>>,
    game_operation: Arc<tokio::sync::RwLock<()>>,
    launch_status: Arc<LaunchStatus>,
    physical_memory_mib: Arc<OnceLock<u64>>,
    authlib_injector: AuthlibInjector,
    /// Made on the first vanilla launch with a skin; creating an RSA key takes a moment.
    skin_key: Arc<tokio::sync::OnceCell<Arc<SkinKey>>>,
    connection: ConnectionProbe,
    paths: AppPaths,
}

impl AppState {
    fn skins_directory(&self) -> PathBuf {
        self.paths.profiles.join("skins")
    }

    /// Where official versions keep their saves when started without a pack.
    fn quick_launch_directory(&self) -> PathBuf {
        quick_launch_directory(&self.paths)
    }

    /// Installs and mod changes share the read side: many at once, never during a game.
    fn content_guard(&self) -> Result<tokio::sync::RwLockReadGuard<'_, ()>, CommandError> {
        self.game_operation
            .try_read()
            .map_err(|_| DomainError::Conflict("Дождитесь завершения игры.".into()).into())
    }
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
async fn create_instance(
    state: State<'_, AppState>,
    display_name: String,
    directory_name: String,
    minecraft_version: String,
    loader_type: LoaderType,
    loader_version: Option<String>,
) -> Result<InstanceManifest, CommandError> {
    state
        .instances
        .create(CreateInstanceRequest {
            display_name,
            directory_name,
            minecraft_version,
            loader: LoaderSpec {
                loader_type,
                version: loader_version,
            },
            origin: InstanceOrigin::Local,
        })
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn delete_instance(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
) -> Result<(), CommandError> {
    // Nothing may read or write the pack's files while its folder disappears.
    let _guard = state
        .game_operation
        .try_write()
        .map_err(|_| DomainError::Conflict("Дождитесь завершения игры или установки.".into()))?;
    state
        .instances
        .delete(instance_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn list_loader_versions(
    state: State<'_, AppState>,
    minecraft_version: String,
    loader_type: LoaderType,
) -> Result<Vec<LoaderVersion>, CommandError> {
    state
        .loaders
        .provider(loader_type)?
        .versions(&minecraft_version, CancellationToken::new())
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn launch_instance(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    profile_id: uuid::Uuid,
) -> Result<ProcessExit, CommandError> {
    let _guard = state
        .game_operation
        .try_write()
        .map_err(|_| DomainError::Conflict("Дождитесь завершения игры или установки.".into()))?;
    let cancellation = state.launch_status.begin();
    let result = async {
        let plan = state
            .launch
            .prepare(instance_id, profile_id, cancellation.clone())
            .await;
        let mut plan = cancelled_as_message(plan, &cancellation)?;
        let instance = state.instances.get(instance_id).await?;
        prepare_menu_mod(
            &plan,
            &instance.minecraft_version,
            instance.loader.loader_type,
        )
        .await;
        let _skin_server = prepare_skin(
            &state,
            profile_id,
            &mut plan,
            &instance.minecraft_version,
            instance.loader.loader_type,
            &cancellation,
        )
        .await?;
        run_with_hidden_launcher(&app, &state, &plan).await
    }
    .await;
    state.launch_status.finish();
    result
}

#[tauri::command]
async fn launch_version(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    minecraft_version: String,
    loader_type: Option<LoaderType>,
    profile_id: uuid::Uuid,
) -> Result<ProcessExit, CommandError> {
    let _guard = state
        .game_operation
        .try_write()
        .map_err(|_| DomainError::Conflict("Дождитесь завершения игры или установки.".into()))?;
    let cancellation = state.launch_status.begin();
    let loader_type = loader_type.unwrap_or(LoaderType::Vanilla);
    let result = async {
        let plan = state
            .launch
            .prepare_version(
                minecraft_version.clone(),
                loader_type,
                profile_id,
                cancellation.clone(),
            )
            .await;
        let mut plan = cancelled_as_message(plan, &cancellation)?;
        prepare_menu_mod(&plan, &minecraft_version, loader_type).await;
        let _skin_server = prepare_skin(
            &state,
            profile_id,
            &mut plan,
            &minecraft_version,
            loader_type,
            &cancellation,
        )
        .await?;
        run_with_hidden_launcher(&app, &state, &plan).await
    }
    .await;
    state.launch_status.finish();
    result
}

fn cancelled_as_message(
    plan: chelauncher_domain::Result<LaunchPlan>,
    cancellation: &CancellationToken,
) -> Result<LaunchPlan, CommandError> {
    plan.map_err(|error| {
        if cancellation.is_cancelled() {
            DomainError::Conflict("Запуск отменён.".into()).into()
        } else {
            error.into()
        }
    })
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn cancel_launch(state: State<'_, AppState>) {
    state.launch_status.cancel();
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn launch_progress(state: State<'_, AppState>) -> LaunchProgressView {
    state.launch_status.view()
}

/// Brings the menu themes mod into a modded game. The themes are cosmetic, so a failure
/// only leaves the vanilla menu and never stops the launch.
async fn prepare_menu_mod(plan: &LaunchPlan, minecraft_version: &str, loader_type: LoaderType) {
    let _ = chelauncher_content::ensure_menu_mod(
        &plan.working_directory,
        minecraft_version,
        loader_type,
    )
    .await;
}

/// Brings the skin mod into a modded game and puts the profile skin where it reads it;
/// a vanilla game gets the skin from a local skin server, kept running while the result lives.
/// A missing skin must never stop the game from starting, so only a cancel stops here.
async fn prepare_skin(
    state: &AppState,
    profile_id: uuid::Uuid,
    plan: &mut LaunchPlan,
    minecraft_version: &str,
    loader_type: LoaderType,
    cancellation: &CancellationToken,
) -> Result<Option<SkinServer>, CommandError> {
    // Without the network the game starts as it is; the mod comes with a later launch.
    let _ = tokio::time::timeout(
        SKIN_SETUP_TIMEOUT,
        state.content_installer.ensure_skin_mod(
            &state.sources,
            &plan.working_directory,
            minecraft_version,
            loader_type,
            cancellation.clone(),
        ),
    )
    .await;
    if cancellation.is_cancelled() {
        return Err(DomainError::Conflict("Запуск отменён.".into()).into());
    }
    let Ok(profile) = state.profiles.get(profile_id).await else {
        return Ok(None);
    };
    let _ =
        skins::place_for_game(&state.skins_directory(), &profile, &plan.working_directory).await;
    if loader_type != LoaderType::Vanilla {
        return Ok(None);
    }
    let server = tokio::time::timeout(
        SKIN_SETUP_TIMEOUT,
        serve_vanilla_skin(state, &profile, cancellation),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .flatten();
    if cancellation.is_cancelled() {
        return Err(DomainError::Conflict("Запуск отменён.".into()).into());
    }
    if let Some((server, agent)) = &server {
        plan.jvm_args.splice(0..0, server.jvm_args(agent));
    }
    Ok(server.map(|(server, _)| server))
}

const SKIN_SETUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Vanilla loads no mods, so authlib-injector points its skin lookups at a local server.
/// Without a skin of its own the game is left untouched.
async fn serve_vanilla_skin(
    state: &AppState,
    profile: &Profile,
    cancellation: &CancellationToken,
) -> chelauncher_domain::Result<Option<(SkinServer, PathBuf)>> {
    let Some(skin_id) = profile.skin_id else {
        return Ok(None);
    };
    let Some(skin) = skins::load(&state.skins_directory(), skin_id).await? else {
        return Ok(None);
    };
    let agent = state.authlib_injector.jar(cancellation.clone()).await?;
    let key = state
        .skin_key
        .get_or_try_init(|| async {
            SkinKey::load_or_create(&state.paths.profiles.join("skin-server-key.pem"))
                .await
                .map(Arc::new)
        })
        .await?
        .clone();
    let server = SkinServer::start(
        key,
        Player {
            name: profile.nickname.clone(),
            id: profile.profile_id,
            skin,
            slim: profile.skin_model == SkinModel::Slim,
            skin_id,
        },
    )
    .await?;
    Ok(Some((server, agent)))
}

/// Hides the launcher while Minecraft runs and brings it back when the game exits.
async fn run_with_hidden_launcher(
    app: &tauri::AppHandle,
    state: &AppState,
    plan: &LaunchPlan,
) -> Result<ProcessExit, CommandError> {
    let window = app.get_webview_window("main");
    // Window visibility is cosmetic; it must never block or fail the launch.
    if let Some(window) = &window {
        let _ = window.hide();
    }
    let result = state.launch.run_plan(plan, CancellationToken::new()).await;
    if let Some(window) = &window {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    result.map_err(Into::into)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemMemory {
    total_mib: Option<u64>,
    recommended_mib: Option<u32>,
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn system_memory(state: State<'_, AppState>) -> SystemMemory {
    let total = state.physical_memory_mib.get().copied();
    SystemMemory {
        total_mib: total,
        recommended_mib: total.map(recommended_memory_mib),
    }
}

#[tauri::command]
async fn set_launch_options(
    state: State<'_, AppState>,
    options: LaunchOptions,
) -> Result<GlobalSettings, CommandError> {
    state
        .settings
        .set_launch_options(options)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn open_instance_folder(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
) -> Result<(), CommandError> {
    let directory = state.launch.instance_game_directory(instance_id).await?;
    open_directory(&directory).await
}

#[tauri::command]
async fn open_version_folder(
    state: State<'_, AppState>,
    minecraft_version: String,
    loader_type: Option<LoaderType>,
) -> Result<(), CommandError> {
    let directory = state.launch.version_game_directory(
        minecraft_version,
        loader_type.unwrap_or(LoaderType::Vanilla),
    )?;
    open_directory(&directory).await
}

async fn open_directory(directory: &Path) -> Result<(), CommandError> {
    // Before the first launch the folder does not exist yet; players still expect it to open.
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))?;
    chelauncher_platform::system::reveal(directory).map_err(Into::into)
}

/// Opens a log or crash report, but only text files inside the launcher data folder.
#[tauri::command]
async fn open_log(state: State<'_, AppState>, path: PathBuf) -> Result<(), CommandError> {
    let invalid = || DomainError::InvalidInput {
        field: "path",
        reason: "only launcher logs can be opened".into(),
    };
    let file = tokio::fs::canonicalize(&path)
        .await
        .map_err(|_| invalid())?;
    let root = tokio::fs::canonicalize(&state.paths.root)
        .await
        .map_err(|error| DomainError::Io(error.to_string()))?;
    let is_text = file
        .extension()
        .is_some_and(|extension| extension == "log" || extension == "txt");
    if !file.starts_with(&root) || !is_text {
        return Err(invalid().into());
    }
    chelauncher_platform::system::reveal(&file).map_err(Into::into)
}

#[tauri::command]
async fn set_mod_enabled(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    mod_id: uuid::Uuid,
    enabled: bool,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .set_mod_enabled(instance_id, mod_id, enabled)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn remove_mod(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    mod_id: uuid::Uuid,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .remove_mod(instance_id, mod_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn update_mods(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
) -> Result<ModUpdateReport, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .update_mods(&state.sources, instance_id, CancellationToken::new())
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn install_fps_boost(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    options: Option<BoostOptions>,
) -> Result<BoostReport, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .install_fps_boost(
            &state.sources,
            instance_id,
            &options.unwrap_or_default(),
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BoostEngineView {
    id: RenderEngine,
    name: String,
    note: &'static str,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct BoostCatalog {
    engines: Vec<BoostEngineView>,
    core: &'static [BoostMod],
    extras: &'static [BoostMod],
}

/// What FPS boost offers for this loader, for the choices shown before installing.
#[tauri::command]
fn fps_boost_mods(loader_type: LoaderType) -> BoostCatalog {
    let engines = [RenderEngine::Auto, RenderEngine::Vulkan]
        .into_iter()
        .filter_map(|engine| {
            let candidates = render_engines(loader_type, engine);
            let first = candidates.first()?;
            Some(BoostEngineView {
                id: engine,
                name: candidates
                    .iter()
                    .map(|item| item.name)
                    .collect::<Vec<_>>()
                    .join(" / "),
                note: first.note,
            })
        })
        .collect();
    BoostCatalog {
        engines,
        core: BOOST_MODS,
        extras: BOOST_EXTRAS,
    }
}

#[tauri::command]
async fn search_content(
    state: State<'_, AppState>,
    query: ContentSearchQuery,
) -> Result<ContentPage<ContentProject>, CommandError> {
    state
        .sources
        .search(&query, CancellationToken::new())
        .await
        .map_err(Into::into)
}

/// The project page: full description, screenshots and supported versions.
#[tauri::command]
async fn content_details(
    state: State<'_, AppState>,
    provider: String,
    project_id: String,
) -> Result<ContentDetails, CommandError> {
    state
        .sources
        .details(&provider, &project_id, CancellationToken::new())
        .await
        .map_err(Into::into)
}

/// Links inside project descriptions open in the player's browser, not in the launcher window.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn open_link(url: String) -> Result<(), CommandError> {
    chelauncher_platform::system::open_web_page(&url).map_err(Into::into)
}

#[tauri::command]
async fn list_content_files(
    state: State<'_, AppState>,
    provider: String,
    project_id: String,
    minecraft_version: Option<String>,
    loader: Option<LoaderType>,
) -> Result<Vec<ContentFile>, CommandError> {
    state
        .sources
        .get(&provider)?
        .files(
            &project_id,
            minecraft_version.as_deref(),
            loader,
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

/// Installs a mod; without a file the newest fitting one comes from either site.
#[tauri::command]
async fn install_content_mod(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    provider: String,
    project_id: String,
    file_id: Option<String>,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .install_mod(
            &state.sources,
            instance_id,
            &provider,
            &project_id,
            file_id.as_deref(),
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

/// Resource packs, shaders and maps go into an instance or a quick-launch version folder.
#[tauri::command]
async fn install_content_asset(
    state: State<'_, AppState>,
    instance_id: Option<uuid::Uuid>,
    minecraft_version: Option<String>,
    loader_type: Option<LoaderType>,
    provider: String,
    project_id: String,
    file_id: Option<String>,
) -> Result<String, CommandError> {
    let _guard = state.content_guard()?;
    let (directory, version) = match (instance_id, minecraft_version) {
        (Some(instance_id), _) => {
            let instance = state
                .instances
                .list()
                .await?
                .into_iter()
                .find(|instance| instance.id == instance_id)
                .ok_or_else(|| DomainError::NotFound {
                    entity: "instance",
                    id: instance_id.to_string(),
                })?;
            (
                state.launch.instance_game_directory(instance_id).await?,
                instance.minecraft_version,
            )
        }
        (None, Some(version)) => (
            state.launch.version_game_directory(
                version.clone(),
                loader_type.unwrap_or(LoaderType::Vanilla),
            )?,
            version,
        ),
        (None, None) => {
            return Err(DomainError::InvalidInput {
                field: "target",
                reason: "choose an instance or a version".into(),
            }
            .into());
        }
    };
    state
        .content_installer
        .install_asset(
            &state.sources,
            &directory,
            AssetRequest {
                provider: &provider,
                project_id: &project_id,
                file_id: file_id.as_deref(),
                minecraft_version: &version,
            },
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn loader_game_versions(
    state: State<'_, AppState>,
    loader_type: LoaderType,
) -> Result<Vec<String>, CommandError> {
    state
        .loaders
        .provider(loader_type)?
        .game_versions(CancellationToken::new())
        .await
        .map_err(Into::into)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RepairReport {
    checked_mods: usize,
    downloaded_bytes: u64,
}

/// Re-checks game files, Java, the loader and mods; damaged or missing ones are downloaded again.
#[tauri::command]
async fn repair_game(
    state: State<'_, AppState>,
    instance_id: Option<uuid::Uuid>,
    minecraft_version: Option<String>,
    loader_type: Option<LoaderType>,
    profile_id: uuid::Uuid,
) -> Result<RepairReport, CommandError> {
    let _guard = state
        .game_operation
        .try_write()
        .map_err(|_| DomainError::Conflict("Дождитесь завершения игры или установки.".into()))?;
    let cancellation = state.launch_status.begin();
    let before = state.launch_status.view().bytes_received;
    let result = async {
        let checked_mods = match (instance_id, minecraft_version) {
            (Some(instance_id), _) => {
                let plan = state
                    .launch
                    .prepare(instance_id, profile_id, cancellation.clone())
                    .await;
                cancelled_as_message(plan, &cancellation)?;
                state
                    .content_installer
                    .restore_mod_files(&state.sources, instance_id, cancellation.clone())
                    .await?
            }
            (None, Some(version)) => {
                let plan = state
                    .launch
                    .prepare_version(
                        version,
                        loader_type.unwrap_or(LoaderType::Vanilla),
                        profile_id,
                        cancellation.clone(),
                    )
                    .await;
                cancelled_as_message(plan, &cancellation)?;
                0
            }
            (None, None) => {
                return Err(DomainError::InvalidInput {
                    field: "target",
                    reason: "choose an instance or a version".into(),
                }
                .into());
            }
        };
        Ok(RepairReport {
            checked_mods,
            downloaded_bytes: state.launch_status.view().bytes_received - before,
        })
    }
    .await;
    state.launch_status.finish();
    result
}

#[tauri::command]
async fn set_profile_skin(
    state: State<'_, AppState>,
    profile_id: uuid::Uuid,
    png: Vec<u8>,
    model: SkinModel,
) -> Result<Profile, CommandError> {
    let previous = state.profiles.get(profile_id).await?.skin_id;
    let skin_id = skins::save(&state.skins_directory(), &png).await?;
    let profile = state
        .profiles
        .set_skin(profile_id, Some(skin_id), model)
        .await?;
    if let Some(previous) = previous {
        let _ = tokio::fs::remove_file(skins::path(&state.skins_directory(), previous)).await;
    }
    Ok(profile)
}

/// Switches between the wide and slim arm model; without a skin of its own it picks Steve or Alex.
#[tauri::command]
async fn set_profile_skin_model(
    state: State<'_, AppState>,
    profile_id: uuid::Uuid,
    model: SkinModel,
) -> Result<Profile, CommandError> {
    let current = state.profiles.get(profile_id).await?;
    state
        .profiles
        .set_skin(profile_id, current.skin_id, model)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn clear_profile_skin(
    state: State<'_, AppState>,
    profile_id: uuid::Uuid,
) -> Result<Profile, CommandError> {
    let current = state.profiles.get(profile_id).await?;
    let profile = state
        .profiles
        .set_skin(profile_id, None, current.skin_model)
        .await?;
    if let Some(previous) = current.skin_id {
        let _ = tokio::fs::remove_file(skins::path(&state.skins_directory(), previous)).await;
    }
    Ok(profile)
}

#[tauri::command]
async fn get_profile_skin(
    state: State<'_, AppState>,
    profile_id: uuid::Uuid,
) -> Result<Option<Vec<u8>>, CommandError> {
    let profile = state.profiles.get(profile_id).await?;
    match profile.skin_id {
        Some(skin_id) => skins::load(&state.skins_directory(), skin_id)
            .await
            .map_err(Into::into),
        None => Ok(None),
    }
}

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<GlobalSettings, CommandError> {
    state.settings.get().await.map_err(Into::into)
}

#[tauri::command]
async fn set_global_memory(
    state: State<'_, AppState>,
    memory_mib: u32,
) -> Result<GlobalSettings, CommandError> {
    state
        .settings
        .set_memory(memory_mib)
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstalledGames {
    versions: Vec<InstalledVersion>,
    /// Packs whose game files are downloaded and can start without the internet.
    instance_ids: Vec<uuid::Uuid>,
}

#[tauri::command]
async fn list_installed_games(state: State<'_, AppState>) -> Result<InstalledGames, CommandError> {
    let instances = state.instances.list().await?;
    let instances_directory = state.settings.get().await?.instances_directory;
    let minecraft = state.paths.minecraft.clone();
    let quick_launch = state.quick_launch_directory();
    tauri::async_runtime::spawn_blocking(move || {
        let versions = installed::installed_versions(&minecraft, &quick_launch);
        let downloaded: HashSet<&str> = versions
            .iter()
            .filter(|version| version.loader_type == LoaderType::Vanilla)
            .map(|version| version.minecraft_version.as_str())
            .collect();
        let instance_ids = instances
            .iter()
            .filter(|instance| {
                instance.state == InstanceState::Ready
                    && downloaded.contains(instance.minecraft_version.as_str())
                    && (instance.loader.loader_type == LoaderType::Vanilla
                        || installed::has_started(
                            &instances_directory
                                .join(&instance.directory_name)
                                .join("minecraft"),
                        ))
            })
            .map(|instance| instance.id)
            .collect();
        InstalledGames {
            versions,
            instance_ids,
        }
    })
    .await
    .map_err(|error| DomainError::Internal(error.to_string()).into())
}

#[tauri::command]
async fn check_connection(state: State<'_, AppState>) -> Result<bool, CommandError> {
    Ok(state.connection.online().await)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn curseforge_configured(state: State<'_, AppState>) -> bool {
    state.curseforge.configured()
}

#[tauri::command]
async fn search_curseforge(
    state: State<'_, AppState>,
    query: ContentSearchQuery,
) -> Result<ContentPage<ContentProject>, CommandError> {
    let provider = state.curseforge.provider()?;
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
    let provider = state.curseforge.provider()?;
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

#[tauri::command]
async fn install_curseforge_mod(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    project_id: String,
    file_id: String,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .install_mod(
            &state.sources,
            instance_id,
            "curseforge",
            &project_id,
            Some(&file_id),
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn install_curseforge_modpack(
    state: State<'_, AppState>,
    project_id: String,
    file_id: String,
    display_name: String,
    directory_name: String,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.content_guard()?;
    state
        .content_installer
        .install_modpack(
            state.curseforge.provider()?,
            &project_id,
            &file_id,
            display_name,
            directory_name,
            CancellationToken::new(),
        )
        .await
        .map_err(Into::into)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn ai_configured(state: State<'_, AppState>) -> bool {
    state.modpack_generator.is_some()
}

fn ai_client(state: &AppState) -> Result<Arc<OpenRouterClient>, CommandError> {
    state
        .openrouter
        .clone()
        .ok_or_else(|| DomainError::AuthenticationRequired("OpenRouter").into())
}

#[tauri::command]
async fn list_ai_models(state: State<'_, AppState>) -> Result<Vec<AiModel>, CommandError> {
    ai_client(&state)?
        .free_models(&CancellationToken::new())
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn generate_modpack(
    state: State<'_, AppState>,
    request: ModpackRequest,
) -> Result<GeneratedModpack, CommandError> {
    let generator = state
        .modpack_generator
        .clone()
        .ok_or(DomainError::AuthenticationRequired("OpenRouter"))?;
    let catalog = state.curseforge.provider()?;
    let cancellation = CancellationToken::new();
    // A new request replaces an abandoned one instead of waiting for it.
    if let Some(previous) = state
        .generation
        .lock()
        .map_err(|_| DomainError::Internal("generation state is poisoned".into()))?
        .replace(cancellation.clone())
    {
        previous.cancel();
    }
    generator
        .generate(catalog.as_ref(), request, cancellation)
        .await
        .map_err(Into::into)
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn cancel_modpack_generation(state: State<'_, AppState>) {
    if let Ok(mut current) = state.generation.lock()
        && let Some(cancellation) = current.take()
    {
        cancellation.cancel();
    }
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn show_startup_splash(app: tauri::AppHandle) -> Result<(), String> {
    // A late image load must not reopen the splash after the launcher is ready.
    if let Some(main) = app.get_webview_window("main")
        && main.is_visible().map_err(|error| error.to_string())?
    {
        return Ok(());
    }
    if let Some(splash) = app.get_webview_window("splash") {
        splash.show().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn finish_startup(app: tauri::AppHandle) -> Result<(), String> {
    let main = app
        .get_webview_window("main")
        .ok_or("Main window is unavailable")?;
    main.show().map_err(|error| error.to_string())?;
    if let Some(splash) = app.get_webview_window("splash") {
        splash.close().map_err(|error| error.to_string())?;
    }
    // Focus is cosmetic; failing to get it must not leave the splash behind.
    let _ = main.set_focus();
    Ok(())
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
        let metadata = MetadataCache::new(paths.cache.join("metadata"), METADATA_TTL);
        let minecraft = Arc::new(OfficialMinecraftMetadataProvider::new(metadata.clone())?);
        let downloads = Arc::new(HttpDownloadManager::new()?);
        let launch_status = Arc::new(LaunchStatus::new(downloads.activity()));
        let physical_memory_mib = Arc::new(OnceLock::new());
        let extractor = Arc::new(SafeZipExtractor);
        let installer = Arc::new(VanillaMinecraftInstaller::new(
            minecraft.clone(),
            downloads.clone(),
            extractor.clone(),
            MinecraftDirectories::from_minecraft_root(&paths.minecraft),
        ));
        let loaders = loader_registry(&downloads, &paths, &metadata)?;
        let launch = LaunchService::new(LaunchServiceDependencies {
            quick_launch_directory: quick_launch_directory(&paths),
            instances: store.clone(),
            profiles: store.clone(),
            settings: store.clone(),
            authentication: Arc::new(OfflineAuthenticationProvider),
            minecraft: installer,
            instance_assets: Arc::new(MinecraftInstanceAssetManager),
            java: Arc::new(TemurinJavaRuntimeManager::new(
                paths.java.clone(),
                downloads.clone(),
                extractor.clone(),
            )?),
            loaders: loaders.clone(),
            planner: Arc::new(VanillaLaunchPlanner::new()),
            runner: Arc::new(TokioProcessRunner::new(paths.logs.clone())),
            progress: launch_status.clone(),
            physical_memory_mib: physical_memory_mib.clone(),
        });
        let curseforge = Arc::new(CurseForgeConnection::bundled(BUNDLED_CURSEFORGE_API_KEY)?);
        let openrouter = OpenRouterClient::bundled(BUNDLED_OPENROUTER_API_KEY)?.map(Arc::new);
        let sources = ContentSources::new(
            curseforge.provider().ok(),
            Arc::new(ModrinthProvider::new()?),
        );
        let authlib_injector =
            AuthlibInjector::new(paths.runtime.join("authlib-injector"), downloads.clone())?;
        let content_installer = CurseForgeInstaller::new(
            store.clone(),
            downloads,
            extractor,
            loaders.clone(),
            paths.instances.clone(),
            paths.temp.clone(),
        );
        Ok::<AppState, chelauncher_domain::DomainError>(AppState {
            profiles: ProfileService::new(store.clone()),
            instances: InstanceService::new(store.clone(), minecraft.clone(), loaders.clone()),
            launch,
            loaders,
            settings: SettingsService::new(store.clone()),
            minecraft,
            curseforge,
            content_installer,
            sources,
            modpack_generator: openrouter.clone().map(ModpackGenerator::new),
            openrouter,
            generation: Arc::new(std::sync::Mutex::new(None)),
            game_operation: Arc::new(tokio::sync::RwLock::new(())),
            launch_status,
            physical_memory_mib,
            authlib_injector,
            skin_key: Arc::new(tokio::sync::OnceCell::new()),
            connection: ConnectionProbe::new()?,
            paths: paths.clone(),
        })
    })
    .expect("launcher core initialization failed");
    detect_memory(state.physical_memory_mib.clone());
    warm_version_lists(&state);
    serve(state);
}

fn quick_launch_directory(paths: &AppPaths) -> PathBuf {
    paths.minecraft.join("play")
}

/// Saved version lists are shown at once and refreshed in the background after this long.
const METADATA_TTL: Duration = Duration::from_secs(60 * 60);

fn loader_registry(
    downloads: &Arc<HttpDownloadManager>,
    paths: &AppPaths,
    metadata: &MetadataCache,
) -> chelauncher_domain::Result<Arc<StaticLoaderRegistry>> {
    let libraries = paths.minecraft.join("libraries");
    let cached = |provider: Arc<dyn LoaderProvider>| -> Arc<dyn LoaderProvider> {
        Arc::new(CachedLoaderProvider::new(provider, metadata.clone()))
    };
    Ok(Arc::new(StaticLoaderRegistry::new(vec![
        Arc::new(VanillaLoaderProvider) as Arc<dyn LoaderProvider>,
        cached(Arc::new(FabricLoaderProvider::new(
            downloads.clone(),
            libraries.clone(),
        )?)),
        cached(Arc::new(FabricLoaderProvider::quilt(
            downloads.clone(),
            libraries,
        )?)),
        cached(Arc::new(ForgeLoaderProvider::forge(
            downloads.clone(),
            paths.minecraft.clone(),
        )?)),
        cached(Arc::new(ForgeLoaderProvider::neoforge(
            downloads.clone(),
            paths.minecraft.clone(),
        )?)),
    ])?))
}

/// Version lists start loading with the process, before the windows exist, so the splash
/// covers the network wait; the window's own requests then join these instead of repeating them.
fn warm_version_lists(state: &AppState) {
    let minecraft = state.minecraft.clone();
    tauri::async_runtime::spawn(async move {
        let _ = minecraft
            .version_catalog(true, CancellationToken::new())
            .await;
    });
    for loader in [
        LoaderType::Fabric,
        LoaderType::Forge,
        LoaderType::NeoForge,
        LoaderType::Quilt,
    ] {
        let Ok(provider) = state.loaders.provider(loader) else {
            continue;
        };
        tauri::async_runtime::spawn(async move {
            let _ = provider.game_versions(CancellationToken::new()).await;
        });
    }
}

/// Detecting RAM can take a moment on Windows, so it never delays the window.
fn detect_memory(memory: Arc<OnceLock<u64>>) {
    std::thread::spawn(move || {
        if let Some(total) = chelauncher_platform::system::physical_memory_mib() {
            let _ = memory.set(total);
        }
    });
}

fn serve(state: AppState) {
    tauri::Builder::default()
        // Paste from the launcher's own right-click menu; the WebView would otherwise ask like a website.
        .plugin(tauri_plugin_clipboard_manager::init())
        // The launcher is its main window: once it closes, nothing else (like a leftover
        // hidden splash) may keep the process running in the background.
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                window.app_handle().exit(0);
            }
        })
        .manage(state)
        .invoke_handler(tauri::generate_handler![
            show_startup_splash,
            finish_startup,
            list_profiles,
            create_offline_profile,
            list_instances,
            create_vanilla_instance,
            create_instance,
            delete_instance,
            list_loader_versions,
            launch_instance,
            launch_version,
            get_settings,
            set_global_memory,
            list_minecraft_versions,
            curseforge_configured,
            search_curseforge,
            list_curseforge_files,
            install_curseforge_mod,
            install_curseforge_modpack,
            ai_configured,
            list_ai_models,
            generate_modpack,
            cancel_modpack_generation,
            cancel_launch,
            launch_progress,
            system_memory,
            set_launch_options,
            open_instance_folder,
            open_version_folder,
            open_log,
            set_mod_enabled,
            remove_mod,
            update_mods,
            set_profile_skin,
            set_profile_skin_model,
            clear_profile_skin,
            get_profile_skin,
            search_content,
            content_details,
            open_link,
            install_fps_boost,
            fps_boost_mods,
            list_content_files,
            install_content_mod,
            install_content_asset,
            loader_game_versions,
            repair_game,
            list_installed_games,
            check_connection,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run Chelauncher");
}
