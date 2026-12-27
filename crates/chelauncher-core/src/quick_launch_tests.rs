use std::{
    collections::BTreeMap,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use async_trait::async_trait;

use super::*;
use crate::{LoaderLaunchMetadata, LoaderProvider, LoaderVersion, MinecraftInstallation};

#[derive(Debug, Default)]
struct LaunchProbe {
    plans: Mutex<Vec<LaunchPlan>>,
    instance_reads: AtomicUsize,
    preferences: Mutex<Option<GlobalSettings>>,
    checks: Mutex<Vec<AssetVerification>>,
    prepared: Mutex<Vec<(VanillaMode, bool, u32)>>,
}

fn player() -> Profile {
    Profile::offline("Player", Utc::now()).unwrap()
}

fn launcher(probe: Arc<LaunchProbe>) -> LaunchService {
    LaunchService::new(LaunchServiceDependencies {
        quick_launch_directory: PathBuf::from("test-data/minecraft/play"),
        instances: probe.clone(),
        profiles: probe.clone(),
        settings: probe.clone(),
        authentication: Arc::new(OfflineAuthenticationProvider),
        minecraft: probe.clone(),
        instance_assets: probe.clone(),
        java: probe.clone(),
        loaders: probe.clone(),
        planner: probe.clone(),
        runner: probe,
        progress: Arc::new(crate::SilentLaunchProgress),
        physical_memory_mib: Arc::new(std::sync::OnceLock::from(16_384)),
    })
}

#[async_trait]
impl InstanceRepository for LaunchProbe {
    async fn list(&self) -> Result<Vec<InstanceManifest>> {
        unreachable!()
    }
    async fn get(&self, id: Uuid) -> Result<Option<InstanceManifest>> {
        self.instance_reads.fetch_add(1, Ordering::SeqCst);
        let mut instance = quick_version_instance("1.21.1".into(), LoaderSpec::vanilla())?;
        instance.id = id;
        instance.directory_name = "library-pack".into();
        Ok(Some(instance))
    }
    async fn create_atomic(&self, _: &InstanceManifest) -> Result<()> {
        panic!("quick launch must never create a library instance")
    }
    async fn save_manifest(&self, _: &InstanceManifest) -> Result<()> {
        unreachable!()
    }
    async fn clone_atomic(&self, _: Uuid, _: &InstanceManifest) -> Result<()> {
        unreachable!()
    }
    async fn delete(&self, _: Uuid) -> Result<()> {
        unreachable!()
    }
}

#[async_trait]
impl ProfileRepository for LaunchProbe {
    async fn list(&self) -> Result<Vec<Profile>> {
        unreachable!()
    }
    async fn get(&self, id: Uuid) -> Result<Option<Profile>> {
        Ok((id == player().profile_id).then(player))
    }
    async fn save(&self, _: &Profile) -> Result<()> {
        unreachable!()
    }
    async fn delete(&self, _: Uuid) -> Result<()> {
        unreachable!()
    }
}

#[async_trait]
impl SettingsRepository for LaunchProbe {
    async fn load(&self) -> Result<GlobalSettings> {
        if let Some(settings) = self.preferences.lock().unwrap().clone() {
            return Ok(settings);
        }
        Ok(GlobalSettings {
            instances_directory: "test-data/instances".into(),
            memory_mib: 8192,
            memory_auto: false,
            vanilla_mode: VanillaMode::default(),
            measure_vanilla: false,
            java: JavaPreference::Custom {
                executable: "custom-java".into(),
            },
            concurrent_downloads: 4,
            check_updates_on_startup: false,
            game_window: chelauncher_domain::settings::GameWindow::default(),
            extra_jvm_args: vec![],
        })
    }
    async fn save(&self, value: &GlobalSettings) -> Result<()> {
        *self.preferences.lock().unwrap() = Some(value.clone());
        Ok(())
    }
}

#[async_trait]
impl MinecraftInstaller for LaunchProbe {
    async fn install(
        &self,
        version_id: &str,
        verification: crate::AssetVerification,
        _: CancellationToken,
    ) -> Result<MinecraftInstallation> {
        self.checks.lock().unwrap().push(verification);
        if !["1.21.1", "b1.7.3"].contains(&version_id) {
            return Err(DomainError::NotFound {
                entity: "Minecraft version",
                id: version_id.into(),
            });
        }
        Ok(MinecraftInstallation {
            version_id: version_id.into(),
            metadata_path: "metadata.json".into(),
            client_jar: "client.jar".into(),
            libraries: vec![],
            libraries_root: "libraries".into(),
            natives_directory: "natives".into(),
            assets_root: "assets".into(),
            asset_index_name: "test".into(),
            legacy_assets_directory: None,
            map_legacy_assets_to_resources: false,
            logging_config: None,
            main_class: "Minecraft".into(),
            required_java_major: 21,
        })
    }
}

#[async_trait]
impl InstanceAssetManager for LaunchProbe {
    async fn prepare(
        &self,
        _: &MinecraftInstallation,
        _: &Path,
        _: CancellationToken,
    ) -> Result<()> {
        Ok(())
    }
}

#[async_trait]
impl JavaRuntimeManager for LaunchProbe {
    async fn resolve(
        &self,
        requirement: JavaRequirement<'_>,
        custom: Option<&str>,
        _: CancellationToken,
    ) -> Result<JavaRuntime> {
        assert_eq!(custom, Some("custom-java"));
        assert!(["1.21.1", "b1.7.3"].contains(&requirement.minecraft_version));
        Ok(JavaRuntime {
            executable: "custom-java".into(),
            major_version: requirement.major,
            managed: false,
            tested_profile: JvmProfile::default(),
        })
    }
}

impl LoaderRegistry for LaunchProbe {
    fn provider(&self, loader_type: LoaderType) -> Result<Arc<dyn LoaderProvider>> {
        assert!(matches!(
            loader_type,
            LoaderType::Vanilla | LoaderType::Fabric
        ));
        Ok(Arc::new(Self::default()))
    }
}

#[async_trait]
impl LoaderProvider for LaunchProbe {
    fn loader_type(&self) -> LoaderType {
        LoaderType::Vanilla
    }
    async fn versions(&self, _: &str, _: CancellationToken) -> Result<Vec<LoaderVersion>> {
        Ok(vec![
            LoaderVersion {
                version: "0.17.0".into(),
                stable: false,
            },
            LoaderVersion {
                version: "0.16.0".into(),
                stable: true,
            },
        ])
    }
    async fn install(
        &self,
        request: &LoaderInstallRequest,
        _: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        assert!(matches!(
            request.loader_version.as_deref(),
            None | Some("0.16.0")
        ));
        Ok(LoaderLaunchMetadata {
            main_class: None,
            libraries: vec![],
            jvm_args: vec![],
            game_args: vec![],
        })
    }
}

#[async_trait]
impl LaunchPlanner for LaunchProbe {
    async fn create_plan(&self, request: LaunchRequest<'_>) -> Result<LaunchPlan> {
        self.prepared.lock().unwrap().push((
            request.vanilla_mode,
            request.measure_vanilla,
            request.memory_mib,
        ));
        assert_eq!(request.session.player_name, "Player");
        Ok(LaunchPlan {
            java_executable: request.java.executable.clone(),
            jvm_args: vec![],
            classpath: vec![request.installation.client_jar.clone()],
            main_class: request.installation.main_class.clone(),
            game_args: vec![request.instance.minecraft_version.clone()],
            environment: BTreeMap::new(),
            working_directory: request.game_directory.to_path_buf(),
            redacted_argument_indexes: vec![],
            vanilla: chelauncher_domain::launch::VanillaFeatures::default(),
        })
    }
}

#[async_trait]
impl ProcessRunner for LaunchProbe {
    async fn run(&self, plan: &LaunchPlan, _: CancellationToken) -> Result<ProcessExit> {
        self.plans.lock().unwrap().push(plan.clone());
        Ok(ProcessExit::finished(Some(0), true))
    }
}

#[tokio::test]
async fn cjava_is_shared_by_vanilla_launches_only_and_safe_retry_is_temporary() {
    use AssetVerification::{Full, ReuseVerified};

    let probe = Arc::new(LaunchProbe::default());
    let launcher = launcher(probe.clone());
    let settings = SettingsService::new(probe.clone());
    let mut automatic = settings.get().await.unwrap();
    automatic.memory_auto = true;
    SettingsRepository::save(probe.as_ref(), &automatic)
        .await
        .unwrap();
    settings
        .set_vanilla_options(VanillaMode::Cjava, true)
        .await
        .unwrap();
    let quick = |loader, intent| {
        launcher.prepare_version(
            "1.21.1".into(),
            loader,
            player().profile_id,
            intent,
            CancellationToken::new(),
        )
    };
    quick(LoaderType::Vanilla, LaunchIntent::Play)
        .await
        .unwrap();
    quick(LoaderType::Vanilla, LaunchIntent::Repair)
        .await
        .unwrap();
    quick(LoaderType::Vanilla, LaunchIntent::WithoutOptimizations)
        .await
        .unwrap();
    quick(LoaderType::Fabric, LaunchIntent::Play).await.unwrap();
    launcher
        .prepare(
            Uuid::new_v4(),
            player().profile_id,
            LaunchIntent::Play,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    settings
        .set_vanilla_options(VanillaMode::Legacy, true)
        .await
        .unwrap();
    quick(LoaderType::Vanilla, LaunchIntent::Play)
        .await
        .unwrap();
    let mut manual = settings.get().await.unwrap();
    manual.memory_auto = false;
    SettingsRepository::save(probe.as_ref(), &manual)
        .await
        .unwrap();
    settings
        .set_vanilla_options(VanillaMode::Cjava, false)
        .await
        .unwrap();
    quick(LoaderType::Vanilla, LaunchIntent::Play)
        .await
        .unwrap();
    let original = recommended_memory_mib(16_384);
    let unchanged = (VanillaMode::Legacy, false, original);
    assert_eq!(
        probe.prepared.lock().unwrap().as_slice(),
        &[
            (VanillaMode::Cjava, true, 4096),
            unchanged,
            unchanged,
            unchanged,
            (VanillaMode::Cjava, true, 4096),
            (VanillaMode::Legacy, true, original),
            (VanillaMode::Cjava, false, 8192),
        ]
    );
    assert_eq!(
        probe.checks.lock().unwrap().as_slice(),
        &[
            ReuseVerified,
            Full,
            Full,
            Full,
            ReuseVerified,
            Full,
            ReuseVerified
        ]
    );
}

#[tokio::test]
async fn quick_launch_reuses_version_saves_without_touching_the_library() {
    let probe = Arc::new(LaunchProbe::default());
    let launcher = launcher(probe.clone());
    for version in ["1.21.1", "1.21.1", "b1.7.3"] {
        assert!(
            launcher
                .run_version(
                    version.into(),
                    LoaderType::Vanilla,
                    player().profile_id,
                    CancellationToken::new()
                )
                .await
                .unwrap()
                .success
        );
    }
    assert_eq!(probe.instance_reads.load(Ordering::SeqCst), 0);
    let plans = probe.plans.lock().unwrap();
    assert_eq!(
        plans[0].working_directory,
        PathBuf::from("test-data/minecraft/play/1.21.1/minecraft")
    );
    assert_eq!(plans[0].working_directory, plans[1].working_directory);
    assert_eq!(
        plans[2].working_directory,
        PathBuf::from("test-data/minecraft/play/b1.7.3/minecraft")
    );
}

#[tokio::test]
async fn library_instances_keep_their_existing_game_directory() {
    let probe = Arc::new(LaunchProbe::default());
    launcher(probe.clone())
        .run(
            Uuid::new_v4(),
            player().profile_id,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(probe.instance_reads.load(Ordering::SeqCst), 1);
    assert_eq!(
        probe.plans.lock().unwrap()[0].working_directory,
        PathBuf::from("test-data/instances/library-pack/minecraft")
    );
}

#[tokio::test]
async fn quick_launch_rejects_unsafe_or_unknown_versions_and_missing_profiles() {
    let probe = Arc::new(LaunchProbe::default());
    let launcher = launcher(probe.clone());
    for version in ["../escape", "C:\\escape", "unknown-version"] {
        assert!(
            launcher
                .run_version(
                    version.into(),
                    LoaderType::Vanilla,
                    player().profile_id,
                    CancellationToken::new()
                )
                .await
                .is_err()
        );
    }
    assert!(
        launcher
            .run_version(
                "1.21.1".into(),
                LoaderType::Vanilla,
                Uuid::new_v4(),
                CancellationToken::new(),
            )
            .await
            .is_err()
    );
    assert_eq!(probe.plans.lock().unwrap().len(), 0);
    assert_eq!(probe.instance_reads.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn quick_fabric_launch_uses_stable_loader_in_its_own_folder() {
    let probe = Arc::new(LaunchProbe::default());
    let launcher = launcher(probe.clone());
    launcher
        .run_version(
            "1.21.1".into(),
            LoaderType::Fabric,
            player().profile_id,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        probe.plans.lock().unwrap()[0].working_directory,
        PathBuf::from("test-data/minecraft/play/fabric-1.21.1/minecraft")
    );
    assert_eq!(
        launcher
            .version_game_directory("1.21.1".into(), LoaderType::Fabric)
            .unwrap(),
        PathBuf::from("test-data/minecraft/play/fabric-1.21.1/minecraft")
    );
    assert_eq!(probe.instance_reads.load(Ordering::SeqCst), 0);
}
