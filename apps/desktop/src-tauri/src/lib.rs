mod benchmark;
mod cjava;
mod covers;
mod downloads;
mod exchange;
mod launch_status;
mod library_fs;
mod mod_tools;
mod operations;
mod prism;
mod skin_server;
mod skins;
mod storage;
mod together;
mod tuning;
mod updates;
mod wardrobe;
mod worlds;

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::Duration,
};

use chelauncher_content::{
    AiModel, AssetRequest, BOOST_EXTRAS, BOOST_MODS, BoostMod, BoostOptions, BoostReport,
    ContentSources, CurseForgeConnection, CurseForgeInstaller, GeneratedModpack, ModPreview,
    ModUpdateReport, ModpackGenerator, ModpackRequest, ModrinthProvider, OpenRouterClient,
    RenderEngine, render_engines,
};
use chelauncher_core::{
    ContentProvider, CreateInstanceRequest, InstanceService, LaunchIntent, LaunchOptions,
    LaunchService, LaunchServiceDependencies, LoaderProvider, LoaderRegistry, LoaderVersion,
    MinecraftMetadataProvider, OfflineAuthenticationProvider, ProfileService, SettingsService,
};
use chelauncher_domain::{
    DomainError,
    content::{ContentDetails, ContentFile, ContentPage, ContentProject, ContentSearchQuery},
    instance::{InstanceManifest, InstanceOrigin, InstanceState, LoaderSpec, LoaderType},
    launch::{LaunchPlan, ProcessExit},
    profile::{Profile, SkinModel},
    settings::{GlobalSettings, VanillaMode, recommended_memory_mib, vanilla_memory_mib},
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
    launch_installer: CurseForgeInstaller,
    /// `CurseForge` and Modrinth together; each fills the other's gaps.
    sources: ContentSources,
    modrinth: Arc<ModrinthProvider>,
    modpack_generator: Option<ModpackGenerator>,
    openrouter: Option<Arc<OpenRouterClient>>,
    generation: Arc<std::sync::Mutex<Option<CancellationToken>>>,
    operations: Arc<operations::Operations>,
    benchmark: Arc<benchmark::Session>,
    together: Arc<together::Session>,
    pending_room: Arc<together::sync::Pending>,
    friends: Arc<together::friends::Contacts>,
    server_java: Arc<TemurinJavaRuntimeManager>,
    server_downloads: Arc<HttpDownloadManager>,
    launch_status: Arc<LaunchStatus>,
    physical_memory_mib: Arc<OnceLock<u64>>,
    authlib_injector: AuthlibInjector,
    /// Made on the first vanilla launch with a skin; creating an RSA key takes a moment.
    skin_key: Arc<tokio::sync::OnceCell<Arc<SkinKey>>>,
    connection: ConnectionProbe,
    paths: AppPaths,
    maintenance: Arc<storage::Maintenance>,
    update_lock: Arc<tokio::sync::Mutex<()>>,
    game_pid: Arc<std::sync::atomic::AtomicU32>,
    game_boot: Arc<chelauncher_platform::process::ClientBoot>,
    copy_warning: Arc<std::sync::Mutex<Option<String>>>,
}

impl AppState {
    fn skins_directory(&self) -> PathBuf {
        self.paths.profiles.join("skins")
    }

    /// Where official versions keep their saves when started without a pack.
    fn quick_launch_directory(&self) -> PathBuf {
        quick_launch_directory(&self.paths)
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
    let _library = state.operations.access()?;
    state.profiles.list().await.map_err(Into::into)
}

#[tauri::command]
async fn create_offline_profile(
    state: State<'_, AppState>,
    nickname: String,
) -> Result<Profile, CommandError> {
    let _library = state.operations.access()?;
    state
        .profiles
        .create_offline(nickname)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn list_instances(state: State<'_, AppState>) -> Result<Vec<InstanceManifest>, CommandError> {
    let _library = state.operations.access()?;
    state.instances.list().await.map_err(Into::into)
}

#[tauri::command]
async fn create_vanilla_instance(
    state: State<'_, AppState>,
    display_name: String,
    directory_name: String,
    minecraft_version: String,
) -> Result<InstanceManifest, CommandError> {
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    if state.together.hosting(instance_id) {
        return Err(tuning::conflict("Остановите сервер Together перед удалением сборки.").into());
    }
    // Nothing may read or write the pack's files while its folder disappears.
    let _guard = state.operations.change(instance_id)?;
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
    let _library = state.operations.access()?;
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
    instance_id: uuid::Uuid,
    profile_id: uuid::Uuid,
    without_optimizations: Option<bool>,
    together_session: Option<uuid::Uuid>,
    prism: Option<bool>,
    prism_theme: Option<prism::Theme>,
) -> Result<ProcessExit, CommandError> {
    let state = app.state::<AppState>();
    let _guard = state.operations.launch(Some(instance_id))?;
    if let Some(id) = together_session {
        state.together.destination(instance_id, profile_id, id)?;
    }
    let cancellation = state.launch_status.begin();
    let result = async {
        let plan = state
            .launch
            .prepare(
                instance_id,
                profile_id,
                launch_intent(without_optimizations),
                cancellation.clone(),
            )
            .await;
        let mut plan = cancelled_as_message(plan, &cancellation)?;
        let instance = state.instances.get(instance_id).await?;
        let themed = prepare_menu_mod(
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
        if let Some(id) = together_session {
            // The room may have closed while installing the game. Never use a stale port.
            state.together.add_launch_args(
                &mut plan.game_args,
                &instance.minecraft_version,
                instance_id,
                profile_id,
                id,
            )?;
        }
        let _splash = prism::prepare(
            &state,
            &mut plan,
            &instance.minecraft_version,
            instance.loader.loader_type,
            prism,
            prism_theme.unwrap_or_default(),
            themed,
        )
        .await;
        run_with_handoff(
            &app,
            &state,
            &mut plan,
            tuning::Target::Pack { instance_id },
            without_optimizations != Some(true),
            cancellation.clone(),
        )
        .await
    }
    .await;
    state.launch_status.finish();
    result
}

#[tauri::command]
async fn launch_version(
    app: tauri::AppHandle,
    minecraft_version: String,
    loader_type: Option<LoaderType>,
    profile_id: uuid::Uuid,
    without_optimizations: Option<bool>,
    prism: Option<bool>,
    prism_theme: Option<prism::Theme>,
) -> Result<ProcessExit, CommandError> {
    let state = app.state::<AppState>();
    let _guard = state.operations.launch(None)?;
    let cancellation = state.launch_status.begin();
    let loader_type = loader_type.unwrap_or(LoaderType::Vanilla);
    let result = async {
        let plan = state
            .launch
            .prepare_version(
                minecraft_version.clone(),
                loader_type,
                profile_id,
                launch_intent(without_optimizations),
                cancellation.clone(),
            )
            .await;
        let mut plan = cancelled_as_message(plan, &cancellation)?;
        let themed = prepare_menu_mod(&plan, &minecraft_version, loader_type).await;
        let _skin_server = prepare_skin(
            &state,
            profile_id,
            &mut plan,
            &minecraft_version,
            loader_type,
            &cancellation,
        )
        .await?;
        let _splash = prism::prepare(
            &state,
            &mut plan,
            &minecraft_version,
            loader_type,
            prism,
            prism_theme.unwrap_or_default(),
            themed,
        )
        .await;
        run_with_handoff(
            &app,
            &state,
            &mut plan,
            tuning::Target::Quick {
                minecraft_version,
                loader_type,
            },
            without_optimizations != Some(true),
            cancellation.clone(),
        )
        .await
    }
    .await;
    state.launch_status.finish();
    result
}

fn launch_intent(without_optimizations: Option<bool>) -> LaunchIntent {
    if without_optimizations == Some(true) {
        LaunchIntent::WithoutOptimizations
    } else {
        LaunchIntent::Play
    }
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
fn launch_progress(
    state: State<'_, AppState>,
    animation_pending: Option<bool>,
) -> LaunchProgressView {
    state
        .launch_status
        .presenting(animation_pending.unwrap_or(false));
    let mut view = state.launch_status.view();
    view.running &= state.game_pid.load(std::sync::atomic::Ordering::Acquire) != 0;
    if view.running {
        view.boot = Some(state.game_boot.phase());
    }
    view
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn keep_launcher_visible(state: State<'_, AppState>) {
    state.launch_status.background();
}

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects an owned webview window"
)]
fn webview_memory(window: tauri::WebviewWindow, inactive: bool) {
    #[cfg(windows)]
    let _ = window.with_webview(move |webview| {
        chelauncher_webview::set_inactive(&webview.controller(), inactive);
    });
    #[cfg(not(windows))]
    let _ = (window, inactive);
}

/// Brings the menu themes mod into a modded game. The themes are cosmetic, so a failure
/// only leaves the vanilla menu and never stops the launch.
async fn prepare_menu_mod(
    plan: &LaunchPlan,
    minecraft_version: &str,
    loader_type: LoaderType,
) -> bool {
    if loader_type == LoaderType::Vanilla {
        return false;
    }
    chelauncher_content::ensure_menu_mod(&plan.working_directory, minecraft_version, loader_type)
        .await
        .unwrap_or(false)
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
    if loader_type != LoaderType::Vanilla {
        // Optional cosmetics must not stall entering the game on a slow service.
        let _ = tokio::time::timeout(
            Duration::from_secs(5),
            state.launch_installer.ensure_skin_mod(
                &state.sources,
                &plan.working_directory,
                minecraft_version,
                loader_type,
                cancellation.clone(),
            ),
        )
        .await;
    }
    if cancellation.is_cancelled() {
        return Err(DomainError::Conflict("Запуск отменён.".into()).into());
    }
    let Ok(profile) = state.profiles.get(profile_id).await else {
        return Ok(None);
    };
    if loader_type != LoaderType::Vanilla {
        let _ = skins::place_for_game(&state.skins_directory(), &profile, &plan.working_directory)
            .await;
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
        #[cfg(windows)]
        if !chelauncher_minecraft::native_agent_path_supported(&plan.java_executable, agent).await {
            return Ok(None);
        }
        let Ok(path) = chelauncher_minecraft::java_agent_path(agent, &plan.working_directory)
        else {
            return Ok(None);
        };
        // CJAVA validates original class bytes before any skin transformation.
        if plan.vanilla.render_agent || plan.vanilla.measure_frames() {
            plan.jvm_args.extend(server.jvm_args(&path));
        } else {
            plan.jvm_args.splice(0..0, server.jvm_args(&path));
        }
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

/// Leave the launcher reachable from the taskbar for other packs.
async fn run_with_handoff(
    app: &tauri::AppHandle,
    state: &AppState,
    plan: &mut LaunchPlan,
    target: tuning::Target,
    optimized: bool,
    cancellation: CancellationToken,
) -> Result<ProcessExit, CommandError> {
    let worlds = worlds::Worlds::from_game(&state.paths.root, &plan.working_directory, target.id());
    worlds::automatic(state, worlds.clone(), cancellation.clone()).await?;
    if cancellation.is_cancelled() {
        return Err(DomainError::Conflict("Запуск отменён.".into()).into());
    }
    let live = if optimized {
        cjava::begin(state, &target, plan).await
    } else {
        None
    };
    let window = app.get_webview_window("main");
    state.launch_status.running();
    // Poll the process and window concurrently. An early exit drops the watcher
    // immediately, so it cannot minimize a later launch or delay an error.
    let mut result = {
        let run = state.launch.run_plan(plan, CancellationToken::new());
        tokio::pin!(run);
        tokio::select! {
            biased;
            result = &mut run => result,
            visible = prism::wait_for_window(&state.game_pid, &state.launch_status) => {
                if visible && state.launch_status.opening() && let Some(window) = &window {
                    let _ = window.minimize();
                }
                state.launch_status.window_ready();
                run.await
            }
        }
    };
    if let Some(session) = live {
        session.finish(result.as_mut().ok()).await;
    }
    if let Some(window) = &window {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
    if result.as_ref().is_ok_and(|exit| exit.success) {
        worlds::automatic(state, worlds, CancellationToken::new()).await?;
    }
    result.map_err(Into::into)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SystemMemory {
    total_mib: Option<u64>,
    recommended_mib: Option<u32>,
    #[serde(rename = "vanillaMib")]
    vanilla_limits: Option<[u32; 3]>,
}

#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
fn system_memory(state: State<'_, AppState>) -> SystemMemory {
    let total = state.physical_memory_mib.get().copied();
    SystemMemory {
        total_mib: total,
        recommended_mib: total.map(recommended_memory_mib),
        vanilla_limits: total.map(|ram| [8, 21, 25].map(|major| vanilla_memory_mib(ram, major))),
    }
}

#[tauri::command]
async fn set_vanilla_options(
    state: State<'_, AppState>,
    mode: VanillaMode,
    measure: bool,
) -> Result<(), CommandError> {
    let _library = state.operations.access()?;
    state
        .settings
        .set_vanilla_options(mode, measure)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn set_launch_options(
    state: State<'_, AppState>,
    options: LaunchOptions,
) -> Result<GlobalSettings, CommandError> {
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
    let directory = state.launch.instance_game_directory(instance_id).await?;
    open_directory(&directory).await
}

#[tauri::command]
async fn open_version_folder(
    state: State<'_, AppState>,
    minecraft_version: String,
    loader_type: Option<LoaderType>,
) -> Result<(), CommandError> {
    let _library = state.operations.access()?;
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
async fn mod_inventory(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
) -> Result<Vec<ModPreview>, CommandError> {
    let _library = state.operations.access()?;
    state
        .content_installer
        .mod_inventory(instance_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
async fn set_mod_enabled(
    state: State<'_, AppState>,
    instance_id: uuid::Uuid,
    mod_id: uuid::Uuid,
    enabled: bool,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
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
    let _guard = state.operations.change(instance_id)?;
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
    let _guard = state.operations.change(instance_id)?;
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
    let _guard = state.operations.change(instance_id)?;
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

/// Optional preview data. Installation still checks individual releases and local JARs.
#[tauri::command]
async fn fps_boost_support(
    state: State<'_, AppState>,
) -> Result<Vec<chelauncher_content::modrinth::ProjectSupport>, CommandError> {
    let slugs: Vec<_> = BOOST_MODS
        .iter()
        .chain(BOOST_EXTRAS)
        .flat_map(|item| item.slugs.iter().copied())
        .chain(["sodium-extra", "rubidium-extra", "vulkanmod-extra"])
        .collect();
    state
        .modrinth
        .project_support(&slugs)
        .await
        .map_err(Into::into)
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
    let _guard = state.operations.download(Some(instance_id))?;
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
    let _guard = state.operations.download(instance_id)?;
    let (directory, version) = match (instance_id, minecraft_version) {
        (Some(instance_id), _) => {
            let instance = state.instances.get(instance_id).await?;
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
    let _library = state.operations.access()?;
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
    let _guard = state.operations.launch(instance_id)?;
    let cancellation = state.launch_status.begin();
    let before = state.launch_status.view().bytes_received;
    let result = async {
        let checked_mods = match (instance_id, minecraft_version) {
            (Some(instance_id), _) => {
                let plan = state
                    .launch
                    .prepare(
                        instance_id,
                        profile_id,
                        LaunchIntent::Repair,
                        cancellation.clone(),
                    )
                    .await;
                cancelled_as_message(plan, &cancellation)?;
                state
                    .launch_installer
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
                        LaunchIntent::Repair,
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
    state.settings.get().await.map_err(Into::into)
}

#[tauri::command]
async fn set_global_memory(
    state: State<'_, AppState>,
    memory_mib: u32,
) -> Result<GlobalSettings, CommandError> {
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
    let _guard = state.operations.download(Some(instance_id))?;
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
    let _library = state.operations.access()?;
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
    let _library = state.operations.access()?;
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
fn finish_startup(app: tauri::AppHandle, success: Option<bool>) -> Result<(), String> {
    if startup_check::enabled() {
        app.exit(i32::from(success != Some(true)));
        return Ok(());
    }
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

#[cfg(test)]
mod feature_flow;
mod startup_check;

async fn initialize(paths: AppPaths) -> chelauncher_domain::Result<AppState> {
    paths.ensure_layout().await?;
    let store = Arc::new(SqliteStore::open(paths.database.clone(), paths.instances.clone()).await?);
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
    let java = Arc::new(TemurinJavaRuntimeManager::new(
        paths.java.clone(),
        downloads.clone(),
        extractor.clone(),
    )?);
    let runner = Arc::new(TokioProcessRunner::new(paths.logs.clone()));
    let game_pid = runner.process_id();
    let game_boot = runner.client_boot();
    let launch = LaunchService::new(LaunchServiceDependencies {
        quick_launch_directory: quick_launch_directory(&paths),
        instances: store.clone(),
        profiles: store.clone(),
        settings: store.clone(),
        authentication: Arc::new(OfflineAuthenticationProvider),
        minecraft: installer,
        instance_assets: Arc::new(MinecraftInstanceAssetManager),
        java: java.clone(),
        loaders: loaders.clone(),
        planner: Arc::new(VanillaLaunchPlanner::new()),
        runner,
        progress: launch_status.clone(),
        physical_memory_mib: physical_memory_mib.clone(),
    });
    let curseforge = Arc::new(CurseForgeConnection::bundled(BUNDLED_CURSEFORGE_API_KEY)?);
    let openrouter = OpenRouterClient::bundled(BUNDLED_OPENROUTER_API_KEY)?.map(Arc::new);
    let modrinth = Arc::new(ModrinthProvider::new()?);
    let sources = ContentSources::new(curseforge.provider().ok(), modrinth.clone());
    let authlib_injector = AuthlibInjector::new(
        paths.runtime.join("authlib-injector"),
        Arc::new(downloads.separate_progress()),
    )?;
    let content_installer = CurseForgeInstaller::new(
        store.clone(),
        // Background content must not advance Minecraft launch progress.
        Arc::new(downloads.separate_progress()),
        extractor,
        loaders.clone(),
        paths.instances.clone(),
        paths.temp.clone(),
    )
    .with_transfer_center(downloads.shared_center());
    Ok(AppState {
        profiles: ProfileService::new(store.clone()),
        instances: InstanceService::new(store.clone(), minecraft.clone(), loaders.clone()),
        launch,
        loaders,
        settings: SettingsService::new(store.clone()),
        minecraft,
        curseforge,
        together: Arc::default(),
        pending_room: Arc::default(),
        friends: Arc::default(),
        server_java: java,
        server_downloads: Arc::new(downloads.separate_progress()),
        launch_installer: content_installer.with_downloads(downloads),
        content_installer,
        sources,
        modrinth,
        modpack_generator: openrouter.clone().map(ModpackGenerator::new),
        openrouter,
        generation: Arc::new(std::sync::Mutex::new(None)),
        operations: Arc::default(),
        benchmark: Arc::default(),
        launch_status,
        physical_memory_mib,
        authlib_injector,
        skin_key: Arc::new(tokio::sync::OnceCell::new()),
        connection: ConnectionProbe::new()?,
        maintenance: Arc::default(),
        update_lock: Arc::default(),
        game_pid,
        game_boot,
        copy_warning: Arc::default(),
        paths,
    })
}

/// Starts the desktop application and composes all infrastructure adapters.
///
/// # Panics
///
/// Panics during startup when the operating system has no application-data
/// directory, local state cannot be initialized, or Tauri cannot create its
/// main window. Runtime/domain failures are returned to the UI as typed errors.
pub fn run() {
    if updates::startup() {
        return;
    }
    let scratch = startup_check::enabled().then(|| {
        tempfile::Builder::new()
            .prefix("chelauncher-check-")
            .tempdir()
            .expect("temporary directory is required for self-check")
    });
    let paths = scratch.as_ref().map_or_else(
        || AppPaths::discover().expect("application data path must be available"),
        |root| AppPaths::from_root(root.path().join("data")),
    );
    let (paths, maintenance) = match storage::open(&paths.root) {
        Ok(value) => value,
        Err(error) => {
            if scratch.is_some() {
                std::process::exit(1);
            }
            rfd::MessageDialog::new().set_title("Chelauncher")
                .set_description(format!("Не удалось открыть папку игры. Проверьте подключение диска и повторите.\n{error}"))
                .set_level(rfd::MessageLevel::Error).show();
            return;
        }
    };
    let mut state = tauri::async_runtime::block_on(initialize(paths))
        .expect("launcher core initialization failed");
    state.maintenance = maintenance;
    if scratch.is_none() {
        detect_memory(state.physical_memory_mib.clone());
        warm_version_lists(&state);
    }
    serve(state, scratch);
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

fn serve(state: AppState, scratch: Option<tempfile::TempDir>) {
    let mut context = tauri::generate_context!();
    let check_root = scratch.as_ref().map(|d| d.path().to_path_buf());
    if check_root.is_some() {
        for window in &mut context.config_mut().app.windows {
            window.create = false;
        }
    }
    let builder = tauri::Builder::default()
        .setup(move |app| match &check_root {
            Some(root) => startup_check::setup(app, root),
            None => Ok(()),
        })
        // Paste from the launcher's own right-click menu; the WebView would otherwise ask like a website.
        .plugin(tauri_plugin_clipboard_manager::init())
        // The launcher is its main window: once it closes, nothing else (like a leftover
        // hidden splash) may keep the process running in the background.
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            match event {
                // Dropping the process runner would kill the active Java process.
                tauri::WindowEvent::CloseRequested { api, .. }
                    if window.state::<AppState>().launch_status.view().running
                        || window.state::<AppState>().together.running()
                        || window.state::<AppState>().maintenance.busy() =>
                {
                    api.prevent_close();
                    let _ = window.minimize();
                }
                tauri::WindowEvent::Destroyed if !startup_check::enabled() => {
                    window.app_handle().exit(0);
                }
                _ => {}
            }
        })
        .manage(state);
    let builder = register_commands(builder);
    if let Some(root) = scratch {
        let code = builder
            .build(context)
            .expect("failed to create test launcher")
            .run_return(|_, _| {});
        drop(root);
        std::process::exit(code);
    }
    builder.run(context).expect("failed to run Chelauncher");
}

#[expect(
    clippy::too_many_lines,
    reason = "Tauri's generated dispatcher requires a single list of IPC commands"
)]
fn register_commands(builder: tauri::Builder<tauri::Wry>) -> tauri::Builder<tauri::Wry> {
    builder.invoke_handler(tauri::generate_handler![
        webview_memory,
        updates::launcher_update,
        storage::storage_usage,
        storage::storage_choose,
        storage::storage_progress,
        storage::storage_move,
        downloads::transfer_center,
        worlds::world_copies,
        worlds::world_copy_warning,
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
        exchange::import_mrpack,
        exchange::export_mrpack,
        together::together_preview,
        together::together_folder,
        together::together_status,
        together::friends::friends_open,
        together::friends::friends_status,
        together::friends::friends_action,
        together::start_together,
        together::together_networks,
        together::rooms::share_together,
        together::rooms::invite_together,
        together::rooms::revoke_together,
        together::sync::together_inspect,
        together::sync::together_sync,
        together::rooms::join_together,
        together::stop_together,
        wardrobe::wardrobe_page,
        wardrobe::wardrobe_texture,
        wardrobe::export_skin,
        covers::pack_cover,
        covers::select_cover,
        covers::set_pack_cover,
        exchange::install_modrinth_pack,
        ai_configured,
        list_ai_models,
        generate_modpack,
        cancel_modpack_generation,
        cancel_launch,
        keep_launcher_visible,
        launch_progress,
        system_memory,
        benchmark::benchmark_worlds,
        benchmark::benchmark_status,
        benchmark::arm_benchmark,
        benchmark::run_benchmark,
        tuning::hardware_profile,
        cjava::cjava_profile,
        tuning::choose_runtime,
        tuning::set_pack_runtime,
        tuning::video_options,
        set_launch_options,
        set_vanilla_options,
        open_instance_folder,
        open_version_folder,
        open_log,
        mod_inventory,
        mod_tools::preview_mod_updates,
        mod_tools::update_selected_mods,
        mod_tools::pin_mod,
        mod_tools::batch_mods,
        mod_tools::install_local_jars,
        mod_tools::duplicate_jars,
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
        fps_boost_support,
        list_content_files,
        install_content_mod,
        install_content_asset,
        loader_game_versions,
        repair_game,
        list_installed_games,
        check_connection,
    ])
}
