use std::{path::PathBuf, sync::Arc};

use chelauncher_domain::{
    DomainError, Result,
    instance::{
        INSTANCE_MANIFEST_VERSION, InstanceChangeSet, InstanceManifest, InstanceOrigin,
        InstanceOverrides, InstanceState, LoaderSpec, LoaderType,
    },
    launch::{LaunchPlan, LaunchStage, ProcessExit},
    profile::{Profile, Session, SkinModel},
    settings::{
        GameWindow, GlobalSettings, JavaPreference, JvmProfile, VanillaMode, performance_jvm_args,
        recommended_memory_mib, selects_garbage_collector, vanilla_memory_mib,
    },
};
use chrono::Utc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    AssetVerification, AuthenticationProvider, InstanceAssetManager, InstanceRepository,
    JavaRequirement, JavaRuntime, JavaRuntimeManager, LaunchPlanner, LaunchProgress, LaunchRequest,
    LoaderInstallRequest, LoaderRegistry, MinecraftInstaller, MinecraftMetadataProvider,
    ProcessRunner, ProfileRepository, SettingsRepository,
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateInstanceRequest {
    pub display_name: String,
    pub directory_name: String,
    pub minecraft_version: String,
    pub loader: LoaderSpec,
    pub origin: InstanceOrigin,
}

#[derive(Clone)]
pub struct ProfileService {
    repository: Arc<dyn ProfileRepository>,
}

impl std::fmt::Debug for ProfileService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProfileService")
            .finish_non_exhaustive()
    }
}

impl ProfileService {
    pub fn new(repository: Arc<dyn ProfileRepository>) -> Self {
        Self { repository }
    }

    pub async fn create_offline(&self, nickname: String) -> Result<Profile> {
        let profile = Profile::offline(nickname, Utc::now())?;
        self.repository.save(&profile).await?;
        Ok(profile)
    }

    pub async fn list(&self) -> Result<Vec<Profile>> {
        self.repository.list().await
    }

    pub async fn get(&self, profile_id: Uuid) -> Result<Profile> {
        self.repository
            .get(profile_id)
            .await?
            .ok_or_else(|| DomainError::NotFound {
                entity: "profile",
                id: profile_id.to_string(),
            })
    }

    /// Stores which skin file belongs to the profile; the file itself lives outside the database.
    pub async fn set_skin(
        &self,
        profile_id: Uuid,
        skin_id: Option<Uuid>,
        model: SkinModel,
    ) -> Result<Profile> {
        let mut profile = self.get(profile_id).await?;
        profile.skin_id = skin_id;
        profile.skin_model = model;
        self.repository.save(&profile).await?;
        Ok(profile)
    }
}

#[derive(Clone)]
pub struct InstanceService {
    repository: Arc<dyn InstanceRepository>,
    minecraft_metadata: Arc<dyn MinecraftMetadataProvider>,
    loaders: Arc<dyn LoaderRegistry>,
}

impl std::fmt::Debug for InstanceService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InstanceService")
            .finish_non_exhaustive()
    }
}

impl InstanceService {
    pub fn new(
        repository: Arc<dyn InstanceRepository>,
        minecraft_metadata: Arc<dyn MinecraftMetadataProvider>,
        loaders: Arc<dyn LoaderRegistry>,
    ) -> Self {
        Self {
            repository,
            minecraft_metadata,
            loaders,
        }
    }

    pub async fn create(&self, request: CreateInstanceRequest) -> Result<InstanceManifest> {
        let catalog = self
            .minecraft_metadata
            .version_catalog(true, CancellationToken::new())
            .await?;
        if !catalog
            .versions
            .iter()
            .any(|version| version.id == request.minecraft_version)
        {
            return Err(chelauncher_domain::DomainError::InvalidInput {
                field: "minecraftVersion",
                reason: "version is absent from the official Minecraft manifest".into(),
            });
        }
        if request.loader.loader_type != LoaderType::Vanilla {
            let selected =
                request
                    .loader
                    .version
                    .as_deref()
                    .ok_or_else(|| DomainError::InvalidInput {
                        field: "loader.version",
                        reason: "a mod loader requires an explicit version".into(),
                    })?;
            let available = self
                .loaders
                .provider(request.loader.loader_type)?
                .versions(&request.minecraft_version, CancellationToken::new())
                .await?;
            if !available.iter().any(|version| version.version == selected) {
                return Err(DomainError::Incompatible(format!(
                    "{:?} {selected} is unavailable for Minecraft {}",
                    request.loader.loader_type, request.minecraft_version
                )));
            }
        }
        let now = Utc::now();
        let instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: Uuid::new_v4(),
            display_name: request.display_name,
            directory_name: request.directory_name,
            created_at: now,
            updated_at: now,
            minecraft_version: request.minecraft_version,
            loader: request.loader,
            origin: request.origin,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: Vec::new(),
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        instance.validate()?;
        self.repository.create_atomic(&instance).await?;
        Ok(instance)
    }

    pub async fn list(&self) -> Result<Vec<InstanceManifest>> {
        self.repository.list().await
    }

    pub async fn get(&self, id: Uuid) -> Result<InstanceManifest> {
        self.repository
            .get(id)
            .await?
            .ok_or_else(|| DomainError::NotFound {
                entity: "instance",
                id: id.to_string(),
            })
    }

    /// Called only from the local settings panel under the instance write guard.
    pub async fn set_runtime(
        &self,
        id: Uuid,
        memory: Option<u32>,
        java: Option<String>,
        args: Vec<String>,
        total: Option<u64>,
    ) -> Result<InstanceManifest> {
        let mut instance = self.get(id).await?;
        if memory.is_some_and(|m| {
            !(1024..=131_072).contains(&m)
                || total.is_some_and(|n| u64::from(m) > n.saturating_sub(1024))
        }) {
            return Err(DomainError::Conflict(
                "Выделите от 1024 МБ и оставьте не менее 1024 МБ системе.".into(),
            ));
        }
        if let Some(path) = &java {
            let path = std::path::Path::new(path);
            if !path.is_absolute()
                || !path.file_name().and_then(|n| n.to_str()).is_some_and(|s| {
                    matches!(
                        s.to_ascii_lowercase().as_str(),
                        "java" | "java.exe" | "javaw.exe"
                    )
                })
                || !path.is_file()
            {
                return Err(DomainError::Conflict(
                    "Выберите существующий исполняемый файл Java.".into(),
                ));
            }
        }
        if args.len() > 64
            || args.iter().any(|a| {
                !a.starts_with('-')
                    || a.len() > 512
                    || a.chars().any(char::is_control)
                    || a.to_ascii_lowercase().starts_with("-xmx")
                    || a.starts_with("-XX:MaxHeapSize=")
            })
        {
            return Err(DomainError::Conflict(
                "Введите параметры JVM через пробел. Для -Xmx используйте поле памяти.".into(),
            ));
        }
        instance.overrides.memory_mib = memory;
        instance.overrides.java_executable = java;
        instance.overrides.extra_jvm_args = args;
        instance.updated_at = chrono::Utc::now();
        self.repository.save_manifest(&instance).await?;
        Ok(instance)
    }

    pub async fn delete(&self, id: Uuid) -> Result<()> {
        self.repository.delete(id).await
    }
}

#[derive(Clone)]
pub struct SettingsService {
    repository: Arc<dyn SettingsRepository>,
}

impl std::fmt::Debug for SettingsService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("SettingsService")
            .finish_non_exhaustive()
    }
}

impl SettingsService {
    pub fn new(repository: Arc<dyn SettingsRepository>) -> Self {
        Self { repository }
    }

    pub async fn get(&self) -> Result<GlobalSettings> {
        self.repository.load().await
    }

    pub async fn set_memory(&self, memory_mib: u32) -> Result<GlobalSettings> {
        let mut settings = self.repository.load().await?;
        settings.memory_mib = memory_mib;
        settings.validate(None)?;
        self.repository.save(&settings).await?;
        Ok(settings)
    }

    /// The play screen saves just this selection. Do not commit unrelated
    /// settings the player is still editing in the settings tab.
    pub async fn set_vanilla_options(&self, mode: VanillaMode, measure: bool) -> Result<()> {
        let mut settings = self.repository.load().await?;
        settings.vanilla_mode = mode;
        settings.measure_vanilla = measure;
        self.repository.save(&settings).await
    }

    pub async fn set_launch_options(&self, options: LaunchOptions) -> Result<GlobalSettings> {
        let mut settings = self.repository.load().await?;
        settings.memory_auto = options.memory_auto;
        settings.memory_mib = options.memory_mib;
        settings.game_window = options.game_window;
        settings.extra_jvm_args = options.extra_jvm_args;
        settings.validate(None)?;
        self.repository.save(&settings).await?;
        Ok(settings)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchOptions {
    pub memory_auto: bool,
    pub memory_mib: u32,
    pub game_window: GameWindow,
    pub extra_jvm_args: Vec<String>,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct OfflineAuthenticationProvider;

#[async_trait::async_trait]
impl AuthenticationProvider for OfflineAuthenticationProvider {
    fn id(&self) -> &'static str {
        "offline"
    }

    async fn create_session(&self, profile: &Profile) -> Result<Session> {
        Ok(Session::offline(profile))
    }
}

#[derive(Clone)]
pub struct LaunchServiceDependencies {
    pub quick_launch_directory: PathBuf,
    pub instances: Arc<dyn InstanceRepository>,
    pub profiles: Arc<dyn ProfileRepository>,
    pub settings: Arc<dyn SettingsRepository>,
    pub authentication: Arc<dyn AuthenticationProvider>,
    pub minecraft: Arc<dyn MinecraftInstaller>,
    pub instance_assets: Arc<dyn InstanceAssetManager>,
    pub java: Arc<dyn JavaRuntimeManager>,
    pub loaders: Arc<dyn LoaderRegistry>,
    pub planner: Arc<dyn LaunchPlanner>,
    pub runner: Arc<dyn ProcessRunner>,
    pub progress: Arc<dyn LaunchProgress>,
    /// Installed RAM, filled in once the platform reports it.
    pub physical_memory_mib: Arc<std::sync::OnceLock<u64>>,
}

impl std::fmt::Debug for LaunchServiceDependencies {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LaunchServiceDependencies")
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct LaunchService {
    dependencies: LaunchServiceDependencies,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchIntent {
    Play,
    Repair,
    WithoutOptimizations,
    Benchmark(VanillaMode),
}

impl LaunchIntent {
    fn normal_vanilla(self, loader: LoaderType) -> bool {
        self == Self::Play && loader == LoaderType::Vanilla
    }

    fn vanilla_mode(self, loader: LoaderType, selected: VanillaMode) -> VanillaMode {
        if let Self::Benchmark(mode) = self
            && loader == LoaderType::Vanilla
        {
            mode
        } else if self.normal_vanilla(loader) {
            selected
        } else {
            VanillaMode::Legacy
        }
    }
}

impl LaunchService {
    pub fn new(dependencies: LaunchServiceDependencies) -> Self {
        Self { dependencies }
    }

    pub async fn prepare(
        &self,
        instance_id: Uuid,
        profile_id: Uuid,
        intent: LaunchIntent,
        cancellation: CancellationToken,
    ) -> Result<LaunchPlan> {
        let instance = self.load_instance(instance_id).await?;
        let settings = self.dependencies.settings.load().await?;
        let directory = settings.instances_directory.join(&instance.directory_name);
        self.prepare_manifest(
            instance,
            profile_id,
            settings,
            directory,
            intent,
            cancellation,
        )
        .await
    }

    /// Prepares an official version without creating a library instance.
    pub async fn prepare_version(
        &self,
        minecraft_version: String,
        loader_type: LoaderType,
        profile_id: Uuid,
        intent: LaunchIntent,
        cancellation: CancellationToken,
    ) -> Result<LaunchPlan> {
        let loader = self
            .quick_loader(&minecraft_version, loader_type, &cancellation)
            .await?;
        let instance = quick_version_instance(minecraft_version, loader)?;
        let directory = self
            .dependencies
            .quick_launch_directory
            .join(&instance.directory_name);
        let settings = self.dependencies.settings.load().await?;
        self.prepare_manifest(
            instance,
            profile_id,
            settings,
            directory,
            intent,
            cancellation,
        )
        .await
    }

    async fn prepare_java(
        &self,
        instance: &mut InstanceManifest,
        settings: GlobalSettings,
        vanilla_mode: VanillaMode,
        major: u16,
        cancellation: CancellationToken,
    ) -> Result<(JavaRuntime, u32)> {
        let custom_java = effective_java_executable(instance, &settings.java);
        // Global options go first so per-instance arguments can still override them.
        let mut jvm_args = settings.extra_jvm_args;
        jvm_args.append(&mut instance.overrides.extra_jvm_args);
        let memory_mib = instance.overrides.memory_mib.unwrap_or_else(|| {
            match self.dependencies.physical_memory_mib.get() {
                Some(&total) if settings.memory_auto => {
                    if vanilla_mode != VanillaMode::Legacy
                        && !jvm_args
                            .iter()
                            .any(|a| a.starts_with("-Xms") || a.starts_with("-XX:InitialHeapSize="))
                    {
                        vanilla_memory_mib(total, major)
                    } else {
                        recommended_memory_mib(total)
                    }
                }
                _ => settings.memory_mib,
            }
        });
        if instance.overrides.performance_flags && !selects_garbage_collector(&jvm_args) {
            jvm_args.extend(performance_jvm_args(memory_mib));
        }
        let probe_profile = (vanilla_mode != VanillaMode::Legacy).then(|| {
            JvmProfile::for_vanilla(
                vanilla_mode,
                major,
                memory_mib,
                std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get),
                &jvm_args,
            )
        });
        let java = self
            .dependencies
            .java
            .resolve(
                JavaRequirement {
                    major,
                    minecraft_version: &instance.minecraft_version,
                    loader: &instance.loader,
                    probe_profile,
                },
                custom_java.as_deref(),
                cancellation,
            )
            .await?;
        jvm_args.extend(
            java.tested_profile
                .arguments()
                .iter()
                .copied()
                .map(String::from),
        );
        instance.overrides.extra_jvm_args = jvm_args;
        Ok((java, memory_mib))
    }

    async fn prepare_manifest(
        &self,
        instance: InstanceManifest,
        profile_id: Uuid,
        settings: GlobalSettings,
        instance_directory: PathBuf,
        intent: LaunchIntent,
        cancellation: CancellationToken,
    ) -> Result<LaunchPlan> {
        let mut instance = instance;
        let vanilla_mode = intent.vanilla_mode(instance.loader.loader_type, settings.vanilla_mode);
        let assets = if vanilla_mode == VanillaMode::Legacy {
            AssetVerification::Full
        } else {
            AssetVerification::ReuseVerified
        };
        let profile = self.load_profile(profile_id).await?;
        let progress = &self.dependencies.progress;
        progress.stage(LaunchStage::Minecraft);
        let installation = self
            .dependencies
            .minecraft
            .install(&instance.minecraft_version, assets, cancellation.clone())
            .await?;
        let game_directory = instance_directory.join("minecraft");
        progress.stage(LaunchStage::Resources);
        self.dependencies
            .instance_assets
            .prepare(&installation, &game_directory, cancellation.clone())
            .await?;
        instance
            .overrides
            .extra_game_args
            .extend(settings.game_window.game_args());
        let measure_vanilla =
            settings.measure_vanilla && intent.normal_vanilla(instance.loader.loader_type);
        progress.stage(LaunchStage::Java);
        let (java, memory_mib) = self
            .prepare_java(
                &mut instance,
                settings,
                vanilla_mode,
                installation.required_java_major,
                cancellation.clone(),
            )
            .await?;
        let session = self
            .dependencies
            .authentication
            .create_session(&profile)
            .await?;
        progress.stage(LaunchStage::Loader);
        let loader = self
            .dependencies
            .loaders
            .provider(instance.loader.loader_type)?
            .install(
                &LoaderInstallRequest {
                    minecraft_version: instance.minecraft_version.clone(),
                    loader_version: instance.loader.version.clone(),
                    instance_directory,
                    java_executable: Some(java.executable.clone()),
                },
                cancellation,
            )
            .await?;
        self.dependencies
            .planner
            .create_plan(LaunchRequest {
                instance: &instance,
                session: &session,
                java: &java,
                memory_mib,
                vanilla_mode,
                measure_vanilla,
                installation: &installation,
                loader: &loader,
                game_directory: &game_directory,
            })
            .await
    }

    pub async fn run(
        &self,
        instance_id: Uuid,
        profile_id: Uuid,
        cancellation: CancellationToken,
    ) -> Result<ProcessExit> {
        let plan = self
            .prepare(
                instance_id,
                profile_id,
                LaunchIntent::Play,
                cancellation.clone(),
            )
            .await?;
        self.dependencies.runner.run(&plan, cancellation).await
    }

    pub async fn run_version(
        &self,
        minecraft_version: String,
        loader_type: LoaderType,
        profile_id: Uuid,
        cancellation: CancellationToken,
    ) -> Result<ProcessExit> {
        let plan = self
            .prepare_version(
                minecraft_version,
                loader_type,
                profile_id,
                LaunchIntent::Play,
                cancellation.clone(),
            )
            .await?;
        self.dependencies.runner.run(&plan, cancellation).await
    }

    /// Runs an already prepared plan, letting callers react between install and game start.
    pub async fn run_plan(
        &self,
        plan: &LaunchPlan,
        cancellation: CancellationToken,
    ) -> Result<ProcessExit> {
        self.dependencies.progress.stage(LaunchStage::Starting);
        self.dependencies.runner.run(plan, cancellation).await
    }

    /// Game folder of a quick-launch version, the same one its launch uses.
    pub fn version_game_directory(
        &self,
        minecraft_version: String,
        loader_type: LoaderType,
    ) -> Result<PathBuf> {
        let loader = if loader_type == LoaderType::Vanilla {
            LoaderSpec::vanilla()
        } else {
            // Only the loader type picks the folder; its version does not matter here.
            LoaderSpec {
                loader_type,
                version: Some("any".into()),
            }
        };
        let instance = quick_version_instance(minecraft_version, loader)?;
        Ok(self
            .dependencies
            .quick_launch_directory
            .join(instance.directory_name)
            .join("minecraft"))
    }

    pub async fn instance_game_directory(&self, instance_id: Uuid) -> Result<PathBuf> {
        let instance = self.load_instance(instance_id).await?;
        let settings = self.dependencies.settings.load().await?;
        Ok(settings
            .instances_directory
            .join(instance.directory_name)
            .join("minecraft"))
    }

    async fn quick_loader(
        &self,
        minecraft_version: &str,
        loader_type: LoaderType,
        cancellation: &CancellationToken,
    ) -> Result<LoaderSpec> {
        if loader_type == LoaderType::Vanilla {
            return Ok(LoaderSpec::vanilla());
        }
        let versions = self
            .dependencies
            .loaders
            .provider(loader_type)?
            .versions(minecraft_version, cancellation.clone())
            .await?;
        let version = versions
            .iter()
            .find(|version| version.stable)
            .or_else(|| versions.first())
            .ok_or_else(|| {
                DomainError::Incompatible(format!(
                    "{} недоступен для Minecraft {minecraft_version}.",
                    loader_name(loader_type)
                ))
            })?;
        Ok(LoaderSpec {
            loader_type,
            version: Some(version.version.clone()),
        })
    }

    async fn load_instance(&self, id: Uuid) -> Result<InstanceManifest> {
        let instance =
            self.dependencies
                .instances
                .get(id)
                .await?
                .ok_or_else(|| DomainError::NotFound {
                    entity: "instance",
                    id: id.to_string(),
                })?;
        validate_launchable_instance(&instance)?;
        Ok(instance)
    }

    async fn load_profile(&self, id: Uuid) -> Result<Profile> {
        self.dependencies
            .profiles
            .get(id)
            .await?
            .ok_or_else(|| DomainError::NotFound {
                entity: "profile",
                id: id.to_string(),
            })
    }
}

fn quick_version_instance(
    minecraft_version: String,
    loader: LoaderSpec,
) -> Result<InstanceManifest> {
    let now = Utc::now();
    // Vanilla keeps its original folder so existing quick-launch saves stay in place.
    let (display_name, directory_name) = if loader.loader_type == LoaderType::Vanilla {
        (
            format!("Minecraft {minecraft_version}"),
            minecraft_version.clone(),
        )
    } else {
        let name = loader_name(loader.loader_type);
        (
            format!("{name} {minecraft_version}"),
            format!("{}-{minecraft_version}", name.to_lowercase()),
        )
    };
    let instance = InstanceManifest {
        manifest_version: INSTANCE_MANIFEST_VERSION,
        id: Uuid::new_v4(),
        display_name,
        directory_name,
        created_at: now,
        updated_at: now,
        minecraft_version,
        loader,
        origin: InstanceOrigin::Local,
        icon: None,
        state: InstanceState::Ready,
        managed_mods: Vec::new(),
        changes: InstanceChangeSet::default(),
        overrides: InstanceOverrides::default(),
    };
    instance.validate()?;
    Ok(instance)
}

fn loader_name(loader_type: LoaderType) -> &'static str {
    match loader_type {
        LoaderType::Vanilla => "Minecraft",
        LoaderType::Fabric => "Fabric",
        LoaderType::Quilt => "Quilt",
        LoaderType::Forge => "Forge",
        LoaderType::NeoForge => "NeoForge",
    }
}

fn effective_java_executable(
    instance: &InstanceManifest,
    global: &JavaPreference,
) -> Option<String> {
    instance.overrides.java_executable.clone().or_else(|| {
        if let JavaPreference::Custom { executable } = global {
            Some(executable.to_string_lossy().into_owned())
        } else {
            None
        }
    })
}

fn validate_launchable_instance(instance: &InstanceManifest) -> Result<()> {
    if instance.state != InstanceState::Ready {
        return Err(DomainError::Conflict(format!(
            "instance {} is not ready",
            instance.display_name
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use chelauncher_domain::instance::LoaderType;

    use super::*;

    fn instance(loader_type: LoaderType) -> InstanceManifest {
        let now = Utc::now();
        InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: Uuid::new_v4(),
            display_name: "Test".into(),
            directory_name: "Test".into(),
            created_at: now,
            updated_at: now,
            minecraft_version: "1.21.1".into(),
            loader: LoaderSpec {
                loader_type,
                version: (loader_type != LoaderType::Vanilla).then(|| "1.0".into()),
            },
            origin: InstanceOrigin::Local,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: Vec::new(),
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        }
    }

    #[test]
    fn instance_java_override_has_priority_over_global_setting() {
        let mut instance = instance(LoaderType::Vanilla);
        instance.overrides.java_executable = Some("instance-java".into());
        let global = JavaPreference::Custom {
            executable: PathBuf::from("global-java"),
        };
        assert_eq!(
            effective_java_executable(&instance, &global).as_deref(),
            Some("instance-java")
        );
    }

    #[test]
    fn global_java_is_used_without_instance_override() {
        let instance = instance(LoaderType::Vanilla);
        let global = JavaPreference::Custom {
            executable: PathBuf::from("global-java"),
        };
        assert_eq!(
            effective_java_executable(&instance, &global).as_deref(),
            Some("global-java")
        );
    }

    #[test]
    fn instance_must_be_ready_before_loader_selection() {
        let mut instance = instance(LoaderType::Fabric);
        instance.state = InstanceState::Installing;
        let error = validate_launchable_instance(&instance).unwrap_err();
        assert_eq!(error.code(), chelauncher_domain::ErrorCode::Conflict);
    }
}

#[cfg(test)]
#[path = "quick_launch_tests.rs"]
mod quick_launch_tests;
