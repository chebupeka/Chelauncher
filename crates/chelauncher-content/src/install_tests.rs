use super::*;
use crate::test_support::{mock_api, mock_sources, project_summaries, raw_file};
use crate::{BoostOptions, RenderEngine};
use async_trait::async_trait;
use chelauncher_core::{
    DownloadRequest, LoaderInstallRequest, LoaderLaunchMetadata, LoaderProvider, LoaderVersion,
};
use chelauncher_platform::SafeZipExtractor;
use chelauncher_storage::SqliteStore;
use std::{
    collections::HashMap,
    io::{Cursor, Write},
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};

#[path = "dependency_install_tests.rs"]
mod dependency_install;
#[path = "feature_tests.rs"]
mod features;

struct TestLoader;
#[async_trait]
impl LoaderProvider for TestLoader {
    fn loader_type(&self) -> LoaderType {
        LoaderType::Fabric
    }
    async fn versions(&self, _: &str, _: CancellationToken) -> Result<Vec<LoaderVersion>> {
        Ok(vec![LoaderVersion {
            version: "0.16.14".into(),
            stable: true,
        }])
    }
    async fn install(
        &self,
        _: &LoaderInstallRequest,
        _: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        unreachable!()
    }
}
struct TestLoaders;
impl LoaderRegistry for TestLoaders {
    fn provider(&self, kind: LoaderType) -> Result<Arc<dyn LoaderProvider>> {
        if matches!(kind, LoaderType::Fabric | LoaderType::Vanilla) {
            Ok(Arc::new(TestLoader))
        } else {
            Err(DomainError::Incompatible("unsupported loader".into()))
        }
    }
}

struct TestDownloads {
    pack: Vec<u8>,
    fail_root: bool,
}
#[async_trait]
impl DownloadManager for TestDownloads {
    async fn download(&self, request: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
        if request.url.host_str() == Some("edge.forgecdn.net") {
            assert_eq!(request.headers.get("x-api-key").unwrap(), "test-key");
            assert_eq!(request.sensitive_header_names, ["x-api-key"]);
        } else {
            assert!(
                request.headers.is_empty(),
                "the CurseForge key must not leave its CDN"
            );
        }
        if self.fail_root && request.destination.file_name().unwrap() == "root.jar" {
            return Err(DomainError::ExternalServiceUnavailable(
                "simulated download failure".into(),
            ));
        }
        tokio::fs::create_dir_all(request.destination.parent().unwrap())
            .await
            .unwrap();
        let bytes = if request.destination.file_name().unwrap() == "pack.zip" {
            self.pack.as_slice()
        } else {
            b"jar"
        };
        tokio::fs::write(&request.destination, bytes).await.unwrap();
        Ok(request.destination.clone())
    }
}

async fn fixture(
    pack: Vec<u8>,
    fail_root: bool,
) -> (tempfile::TempDir, Arc<SqliteStore>, CurseForgeInstaller) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("instances");
    let scratch = temp.path().join("temp");
    tokio::fs::create_dir_all(&scratch).await.unwrap();
    let store = Arc::new(
        SqliteStore::open(temp.path().join("state.db"), root.clone())
            .await
            .unwrap(),
    );
    let installer = CurseForgeInstaller::new(
        store.clone(),
        Arc::new(TestDownloads { pack, fail_root }),
        Arc::new(SafeZipExtractor),
        Arc::new(TestLoaders),
        root,
        scratch,
    );
    (temp, store, installer)
}

fn seed_instance() -> InstanceManifest {
    let now = Utc::now();
    InstanceManifest {
        manifest_version: 1,
        id: Uuid::new_v4(),
        display_name: "Test".into(),
        directory_name: "Test".into(),
        created_at: now,
        updated_at: now,
        minecraft_version: "1.20.1".into(),
        loader: LoaderSpec {
            loader_type: LoaderType::Fabric,
            version: Some("0.16.14".into()),
        },
        origin: InstanceOrigin::Local,
        icon: None,
        state: InstanceState::Ready,
        managed_mods: vec![],
        changes: InstanceChangeSet::default(),
        overrides: InstanceOverrides::default(),
    }
}

fn mod_routes() -> HashMap<String, serde_json::Value> {
    let mut root = raw_file(1, 10, "root.jar");
    root["dependencies"] = serde_json::json!([{ "modId": 2, "relationType": 3 }]);
    HashMap::from([
        (
            "/v1/mods/1".into(),
            serde_json::json!({ "data": { "id": 1, "name": "Root", "summary": "", "classId": 6 } }),
        ),
        (
            "/v1/mods/1/files/10".into(),
            serde_json::json!({ "data": root }),
        ),
        (
            "/v1/mods/2".into(),
            serde_json::json!({ "data": { "id": 2, "name": "Dep", "summary": "", "classId": 6 } }),
        ),
        (
            "/v1/mods/2/files".into(),
            serde_json::json!({ "data": [raw_file(2, 20, "dep.jar")], "pagination": { "totalCount": 1 } }),
        ),
        (
            "/v1/mods/2/files/20".into(),
            serde_json::json!({ "data": raw_file(2, 20, "dep.jar") }),
        ),
    ])
}

fn pack_archive(loader: &str) -> Vec<u8> {
    pack_archive_with(
        loader,
        &serde_json::json!([{ "projectID": 2, "fileID": 20, "required": true }, { "projectID": 3, "fileID": 30, "required": false }]),
        &[],
    )
}

fn pack_archive_with(
    loader: &str,
    files: &serde_json::Value,
    entries: &[(&str, &[u8])],
) -> Vec<u8> {
    let json = serde_json::json!({ "manifestType": "minecraftModpack", "manifestVersion": 1, "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": loader, "primary": true }] }, "files": files, "overrides": "overrides" });
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(json.to_string().as_bytes()).unwrap();
    zip.start_file("overrides/config/test.txt", options)
        .unwrap();
    zip.write_all(b"author settings").unwrap();
    for (name, bytes) in entries {
        zip.start_file(*name, options).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn pack_routes() -> HashMap<String, serde_json::Value> {
    HashMap::from([
        (
            "/v1/mods/100".into(),
            serde_json::json!({ "data": { "id": 100, "name": "Pack", "summary": "", "classId": 4471 } }),
        ),
        (
            "/v1/mods/100/files/1000".into(),
            serde_json::json!({ "data": raw_file(100, 1000, "pack.zip") }),
        ),
        (
            "/v1/mods/2/files/20".into(),
            serde_json::json!({ "data": raw_file(2, 20, "dep.jar") }),
        ),
        ("/v1/mods".into(), project_summaries(&[(2, "Dep", 6)])),
    ])
}

#[tokio::test]
async fn installs_required_dependency_before_root_and_persists_tracking() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(mod_routes());
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "curseforge",
            "1",
            Some("10"),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(result.managed_mods[0].project_id, Some(2));
    assert_eq!(
        result.managed_mods[1].required_dependencies,
        [result.managed_mods[0].id]
    );
    assert!(result.managed_mods[1].manually_installed);
    assert!(!result.managed_mods[0].manually_installed);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), result);
    assert_eq!(
        tokio::fs::read(temp.path().join("instances/Test/minecraft/mods/root.jar"))
            .await
            .unwrap(),
        b"jar"
    );
}

#[tokio::test]
async fn manifest_locks_are_shared_by_clones_and_isolated_by_instance() {
    use futures_util::FutureExt;
    let (_temp, _store, installer) = fixture(vec![], false).await;
    let other = installer.clone();
    let id = Uuid::new_v4();
    let first = installer.lock_manifest(id).await;
    let mut queued = Box::pin(other.lock_manifest(id));
    assert!(futures_util::poll!(&mut queued).is_pending());
    // Acquiring and releasing other locks must not split the original queue.
    assert!(other.lock_manifest(Uuid::new_v4()).now_or_never().is_some());
    drop(first);
    let second = queued.now_or_never().unwrap();
    assert!(installer.lock_manifest(id).now_or_never().is_none());
    drop(second);

    for _ in 0..50 {
        drop(installer.lock_manifest(Uuid::new_v4()).await);
    }
    let _last = other.lock_manifest(id).await;
    assert_eq!(installer.manifest_locks.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn parallel_installs_share_dependency_without_losing_mods() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = mod_routes();
    let mut second = raw_file(3, 30, "second.jar");
    second["dependencies"] = serde_json::json!([{ "modId": 2, "relationType": 3 }]);
    routes.insert(
        "/v1/mods/3".into(),
        serde_json::json!({ "data": { "id": 3, "name": "Second", "summary": "", "classId": 6 } }),
    );
    routes.insert(
        "/v1/mods/3/files/30".into(),
        serde_json::json!({ "data": second }),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let (first, second) = tokio::join!(
        installer.install_mod(
            &sources,
            instance.id,
            "curseforge",
            "1",
            Some("10"),
            CancellationToken::new()
        ),
        installer.install_mod(
            &sources,
            instance.id,
            "curseforge",
            "3",
            Some("30"),
            CancellationToken::new()
        ),
    );
    first.unwrap();
    second.unwrap();
    let saved = store.get(instance.id).await.unwrap().unwrap();
    let mut projects = saved
        .managed_mods
        .iter()
        .filter_map(|item| item.project_id)
        .collect::<Vec<_>>();
    projects.sort_unstable();
    assert_eq!(projects, [1, 2, 3]);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    for name in ["root.jar", "dep.jar", "second.jar"] {
        assert!(mods.join(name).exists(), "{name} is missing");
    }
}

#[tokio::test]
async fn download_failure_leaves_instance_and_mods_unchanged() {
    let (temp, store, installer) = fixture(vec![], true).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(mod_routes());
    assert!(
        installer
            .install_mod(
                &sources,
                instance.id,
                "curseforge",
                "1",
                Some("10"),
                CancellationToken::new()
            )
            .await
            .is_err()
    );
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
    assert!(
        !temp
            .path()
            .join("instances/Test/minecraft/mods/dep.jar")
            .exists()
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("temp")).unwrap().count(),
        0
    );
}

// Hold each request until the test injects a failure or cancels an install.
// The counters make the checks independent of network speed and scheduling.
struct BlockedDownloads {
    started: tokio::sync::Semaphore,
    fail: tokio::sync::Notify,
    exited: AtomicUsize,
}

#[async_trait]
impl DownloadManager for BlockedDownloads {
    async fn download(&self, _: &DownloadRequest, token: CancellationToken) -> Result<PathBuf> {
        self.started.add_permits(1);
        let error = tokio::select! {
            () = token.cancelled() => DomainError::Conflict("cancelled".into()),
            () = self.fail.notified() => DomainError::Io("disk full".into()),
        };
        self.exited.fetch_add(1, Ordering::SeqCst);
        Err(error)
    }
}

async fn batch_fixture() -> (Arc<dyn ContentSource>, Vec<ContentFile>) {
    let data = (1..=TOTAL_MOD_DOWNLOADS + 2)
        .map(|index| raw_file(1, index as u64, &format!("file-{index}.jar")))
        .collect::<Vec<_>>();
    let (_api, provider) = mock_api(HashMap::from([(
        "/v1/mods/1/files".into(),
        serde_json::json!({ "data": data, "pagination": { "totalCount": data.len() } }),
    )]));
    let files = provider
        .files("1", None, None, CancellationToken::new())
        .await
        .unwrap();
    (provider, files)
}

#[tokio::test]
async fn parallel_file_downloads_drain_writers_and_stop_queuing_on_error() {
    let (temp, _store, mut installer) = fixture(vec![], false).await;
    let (source, files) = batch_fixture().await;
    let providers = [source];
    let blocked = Arc::new(BlockedDownloads {
        started: tokio::sync::Semaphore::new(0),
        fail: tokio::sync::Notify::new(),
        exited: AtomicUsize::new(0),
    });
    installer.downloads = blocked.clone();
    let token = CancellationToken::new();
    let destination = temp.path().join("first");
    let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            installer.download_files(&providers, &files, &destination, token.clone()),
            async {
                blocked
                    .started
                    .acquire_many(u32::try_from(PARALLEL_MOD_DOWNLOADS).unwrap())
                    .await
                    .unwrap()
                    .forget();
                blocked.fail.notify_one();
            }
        )
    })
    .await
    .unwrap();
    assert!(matches!(result, Err(DomainError::Io(reason)) if reason == "disk full"));
    assert!(!token.is_cancelled());
    assert_eq!(
        blocked.exited.load(Ordering::SeqCst),
        PARALLEL_MOD_DOWNLOADS
    );
    assert_eq!(blocked.started.available_permits(), 0);

    // Two batches can run together, with a shared cap. Cancelling the parent
    // stops the active transfers and any requests waiting for a shared slot.
    let other = temp.path().join("other");
    let (a, b, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(
            installer.download_files(&providers, &files, &destination, token.clone()),
            installer.download_files(&providers, &files, &other, token.clone()),
            async {
                blocked
                    .started
                    .acquire_many(u32::try_from(TOTAL_MOD_DOWNLOADS).unwrap())
                    .await
                    .unwrap()
                    .forget();
                token.cancel();
            }
        )
    })
    .await
    .unwrap();
    assert!(a.is_err() && b.is_err());
    assert_eq!(
        blocked.exited.load(Ordering::SeqCst),
        PARALLEL_MOD_DOWNLOADS + TOTAL_MOD_DOWNLOADS
    );
    assert_eq!(
        installer.download_slots.available_permits(),
        TOTAL_MOD_DOWNLOADS
    );
}

#[tokio::test]
async fn batch_preflight_rejects_late_collisions_before_any_writes() {
    let (temp, _store, installer) = fixture(vec![], false).await;
    let (source, mut files) = batch_fixture().await;
    let providers = [source];
    let destination = temp.path().join("mods");
    let first = destination.join(&files[0].filename);
    let duplicate = files[0].filename.to_uppercase();
    let last = files.len() - 1;
    files[last].filename = duplicate;
    assert!(matches!(
        installer
            .download_files(&providers, &files, &destination, CancellationToken::new())
            .await,
        Err(DomainError::Conflict(_))
    ));
    assert!(!first.exists());

    files[last].filename = "bundled.jar".into();
    tokio::fs::create_dir_all(&destination).await.unwrap();
    let original = destination.join("bundled.jar");
    tokio::fs::write(&original, b"preserve").await.unwrap();
    assert!(matches!(
        installer
            .download_files(&providers, &files, &destination, CancellationToken::new())
            .await,
        Err(DomainError::Conflict(_))
    ));
    assert!(!first.exists());
    assert_eq!(tokio::fs::read(original).await.unwrap(), b"preserve");
}

#[tokio::test]
async fn pack_file_lookup_preserves_manifest_order_and_rejects_a_missing_pin() {
    let ids = [12, 4, 17, 7, 9, 8, 2, 1, 21];
    let mut routes = HashMap::new();
    let mut manifest: PackManifest = serde_json::from_value(serde_json::json!({
        "manifestType": "minecraftModpack", "manifestVersion": 1,
        "minecraft": { "version": "1.20.1" }, "files": [], "overrides": "overrides"
    }))
    .unwrap();
    for id in ids {
        manifest.files.push(PackFile {
            project_id: id,
            file_id: id * 10,
            required: true,
        });
        routes.insert(
            format!("/v1/mods/{id}/files/{}", id * 10),
            serde_json::json!({
                "data": raw_file(id, id * 10, &format!("file-{id}.jar"))
            }),
        );
    }
    routes.insert("/v1/mods".into(), project_summaries(&[]));
    manifest.files.push(PackFile {
        project_id: 3,
        file_id: 30,
        required: false,
    });
    let (api, provider) = mock_api(routes);
    let token = CancellationToken::new();
    let (mods, _, _) = pack_files(&provider, &manifest, &token).await.unwrap();
    assert_eq!(
        mods.into_iter()
            .map(|file| file.project_id)
            .collect::<Vec<_>>(),
        ids.map(|id| id.to_string())
    );
    assert!(api.requests("/v1/mods/3/files/30").is_empty());
    manifest.files.last_mut().unwrap().required = true;
    assert!(matches!(
        pack_files(&provider, &manifest, &token).await,
        Err(DomainError::NotFound { .. })
    ));
    token.cancel();
    assert!(matches!(
        pack_files(&provider, &manifest, &token).await,
        Err(DomainError::Conflict(_))
    ));
    assert_eq!(api.requests("/v1/mods/3/files/30").len(), 1);
}

#[tokio::test]
async fn collision_rolls_back_earlier_dependency_and_preserves_manual_file() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let manual = temp.path().join("instances/Test/minecraft/mods/root.jar");
    tokio::fs::write(&manual, b"manual").await.unwrap();
    let (_api, _provider, sources) = mock_sources(mod_routes());
    assert!(matches!(
        installer
            .install_mod(
                &sources,
                instance.id,
                "curseforge",
                "1",
                Some("10"),
                CancellationToken::new()
            )
            .await,
        Err(DomainError::Conflict(_))
    ));
    assert_eq!(tokio::fs::read(manual).await.unwrap(), b"manual");
    assert!(
        !temp
            .path()
            .join("instances/Test/minecraft/mods/dep.jar")
            .exists()
    );
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
}

#[tokio::test]
async fn imports_pinned_pack_and_overrides_without_optional_files() {
    let (temp, store, installer) = fixture(pack_archive("fabric-0.16.14"), false).await;
    let (_api, provider) = mock_api(pack_routes());
    let instance = installer
        .install_modpack(
            provider,
            "100",
            "1000",
            "Pack".into(),
            "Pack".into(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(instance.loader.version.as_deref(), Some("0.16.14"));
    assert_eq!(
        instance.origin,
        InstanceOrigin::CurseForge {
            project_id: 100,
            file_id: 1000
        }
    );
    assert_eq!(instance.managed_mods.len(), 1);
    assert_eq!(
        instance.managed_mods[0].project_name.as_deref(),
        Some("Dep")
    );
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
    assert_eq!(
        tokio::fs::read(temp.path().join("instances/Pack/minecraft/config/test.txt"))
            .await
            .unwrap(),
        b"author settings"
    );
    assert!(
        temp.path()
            .join("instances/Pack/minecraft/mods/dep.jar")
            .exists()
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("temp")).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn unsupported_pack_never_creates_an_instance() {
    let (temp, store, installer) = fixture(pack_archive("forge-47.1.0"), false).await;
    let (_api, provider) = mock_api(pack_routes());
    assert!(matches!(
        installer
            .install_modpack(
                provider,
                "100",
                "1000",
                "Pack".into(),
                "Pack".into(),
                CancellationToken::new()
            )
            .await,
        Err(DomainError::Incompatible(_))
    ));
    assert_eq!(store.list().await.unwrap().len(), 0);
    assert!(!temp.path().join("instances/Pack").exists());
}

/// Serves the given archives by file name and a stand-in JAR for everything else.
struct ServedDownloads(HashMap<&'static str, Vec<u8>>);
#[async_trait]
impl DownloadManager for ServedDownloads {
    async fn download(&self, request: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
        let name = request.destination.file_name().unwrap().to_str().unwrap();
        tokio::fs::create_dir_all(request.destination.parent().unwrap())
            .await
            .unwrap();
        let bytes = self.0.get(name).map_or(b"jar".as_slice(), Vec::as_slice);
        tokio::fs::write(&request.destination, bytes).await.unwrap();
        Ok(request.destination.clone())
    }
}

async fn served_fixture(
    files: HashMap<&'static str, Vec<u8>>,
) -> (tempfile::TempDir, Arc<SqliteStore>, CurseForgeInstaller) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("instances");
    let scratch = temp.path().join("temp");
    tokio::fs::create_dir_all(&scratch).await.unwrap();
    let store = Arc::new(
        SqliteStore::open(temp.path().join("state.db"), root.clone())
            .await
            .unwrap(),
    );
    let installer = CurseForgeInstaller::new(
        store.clone(),
        Arc::new(ServedDownloads(files)),
        Arc::new(SafeZipExtractor),
        Arc::new(TestLoaders),
        root,
        scratch,
    );
    (temp, store, installer)
}

fn world_archive() -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "Skyblock/level.dat",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.write_all(b"nbt").unwrap();
    zip.finish().unwrap().into_inner()
}

fn pack_project_routes() -> HashMap<String, serde_json::Value> {
    HashMap::from([
        (
            "/v1/mods/100".into(),
            serde_json::json!({ "data": { "id": 100, "name": "Pack", "summary": "", "classId": 4471 } }),
        ),
        (
            "/v1/mods/100/files/1000".into(),
            serde_json::json!({ "data": raw_file(100, 1000, "pack.zip") }),
        ),
    ])
}

#[tokio::test]
async fn pack_places_packs_shaders_and_maps_beside_named_mods() {
    let files = [2, 5, 6, 7, 8]
        .iter()
        .map(|project| serde_json::json!({ "projectID": project, "fileID": project * 10, "required": true }))
        .collect::<serde_json::Value>();
    let pack = pack_archive_with(
        "fabric-0.16.14",
        &files,
        &[(
            "overrides/resourcepacks/Fresh Animations.zip",
            b"author copy",
        )],
    );
    let (temp, _store, installer) = served_fixture(HashMap::from([
        ("pack.zip", pack),
        ("world.zip", world_archive()),
    ]))
    .await;
    let mut routes = pack_project_routes();
    for (project, name) in [
        (2, "sodium.jar"),
        (5, "Fresh Animations.zip"),
        (6, "Complementary.zip"),
        (7, "world.zip"),
        (8, "datapack.zip"),
    ] {
        routes.insert(
            format!("/v1/mods/{project}/files/{}", project * 10),
            serde_json::json!({ "data": raw_file(project, project * 10, name) }),
        );
    }
    routes.insert(
        "/v1/mods".into(),
        project_summaries(&[
            (2, "Sodium", 6),
            (5, "Fresh Animations", 12),
            (6, "Complementary Shaders", 6552),
            (7, "Sky Map", 17),
            (8, "Terralith Datapack", 6945),
        ]),
    );
    routes.extend(modrinth_mod(
        "AANobbMI",
        "sodium",
        "Sodium",
        "sodium-mr.jar",
    ));
    let (_api, provider, sources) = mock_sources(routes);
    let instance = installer
        .install_modpack(
            provider,
            "100",
            "1000",
            "Pack".into(),
            "Pack".into(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(instance.managed_mods.len(), 1, "only mods are tracked");
    assert_eq!(
        instance.managed_mods[0].project_name.as_deref(),
        Some("Sodium")
    );
    assert!(instance.managed_mods[0].manually_installed);
    let game = temp.path().join("instances/Pack/minecraft");
    assert!(game.join("mods/sodium.jar").exists());
    assert!(game.join("shaderpacks/Complementary.zip").exists());
    assert!(game.join("saves/Skyblock/level.dat").exists());
    // The copy the author shipped in overrides is kept.
    assert_eq!(
        tokio::fs::read(game.join("resourcepacks/Fresh Animations.zip"))
            .await
            .unwrap(),
        b"author copy"
    );
    for folder in ["mods", "resourcepacks", "shaderpacks", "datapacks"] {
        assert!(!game.join(folder).join("datapack.zip").exists());
    }
    assert_eq!(
        std::fs::read_dir(temp.path().join("temp")).unwrap().count(),
        0
    );

    // The pack's Sodium is recognized, so FPS boost keeps it instead of adding a second one.
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.engine.as_deref(), Some("Sodium"));
    assert!(report.already_present.contains(&"Sodium".to_string()));
    assert!(!game.join("mods/sodium-mr.jar").exists());
}

#[tokio::test]
async fn pack_installs_its_mods_when_the_project_lookup_fails() {
    let files = serde_json::json!([{ "projectID": 2, "fileID": 20, "required": true }, { "projectID": 5, "fileID": 50, "required": true }]);
    let pack = pack_archive_with("fabric-0.16.14", &files, &[]);
    let (temp, _store, installer) = fixture(pack, false).await;
    let mut routes = pack_routes();
    routes.insert(
        "/v1/mods/5/files/50".into(),
        serde_json::json!({ "data": raw_file(5, 50, "Fresh Animations.zip") }),
    );
    // The batch lookup keeps failing, as on an overloaded site or a broken VPN.
    routes.insert("/v1/mods".into(), crate::test_support::failure(503));
    let (api, provider) = mock_api(routes);
    let instance = installer
        .install_modpack(
            provider,
            "100",
            "1000",
            "Pack".into(),
            "Pack".into(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(
        api.requests("/v1/mods").len() > 1,
        "a failed batch is asked again"
    );
    assert_eq!(instance.managed_mods.len(), 1);
    assert_eq!(instance.managed_mods[0].project_id, Some(2));
    assert!(instance.managed_mods[0].project_name.is_none());
    let game = temp.path().join("instances/Pack/minecraft");
    assert!(game.join("mods/dep.jar").exists());
    // Without its class the archive has no known place, and it is no mod.
    for folder in ["mods", "resourcepacks", "shaderpacks"] {
        assert!(!game.join(folder).join("Fresh Animations.zip").exists());
    }
}

fn zip_archive(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[tokio::test]
async fn pack_keeps_every_usable_map_and_leaves_out_broken_ones() {
    let projects: [(u64, &str, &str, u32); 6] = [
        (2, "sodium.jar", "Sodium", 6),
        (7, "world.zip", "Sky Map", 17),
        // Another author's map under the same file name.
        (8, "world.zip", "Other Map", 17),
        (9, "nested.zip", "Nested Map", 17),
        (10, "empty.zip", "Empty Map", 17),
        (11, "broken.zip", "Broken Map", 17),
    ];
    let files = projects
        .iter()
        .map(|(project, ..)| serde_json::json!({ "projectID": project, "fileID": project * 10, "required": true }))
        .collect::<serde_json::Value>();
    let pack = pack_archive_with("fabric-0.16.14", &files, &[]);
    // broken.zip is served as the stand-in JAR: no archive at all.
    let (temp, _store, installer) = served_fixture(HashMap::from([
        ("pack.zip", pack),
        ("world.zip", world_archive()),
        (
            "nested.zip",
            zip_archive(&[
                ("SkyMap/readme.txt", b"read me"),
                ("SkyMap/SkyMap World/level.dat", b"nbt"),
            ]),
        ),
        (
            "empty.zip",
            zip_archive(&[("readme.txt", b"no world here")]),
        ),
    ]))
    .await;
    let mut routes = pack_project_routes();
    for (project, file, ..) in projects {
        routes.insert(
            format!("/v1/mods/{project}/files/{}", project * 10),
            serde_json::json!({ "data": raw_file(project, project * 10, file) }),
        );
    }
    let summaries = projects
        .iter()
        .map(|(project, _, name, class)| (*project, *name, *class))
        .collect::<Vec<_>>();
    routes.insert("/v1/mods".into(), project_summaries(&summaries));
    let (_api, provider) = mock_api(routes);
    let instance = installer
        .install_modpack(
            provider,
            "100",
            "1000",
            "Pack".into(),
            "Pack".into(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(instance.managed_mods.len(), 1);
    let saves = temp.path().join("instances/Pack/minecraft/saves");
    let mut worlds = std::fs::read_dir(&saves)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect::<Vec<_>>();
    worlds.sort();
    assert_eq!(worlds, ["SkyMap World", "Skyblock", "Skyblock (2)"]);
    assert!(saves.join("SkyMap World/level.dat").exists());
}

#[tokio::test]
async fn removing_a_pack_mod_keeps_the_mods_the_author_chose() {
    let files = serde_json::json!([{ "projectID": 2, "fileID": 20, "required": true }, { "projectID": 9, "fileID": 90, "required": true }]);
    let pack = pack_archive_with("fabric-0.16.14", &files, &[]);
    let (temp, store, installer) = fixture(pack, false).await;
    let mut addon = raw_file(9, 90, "addon.jar");
    addon["dependencies"] = serde_json::json!([{ "modId": 2, "relationType": 3 }]);
    let mut routes = pack_routes();
    routes.insert(
        "/v1/mods/9/files/90".into(),
        serde_json::json!({ "data": addon }),
    );
    routes.insert(
        "/v1/mods".into(),
        project_summaries(&[(2, "Dep", 6), (9, "Addon", 6)]),
    );
    let (_api, provider) = mock_api(routes);
    let mut instance = installer
        .install_modpack(
            provider,
            "100",
            "1000",
            "Pack".into(),
            "Pack".into(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(
        instance
            .managed_mods
            .iter()
            .all(|item| item.manually_installed)
    );
    assert_eq!(
        instance.managed_mods[1].required_dependencies,
        [mod_id(&instance, 2)]
    );
    // Packs installed earlier did not mark their mods as chosen.
    for item in &mut instance.managed_mods {
        item.manually_installed = false;
    }
    store.save_manifest(&instance).await.unwrap();
    let result = installer
        .remove_mod(instance.id, mod_id(&instance, 9))
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 1);
    assert_eq!(result.managed_mods[0].project_id, Some(2));
    let mods = temp.path().join("instances/Pack/minecraft/mods");
    assert!(mods.join("dep.jar").exists());
    assert!(!mods.join("addon.jar").exists());
}

#[tokio::test]
async fn catalog_install_names_old_pack_mods_and_reuses_them() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let mut instance = seed_instance();
    let pack_mod = InstalledMod {
        id: Uuid::new_v4(),
        project_id: Some(2),
        file_id: Some(20),
        display_name: "dep.jar".into(),
        filename: "dep.jar".into(),
        version: Some("dep.jar".into()),
        source: ModSource::CurseForge,
        required_dependencies: Vec::new(),
        manually_installed: false,
        enabled: true,
        sha256: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        project_name: None,
    };
    instance.managed_mods.push(pack_mod.clone());
    store.create_atomic(&instance).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    tokio::fs::write(mods.join("dep.jar"), b"jar")
        .await
        .unwrap();
    let mut routes = modrinth_mod("RootId", "root", "Root", "root.jar")
        .into_iter()
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/RootId/version".into(),
        serde_json::json!([{ "id": "RootId-v", "project_id": "RootId", "name": "Root", "version_type": "release",
            "game_versions": ["1.20.1"], "loaders": ["fabric"],
            "files": [{ "url": "https://cdn.modrinth.com/data/RootId/root.jar", "filename": "root.jar", "primary": true, "size": 3, "hashes": {} }],
            "dependencies": [{ "project_id": "DepId", "dependency_type": "required" }] }]),
    );
    // Only the title links the Modrinth dependency to the pack's CurseForge copy.
    routes.insert(
        "/mr/project/DepId".into(),
        serde_json::json!({ "id": "DepId", "slug": "dep", "title": "Dep", "description": "", "downloads": 1, "project_type": "mod" }),
    );
    routes.insert("/v1/mods".into(), project_summaries(&[(2, "Dep", 6)]));
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "root",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(result.managed_mods[0].project_name.as_deref(), Some("Dep"));
    let root = &result.managed_mods[1];
    assert_eq!(root.modrinth_project_id.as_deref(), Some("RootId"));
    assert_eq!(root.required_dependencies, [pack_mod.id]);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), result);
    assert!(mods.join("root.jar").exists());
}

/// An instance from an older pack, whose `CurseForge` mod was recorded without its title.
async fn old_pack_instance(temp: &tempfile::TempDir, store: &SqliteStore) -> InstanceManifest {
    let mut instance = seed_instance();
    instance.managed_mods.push(InstalledMod {
        id: Uuid::new_v4(),
        project_id: Some(2),
        file_id: Some(20),
        display_name: "dep.jar".into(),
        filename: "dep.jar".into(),
        version: Some("dep.jar".into()),
        source: ModSource::CurseForge,
        required_dependencies: Vec::new(),
        manually_installed: true,
        enabled: true,
        sha256: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        project_name: None,
    });
    store.create_atomic(&instance).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    tokio::fs::write(mods.join("dep.jar"), b"jar")
        .await
        .unwrap();
    instance
}

fn two_modrinth_mods() -> HashMap<String, serde_json::Value> {
    modrinth_mod("FirstId", "first", "First", "first.jar")
        .into_iter()
        .chain(modrinth_mod("SecondId", "second", "Second", "second.jar"))
        .collect()
}

async fn add_from_modrinth(
    installer: &CurseForgeInstaller,
    sources: &ContentSources,
    instance: Uuid,
    slug: &str,
) {
    installer
        .install_mod(
            sources,
            instance,
            "modrinth",
            slug,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn failed_name_lookup_is_not_repeated_on_every_added_mod() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = old_pack_instance(&temp, &store).await;
    let mut routes = two_modrinth_mods();
    routes.insert("/v1/mods".into(), crate::test_support::failure(503));
    let (api, _provider, sources) = mock_sources(routes);
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    // Optional names are not worth retries.
    let asked = api.requests("/v1/mods").len();
    assert_eq!(asked, 1);
    add_from_modrinth(&installer, &sources, instance.id, "second").await;
    assert_eq!(api.requests("/v1/mods").len(), asked);
    let saved = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(saved.managed_mods.len(), 3);
    assert!(saved.managed_mods[0].project_name.is_none());
    // FPS boost needs the names to see the render core, so it still asks.
    installer
        .backfill_project_names(&sources, instance.id, &CancellationToken::new())
        .await
        .unwrap();
    assert!(api.requests("/v1/mods").len() > asked);
}

#[tokio::test]
async fn projects_the_site_does_not_return_are_not_asked_about_again() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = old_pack_instance(&temp, &store).await;
    let mut routes = two_modrinth_mods();
    routes.insert("/v1/mods".into(), project_summaries(&[]));
    let (api, _provider, sources) = mock_sources(routes);
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    add_from_modrinth(&installer, &sources, instance.id, "second").await;
    assert_eq!(api.requests("/v1/mods").len(), 1);
}

#[tokio::test]
async fn silent_curseforge_holds_up_adding_a_mod_briefly_and_once() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = old_pack_instance(&temp, &store).await;
    let (api, _provider, _) = mock_sources(two_modrinth_mods());
    let (connections, curseforge) = crate::test_support::silent_curseforge();
    let sources = ContentSources::new(Some(curseforge), api.modrinth());
    let started = std::time::Instant::now();
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    // Unbounded, the lookup would wait out the client timeout on each of its attempts.
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let seen = connections.load(std::sync::atomic::Ordering::SeqCst);
    assert!(seen > 0);
    add_from_modrinth(&installer, &sources, instance.id, "second").await;
    assert_eq!(connections.load(std::sync::atomic::Ordering::SeqCst), seen);
    let saved = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(saved.managed_mods.len(), 3);
}

async fn installed_root() -> (
    tempfile::TempDir,
    Arc<SqliteStore>,
    CurseForgeInstaller,
    InstanceManifest,
) {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(mod_routes());
    let instance = installer
        .install_mod(
            &sources,
            instance.id,
            "curseforge",
            "1",
            Some("10"),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    (temp, store, installer, instance)
}

fn mod_id(instance: &InstanceManifest, project: u64) -> Uuid {
    instance
        .managed_mods
        .iter()
        .find(|item| item.project_id == Some(project))
        .unwrap()
        .id
}

#[tokio::test]
async fn disabling_keeps_dependencies_consistent() {
    let (temp, _store, installer, instance) = installed_root().await;
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(matches!(
        installer
            .set_mod_enabled(instance.id, mod_id(&instance, 2), false)
            .await,
        Err(DomainError::Conflict(_))
    ));
    let disabled = installer
        .set_mod_enabled(instance.id, mod_id(&instance, 1), false)
        .await
        .unwrap();
    assert!(mods.join("root.jar.disabled").exists());
    assert!(!mods.join("root.jar").exists());
    assert!(
        disabled
            .changes
            .disabled_mods
            .contains(&mod_id(&instance, 1))
    );
    let enabled = installer
        .set_mod_enabled(instance.id, mod_id(&instance, 1), true)
        .await
        .unwrap();
    assert!(mods.join("root.jar").exists());
    assert!(enabled.managed_mods.iter().all(|item| item.enabled));
}

#[tokio::test]
async fn removing_a_mod_also_removes_its_unused_dependencies() {
    let (temp, store, installer, instance) = installed_root().await;
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(matches!(
        installer
            .remove_mod(instance.id, mod_id(&instance, 2))
            .await,
        Err(DomainError::Conflict(_))
    ));
    let result = installer
        .remove_mod(instance.id, mod_id(&instance, 1))
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 0);
    assert!(!mods.join("root.jar").exists());
    assert!(!mods.join("dep.jar").exists());
    assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 0);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), result);
}

#[tokio::test]
async fn update_replaces_outdated_files() {
    let (temp, _store, installer, instance) = installed_root().await;
    let mut routes = mod_routes();
    let mut newer = raw_file(1, 11, "root-2.jar");
    newer["dependencies"] = serde_json::json!([{ "modId": 2, "relationType": 3 }]);
    routes.insert(
        "/v1/mods/1/files".into(),
        serde_json::json!({ "data": [raw_file(1, 10, "root.jar"), newer], "pagination": { "totalCount": 2 } }),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 1);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("root-2.jar").exists());
    assert!(!mods.join("root.jar").exists());
    assert!(mods.join("dep.jar").exists());
    let root = report
        .instance
        .managed_mods
        .iter()
        .find(|item| item.project_id == Some(1))
        .unwrap();
    assert_eq!(root.file_id, Some(11));
    assert_eq!(root.required_dependencies, [mod_id(&instance, 2)]);
}

#[tokio::test]
async fn update_rolls_back_old_files_when_a_new_dependency_would_overwrite_a_manual_mod() {
    let (temp, store, installer, instance) = installed_root().await;
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::write(mods.join("root.jar"), b"original")
        .await
        .unwrap();
    tokio::fs::write(mods.join("extra.jar"), b"manual")
        .await
        .unwrap();
    let mut routes = mod_routes();
    let mut newer = raw_file(1, 11, "root-2.jar");
    newer["dependencies"] = serde_json::json!([{ "modId": 3, "relationType": 3 }]);
    routes.insert(
        "/v1/mods/1/files".into(),
        serde_json::json!({
            "data": [newer], "pagination": { "totalCount": 1 }
        }),
    );
    routes.insert(
        "/v1/mods/3".into(),
        serde_json::json!({
            "data": { "id": 3, "name": "Extra", "summary": "", "classId": 6 }
        }),
    );
    routes.insert(
        "/v1/mods/3/files".into(),
        serde_json::json!({
            "data": [raw_file(3, 30, "extra.jar")], "pagination": { "totalCount": 1 }
        }),
    );
    let (_api, _, sources) = mock_sources(routes);
    assert!(matches!(
        installer
            .update_mods(&sources, instance.id, CancellationToken::new())
            .await,
        Err(DomainError::Conflict(_))
    ));
    assert_eq!(
        tokio::fs::read(mods.join("root.jar")).await.unwrap(),
        b"original"
    );
    assert_eq!(
        tokio::fs::read(mods.join("extra.jar")).await.unwrap(),
        b"manual"
    );
    assert!(!mods.join("root-2.jar").exists());
    assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 3);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
}

#[tokio::test]
async fn failed_manifest_save_restores_every_updated_jar_including_disabled_mods() {
    let (temp, store, installer, instance) = installed_root().await;
    let instance = installer
        .set_mod_enabled(instance.id, mod_id(&instance, 1), false)
        .await
        .unwrap();
    let base = temp.path().join("instances/Test");
    let mods = base.join("minecraft/mods");
    tokio::fs::write(mods.join("root.jar.disabled"), b"old root")
        .await
        .unwrap();
    tokio::fs::write(mods.join("dep.jar"), b"old dep")
        .await
        .unwrap();
    let mut routes = mod_routes();
    let mut newer = raw_file(1, 11, "root.jar");
    newer["dependencies"] = serde_json::json!([{ "modId": 2, "relationType": 3 }]);
    routes.insert(
        "/v1/mods/1/files".into(),
        serde_json::json!({
            "data": [newer], "pagination": { "totalCount": 1 }
        }),
    );
    routes.insert(
        "/v1/mods/2/files".into(),
        serde_json::json!({
            "data": [raw_file(2, 21, "dep-2.jar")], "pagination": { "totalCount": 1 }
        }),
    );
    let (_api, _, sources) = mock_sources(routes);
    // Reads still work through the index. Saving needs the original manifest.
    let manifest = base.join("instance.json");
    let hidden = base.join("instance.saved");
    tokio::fs::rename(&manifest, &hidden).await.unwrap();
    assert!(matches!(
        installer
            .update_mods(&sources, instance.id, CancellationToken::new())
            .await,
        Err(DomainError::Io(_))
    ));
    assert_eq!(
        tokio::fs::read(mods.join("root.jar.disabled"))
            .await
            .unwrap(),
        b"old root"
    );
    assert_eq!(
        tokio::fs::read(mods.join("dep.jar")).await.unwrap(),
        b"old dep"
    );
    assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 2);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);

    tokio::fs::rename(&hidden, &manifest).await.unwrap();
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 2);
    assert!(mods.join("dep-2.jar").exists());
    assert_eq!(
        tokio::fs::read(mods.join("root.jar.disabled"))
            .await
            .unwrap(),
        b"jar"
    );
    assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 2);
}

#[tokio::test]
async fn dependency_missing_on_curseforge_comes_from_modrinth() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = mod_routes();
    // CurseForge only has the dependency for another Minecraft version.
    let mut old_dep = raw_file(2, 20, "dep.jar");
    old_dep["gameVersions"] = serde_json::json!(["1.19.4", "Fabric"]);
    routes.insert(
        "/v1/mods/2/files".into(),
        serde_json::json!({ "data": [old_dep], "pagination": { "totalCount": 1 } }),
    );
    routes.insert(
        "/mr/search".into(),
        serde_json::json!({ "hits": [{ "project_id": "mrdep", "slug": "dep", "title": "Dep", "description": "", "downloads": 1 }], "total_hits": 1 }),
    );
    routes.insert(
        "/mr/project/mrdep/version".into(),
        serde_json::json!([{ "id": "mrver", "project_id": "mrdep", "name": "Dep 2", "version_type": "release",
            "game_versions": ["1.20.1"], "loaders": ["fabric"],
            "files": [{ "url": "https://cdn.modrinth.com/data/mrdep/dep-mr.jar", "filename": "dep-mr.jar", "primary": true, "size": 3, "hashes": {} }],
            "dependencies": [] }]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "curseforge",
            "1",
            Some("10"),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let dependency = result
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("mrdep"))
        .expect("the dependency must come from Modrinth");
    assert_eq!(dependency.source, ModSource::Modrinth);
    assert_eq!(dependency.modrinth_version_id.as_deref(), Some("mrver"));
    let root = result
        .managed_mods
        .iter()
        .find(|item| item.project_id == Some(1))
        .unwrap();
    assert_eq!(root.required_dependencies, [dependency.id]);
    assert!(
        temp.path()
            .join("instances/Test/minecraft/mods/dep-mr.jar")
            .exists()
    );
}

fn modrinth_mod(id: &str, slug: &str, title: &str, file: &str) -> Vec<(String, serde_json::Value)> {
    vec![
        (
            format!("/mr/project/{slug}"),
            serde_json::json!({ "id": id, "slug": slug, "title": title, "description": "", "downloads": 1, "project_type": "mod" }),
        ),
        (
            format!("/mr/project/{id}/version"),
            serde_json::json!([{ "id": format!("{id}-v"), "project_id": id, "name": title, "version_type": "release",
                "game_versions": ["1.20.1"], "loaders": ["fabric"],
                "files": [{ "url": format!("https://cdn.modrinth.com/data/{id}/{file}"), "filename": file, "primary": true, "size": 3, "hashes": {} }],
                "dependencies": [] }]),
        ),
    ]
}

#[tokio::test]
async fn fps_boost_installs_available_mods_and_enables_smooth_frames() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let routes = modrinth_mod("AANobbMI", "sodium", "Sodium", "sodium.jar")
        .into_iter()
        .chain(modrinth_mod(
            "gvQqBUqZ",
            "lithium",
            "Lithium",
            "lithium.jar",
        ))
        .collect::<HashMap<_, _>>();
    let (_api, _provider, sources) = mock_sources(routes);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["Sodium", "Lithium"]);
    assert!(report.unavailable.contains(&"FerriteCore".to_string()));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(report.instance.overrides.performance_flags);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("sodium.jar").exists());
    assert!(mods.join("lithium.jar").exists());
    let again = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(again.already_present, ["Sodium", "Lithium"]);
    assert_eq!(again.installed.len(), 0);
}

#[tokio::test]
async fn vulkan_boost_keeps_sodium_out_and_installs_ticked_extras() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = modrinth_mod("VulkanId", "vulkanmod", "VulkanMod", "vulkanmod.jar")
        .into_iter()
        .chain(modrinth_mod("AANobbMI", "sodium", "Sodium", "sodium.jar"))
        .chain(modrinth_mod(
            "DynFpsId",
            "dynamic-fps",
            "Dynamic FPS",
            "dynamic-fps.jar",
        ))
        .chain(modrinth_mod("VoxyId", "voxy", "Voxy", "voxy.jar"))
        .collect::<HashMap<_, _>>();
    // Voxy needs Sodium, which must not join VulkanMod in one instance.
    routes.insert(
        "/mr/project/VoxyId/version".into(),
        serde_json::json!([{ "id": "VoxyId-v", "project_id": "VoxyId", "name": "Voxy", "version_type": "release",
            "game_versions": ["1.20.1"], "loaders": ["fabric"],
            "files": [{ "url": "https://cdn.modrinth.com/data/VoxyId/voxy.jar", "filename": "voxy.jar", "primary": true, "size": 3, "hashes": {} }],
            "dependencies": [{ "project_id": "AANobbMI", "dependency_type": "required" }] }]),
    );
    routes.insert(
        "/mr/project/AANobbMI".into(),
        serde_json::json!({ "id": "AANobbMI", "slug": "sodium", "title": "Sodium", "description": "", "downloads": 1, "project_type": "mod" }),
    );
    routes.extend(modrinth_mod(
        "5ZwdcRci",
        "immediatelyfast",
        "ImmediatelyFast",
        "immediatelyfast.jar",
    ));
    let (_api, _provider, sources) = mock_sources(routes);
    let options = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: vec!["dynamic-fps".into(), "voxy".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.engine.as_deref(), Some("VulkanMod"));
    assert!(report.installed.contains(&"VulkanMod".to_string()));
    assert!(report.installed.contains(&"Dynamic FPS".to_string()));
    // ImmediatelyFast declares `breaks: vulkanmod` only inside its jar.
    assert_eq!(
        report.skipped,
        [
            "ImmediatelyFast (несовместим с VulkanMod)",
            "More Culling (несовместим с VulkanMod)",
            "Voxy (нужен «Sodium»)"
        ]
    );
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("vulkanmod.jar").exists());
    assert!(!mods.join("sodium.jar").exists());
    assert!(!mods.join("voxy.jar").exists());
    assert!(!mods.join("immediatelyfast.jar").exists());
}

fn modrinth_version(
    id: &str,
    project: &str,
    loaders: &[&str],
    dependencies: &serde_json::Value,
) -> serde_json::Value {
    serde_json::json!({ "id": id, "project_id": project, "name": id, "version_type": "beta",
        "game_versions": ["1.20.1"], "loaders": loaders,
        "files": [{ "url": format!("https://cdn.modrinth.com/data/{project}/{id}.jar"), "filename": format!("{id}.jar"), "primary": true, "size": 3, "hashes": {} }],
        "dependencies": dependencies })
}

/// Sodium as the newest core plus Voxy builds, each naming the one Sodium build its jar accepts.
fn voxy_routes(voxy: &[(&str, &str)]) -> HashMap<String, serde_json::Value> {
    let mut routes = modrinth_mod("AANobbMI", "sodium", "Sodium", "sodium.jar")
        .into_iter()
        .collect::<HashMap<_, _>>();
    let project = serde_json::json!({ "id": "fxxUqruK", "slug": "voxy", "title": "voxy", "description": "", "downloads": 1, "project_type": "mod" });
    routes.insert("/mr/project/voxy".into(), project.clone());
    routes.insert("/mr/project/fxxUqruK".into(), project);
    let versions = voxy
        .iter()
        .map(|(id, sodium)| {
            modrinth_version(
                id,
                "fxxUqruK",
                &["fabric"],
                &serde_json::json!([{ "project_id": "AANobbMI", "version_id": sodium, "dependency_type": "required" }]),
            )
        })
        .collect::<Vec<_>>();
    for version in &versions {
        routes.insert(
            format!("/mr/version/{}", version["id"].as_str().unwrap()),
            version.clone(),
        );
    }
    routes.insert(
        "/mr/project/fxxUqruK/version".into(),
        serde_json::Value::Array(versions),
    );
    routes
}

#[tokio::test]
async fn voxy_is_opt_in_and_takes_the_build_made_for_the_installed_sodium() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    // The newest Voxy names an older Sodium; an older Voxy names the Sodium the boost installs.
    let (_api, _provider, sources) = mock_sources(voxy_routes(&[
        ("voxy-new", "older-sodium"),
        ("voxy-old", "AANobbMI-v"),
    ]));
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["Sodium"]);
    let options = BoostOptions {
        engine: RenderEngine::Auto,
        extras: vec!["voxy".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.installed, ["Voxy"], "{:?}", report.failed);
    let voxy = report
        .instance
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("fxxUqruK"))
        .unwrap();
    assert_eq!(voxy.modrinth_version_id.as_deref(), Some("voxy-old"));
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("voxy-old.jar").exists());
    assert!(!mods.join("voxy-new.jar").exists());
}

#[tokio::test]
async fn voxy_ticked_on_a_new_instance_gets_the_sodium_it_names() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = voxy_routes(&[("voxy-new", "older-sodium")]);
    routes.insert(
        "/mr/project/AANobbMI".into(),
        serde_json::json!({ "id": "AANobbMI", "slug": "sodium", "title": "Sodium", "description": "", "downloads": 1, "project_type": "mod" }),
    );
    routes.insert(
        "/mr/version/older-sodium".into(),
        modrinth_version(
            "older-sodium",
            "AANobbMI",
            &["fabric"],
            &serde_json::json!([]),
        ),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let options = BoostOptions {
        engine: RenderEngine::Auto,
        extras: vec!["voxy".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.installed, ["Sodium", "Voxy"], "{:?}", report.skipped);
    let sodium = boost_record(&report.instance, "AANobbMI");
    assert_eq!(sodium.modrinth_version_id.as_deref(), Some("older-sodium"));
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("older-sodium.jar").exists());
    assert!(mods.join("voxy-new.jar").exists());
    assert!(!mods.join("sodium.jar").exists());
}

#[tokio::test]
async fn voxy_without_a_build_for_the_installed_sodium_is_skipped() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    // The Sodium build Voxy names cannot be fetched, so the newest one goes in without Voxy.
    let (_api, _provider, sources) = mock_sources(voxy_routes(&[("voxy-new", "older-sodium")]));
    let options = BoostOptions {
        engine: RenderEngine::Auto,
        extras: vec!["voxy".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.installed, ["Sodium"]);
    assert_eq!(report.skipped, ["Voxy (нужна другая версия Sodium)"]);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("sodium.jar").exists());
    assert!(!mods.join("voxy-new.jar").exists());
}

#[tokio::test]
async fn more_culling_brings_cloth_config_its_site_does_not_list() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let routes = modrinth_mod("51shyZVL", "moreculling", "More Culling", "moreculling.jar")
        .into_iter()
        .chain(modrinth_mod(
            "9s6osm5g",
            "cloth-config",
            "Cloth Config API",
            "cloth-config.jar",
        ))
        .collect::<HashMap<_, _>>();
    let (_api, _provider, sources) = mock_sources(routes);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["More Culling"], "{:?}", report.failed);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("moreculling.jar").exists());
    assert!(mods.join("cloth-config.jar").exists());
    let record = |project: &str| {
        report
            .instance
            .managed_mods
            .iter()
            .find(|item| item.modrinth_project_id.as_deref() == Some(project))
            .unwrap()
            .clone()
    };
    let (culling, cloth) = (record("51shyZVL"), record("9s6osm5g"));
    // Recorded as a dependency: removing More Culling later removes Cloth Config too.
    assert_eq!(culling.required_dependencies, [cloth.id]);
    assert!(!cloth.manually_installed);
    let instance = installer.remove_mod(instance.id, culling.id).await.unwrap();
    assert_eq!(instance.managed_mods.len(), 0);
    assert!(!mods.join("cloth-config.jar").exists());
}

#[tokio::test]
async fn more_culling_is_taken_back_when_cloth_config_is_missing() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let routes = modrinth_mod("51shyZVL", "moreculling", "More Culling", "moreculling.jar")
        .into_iter()
        .collect::<HashMap<_, _>>();
    let (_api, _provider, sources) = mock_sources(routes);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 0);
    assert_eq!(
        report.failed,
        ["More Culling: нужен Cloth Config (нет под эту версию)"]
    );
    assert_eq!(report.instance.managed_mods.len(), 0);
    assert!(
        !temp
            .path()
            .join("instances/Test/minecraft/mods/moreculling.jar")
            .exists()
    );
}

/// The record of a Modrinth project in the instance.
fn boost_record(instance: &InstanceManifest, project: &str) -> InstalledMod {
    instance
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some(project))
        .unwrap_or_else(|| panic!("{project} is not installed"))
        .clone()
}

/// A mod jar with the given `fabric.mod.json`.
fn boost_jar(json: &serde_json::Value) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(json.to_string().as_bytes()).unwrap();
    zip.finish().unwrap().into_inner()
}

#[tokio::test]
async fn boost_respects_switched_off_and_manual_jars_before_contacting_the_catalog() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    for (file, id) in [
        ("custom.jar", "sodium"),
        ("light.jar", "starlight"),
        ("paused.jar.disabled", "lithium"),
    ] {
        let jar = boost_jar(&serde_json::json!({ "schemaVersion": 1, "id": id, "version": "1.0" }));
        tokio::fs::write(mods.join(file), jar).await.unwrap();
    }
    let (api, _, sources) = mock_sources(HashMap::new());
    let options = BoostOptions {
        engine: RenderEngine::Auto,
        extras: vec!["scalablelux".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.already_present, ["Sodium"]);
    assert_eq!(
        report.skipped,
        [
            "Lithium (выключен в сборке)",
            "ScalableLux (уже включён Starlight)"
        ]
    );
    assert!(report.installed.is_empty());
    for slug in ["sodium", "lithium", "scalablelux", "starlight"] {
        assert!(api.requests(&format!("/mr/project/{slug}")).is_empty());
    }
}

#[tokio::test]
async fn boost_does_not_change_a_conflicting_or_cancelled_instance() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (api, _, sources) = mock_sources(vulkan_switch_routes());
    let options = BoostOptions::default();
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        installer
            .install_fps_boost(&sources, instance.id, &options, cancelled)
            .await
            .is_err()
    );
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    for id in ["sodium", "vulkanmod"] {
        let jar = boost_jar(&serde_json::json!({ "schemaVersion": 1, "id": id, "version": "1.0" }));
        tokio::fs::write(mods.join(format!("{id}.jar")), jar)
            .await
            .unwrap();
    }
    let error = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap_err();
    assert!(matches!(error, DomainError::Conflict(reason)
        if reason.contains("Sodium") && reason.contains("VulkanMod")));
    assert!(api.requests("/mr/project/sodium").is_empty());
    assert!(api.requests("/mr/project/lithium").is_empty());
    assert!(
        !store
            .get(instance.id)
            .await
            .unwrap()
            .unwrap()
            .overrides
            .performance_flags
    );
}

#[tokio::test]
async fn boost_disabled_core_is_not_reported_as_active_or_replaced() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (api, _, sources) = mock_sources(vulkan_switch_routes());
    add_from_modrinth(&installer, &sources, instance.id, "sodium").await;
    let saved = store.get(instance.id).await.unwrap().unwrap();
    installer
        .set_mod_enabled(instance.id, saved.managed_mods[0].id, false)
        .await
        .unwrap();
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions {
                engine: RenderEngine::Auto,
                extras: vec!["engine-extra".into()],
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.engine, None);
    assert!(report.already_present.is_empty());
    assert!(report.skipped[0].contains("Sodium"));
    assert!(api.requests("/mr/project/sodium-extra").is_empty());
    assert!(!report.instance.overrides.performance_flags);
    assert!(
        temp.path()
            .join("instances/Test/minecraft/mods/sodium.jar.disabled")
            .exists()
    );
}

#[tokio::test]
async fn boost_missing_core_and_extras_do_not_change_jvm_settings() {
    let (_temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (api, _, sources) = mock_sources(HashMap::new());
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions {
                engine: RenderEngine::Auto,
                extras: vec!["engine-extra".into()],
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.engine, None);
    assert_eq!(report.skipped, ["Настройки рендера (нужно выбранное ядро)"]);
    assert!(report.unavailable.contains(&"Sodium".to_owned()));
    assert!(api.requests("/mr/project/sodium-extra").is_empty());
    assert!(!report.instance.overrides.performance_flags);
}

#[tokio::test]
async fn boost_vulkan_refuses_iris_without_an_explicit_breaks_entry() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    let iris =
        boost_jar(&serde_json::json!({ "schemaVersion": 1, "id": "iris", "version": "1.0" }));
    tokio::fs::write(mods.join("shaders.jar"), iris)
        .await
        .unwrap();
    let (api, _, sources) = mock_sources(vulkan_switch_routes());
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions {
                engine: RenderEngine::Vulkan,
                extras: vec!["dynamic-fps".into()],
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.engine, None);
    assert_eq!(report.failed, ["VulkanMod: сначала удалите: Iris"]);
    assert!(api.requests("/mr/project/dynamic-fps").is_empty());
    assert!(report.installed.is_empty());
    assert!(!report.instance.overrides.performance_flags);
}

#[tokio::test]
async fn boost_vulkan_extra_requires_fabric_api_even_if_not_listed_online() {
    let (_temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = vulkan_switch_routes();
    routes.extend(modrinth_mod(
        "gglzOxJ8",
        "vulkanmod-extra",
        "VulkanMod Extra",
        "extra.jar",
    ));
    routes.extend(modrinth_mod(
        "P7dR8mSH",
        "fabric-api",
        "Fabric API",
        "fabric-api.jar",
    ));
    let (_api, _, sources) = mock_sources(routes);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions {
                engine: RenderEngine::Vulkan,
                extras: vec!["engine-extra".into()],
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["VulkanMod", "VulkanMod Extra"]);
    let api = boost_record(&report.instance, "P7dR8mSH");
    assert_eq!(
        boost_record(&report.instance, "gglzOxJ8").required_dependencies,
        [api.id]
    );
    assert!(!api.manually_installed);
}

#[tokio::test]
async fn boost_sodium_extra_tries_the_sixth_compatible_build_using_one_catalog_response() {
    let sodium = boost_jar(&serde_json::json!({
        "schemaVersion": 1, "id": "sodium", "version": "0.8.12"
    }));
    let mut files = HashMap::from([("sodium.jar", sodium)]);
    let mut versions = Vec::new();
    for (i, filename) in ["a.jar", "b.jar", "c.jar", "d.jar", "e.jar", "f.jar"]
        .iter()
        .enumerate()
    {
        let pin = if i == 5 { "=0.8.12" } else { "=0.8.15" };
        files.insert(
            *filename,
            boost_jar(&serde_json::json!({
                "schemaVersion": 1, "id": "sodium-extra", "version": "1.0",
                "depends": { "sodium": pin }
            })),
        );
        versions.push(modrinth_version(
            filename.trim_end_matches(".jar"),
            "PtjYWJkn",
            &["fabric"],
            &serde_json::json!([{ "project_id": "AANobbMI", "dependency_type": "required" }]),
        ));
    }
    let (_temp, store, installer) = served_fixture(files).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = modrinth_mod("AANobbMI", "sodium", "Sodium", "sodium.jar")
        .into_iter()
        .chain(modrinth_mod(
            "PtjYWJkn",
            "sodium-extra",
            "Sodium Extra",
            "a.jar",
        ))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/PtjYWJkn/version".into(),
        serde_json::Value::Array(versions),
    );
    let (api, _, sources) = mock_sources(routes);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions {
                engine: RenderEngine::Auto,
                extras: vec!["engine-extra".into()],
            },
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["Sodium", "Sodium Extra"], "{report:?}");
    assert_eq!(boost_record(&report.instance, "PtjYWJkn").filename, "f.jar");
    assert_eq!(api.requests("/mr/project/PtjYWJkn/version").len(), 1);
}

fn more_culling_routes() -> HashMap<String, serde_json::Value> {
    modrinth_mod("51shyZVL", "moreculling", "More Culling", "moreculling.jar")
        .into_iter()
        .chain(modrinth_mod(
            "9s6osm5g",
            "cloth-config",
            "Cloth Config API",
            "cloth-config.jar",
        ))
        .collect()
}

#[tokio::test]
async fn more_culling_keeps_cloth_config_another_mod_brought() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = more_culling_routes();
    routes.extend(modrinth_mod(
        "ReiId",
        "rei",
        "Roughly Enough Items",
        "rei.jar",
    ));
    routes.insert(
        "/mr/project/ReiId/version".into(),
        serde_json::json!([modrinth_version(
            "rei",
            "ReiId",
            &["fabric"],
            &serde_json::json!([{ "project_id": "9s6osm5g", "dependency_type": "required" }])
        )]),
    );
    routes.insert(
        "/mr/project/9s6osm5g".into(),
        serde_json::json!({ "id": "9s6osm5g", "slug": "cloth-config", "title": "Cloth Config API", "description": "", "downloads": 1, "project_type": "mod" }),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let instance = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "rei",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let (rei, cloth) = (
        boost_record(&instance, "ReiId"),
        boost_record(&instance, "9s6osm5g"),
    );
    assert!(!cloth.manually_installed);
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed, ["More Culling"], "{:?}", report.failed);
    let culling = boost_record(&report.instance, "51shyZVL");
    assert_eq!(culling.required_dependencies, [cloth.id]);
    // It still came with REI, so it goes once nothing needs it any more.
    assert!(!boost_record(&report.instance, "9s6osm5g").manually_installed);

    let instance = installer.remove_mod(instance.id, rei.id).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(instance.managed_mods.iter().any(|item| item.id == cloth.id));
    assert!(mods.join("cloth-config.jar").exists());
    let instance = installer.remove_mod(instance.id, culling.id).await.unwrap();
    assert_eq!(instance.managed_mods.len(), 0);
    assert!(!mods.join("cloth-config.jar").exists());
}

#[tokio::test]
async fn more_culling_is_taken_back_when_cloth_config_is_switched_off() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(more_culling_routes());
    let instance = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "cloth-config",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let cloth = boost_record(&instance, "9s6osm5g");
    installer
        .set_mod_enabled(instance.id, cloth.id, false)
        .await
        .unwrap();
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(report.installed.len(), 0);
    assert_eq!(
        report.failed,
        ["More Culling: нужен Cloth Config (выключен — включите его)"]
    );
    assert_eq!(report.instance.managed_mods.len(), 1);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(!mods.join("moreculling.jar").exists());
    assert!(mods.join("cloth-config.jar.disabled").exists());
}

#[tokio::test]
async fn more_culling_is_taken_back_next_to_a_switched_off_cloth_config_jar() {
    let cloth = boost_jar(
        &serde_json::json!({ "schemaVersion": 1, "id": "cloth-config", "name": "Cloth Config v11", "version": "11.1.136" }),
    );
    let (temp, store, installer) =
        served_fixture(HashMap::from([("cloth-config.jar", cloth.clone())])).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    // Put there by hand and switched off; the manifest does not know it.
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    tokio::fs::write(mods.join("cloth-config-manual.jar.disabled"), cloth)
        .await
        .unwrap();
    let (_api, _provider, sources) = mock_sources(more_culling_routes());
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert!(report.installed.is_empty(), "{:?}", report.installed);
    assert_eq!(report.failed.len(), 1);
    assert!(
        report.failed[0].starts_with("More Culling: нужен Cloth Config ("),
        "{:?}",
        report.failed
    );
    assert_eq!(report.instance.managed_mods.len(), 0);
    assert!(!mods.join("moreculling.jar").exists());
}

/// Sodium, the mods of the set `VulkanMod` does not work with, and `VulkanMod` itself.
fn vulkan_switch_routes() -> HashMap<String, serde_json::Value> {
    let mut routes = more_culling_routes();
    for (id, slug, title, file) in [
        ("AANobbMI", "sodium", "Sodium", "sodium.jar"),
        (
            "5ZwdcRci",
            "immediatelyfast",
            "ImmediatelyFast",
            "immediatelyfast.jar",
        ),
        ("JYQhtZtO", "vulkanmod", "VulkanMod", "vulkanmod.jar"),
    ] {
        routes.extend(modrinth_mod(id, slug, title, file));
    }
    routes
}

#[tokio::test]
async fn vulkan_choice_names_every_mod_to_remove_and_never_brings_sodium_back() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(vulkan_switch_routes());
    let report = installer
        .install_fps_boost(
            &sources,
            instance.id,
            &BoostOptions::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        report.installed,
        ["Sodium", "ImmediatelyFast", "More Culling"]
    );
    let vulkan = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: vec!["exordium".into()],
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &vulkan, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        report.failed,
        [
            "VulkanMod: в сборке уже стоит Sodium, два ядра рендера несовместимы — удалите его и ImmediatelyFast, More Culling, чтобы поставить VulkanMod"
        ]
    );
    // What the player is told to remove is not reported as left out, nor is anything added for it.
    assert_eq!(report.skipped, ["Exordium (несовместим с VulkanMod)"]);

    let sodium = boost_record(&report.instance, "AANobbMI");
    installer.remove_mod(instance.id, sodium.id).await.unwrap();
    let report = installer
        .install_fps_boost(&sources, instance.id, &vulkan, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.engine, None);
    assert_eq!(
        report.failed,
        ["VulkanMod: сначала удалите: ImmediatelyFast, More Culling"]
    );
    assert!(report.installed.is_empty(), "{:?}", report.installed);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(!mods.join("sodium.jar").exists());
    assert!(!mods.join("vulkanmod.jar").exists());
}

#[tokio::test]
async fn a_jar_that_breaks_vulkanmod_keeps_it_out() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    tokio::fs::create_dir_all(&mods).await.unwrap();
    let breaking = |id: &str, name: &str| {
        boost_jar(
            &serde_json::json!({ "schemaVersion": 1, "id": id, "name": name, "version": "1.0", "breaks": { "vulkanmod": "*" } }),
        )
    };
    tokio::fs::write(mods.join("someui.jar"), breaking("someui", "Some UI"))
        .await
        .unwrap();
    // A switched-off jar is not loaded and does not count.
    tokio::fs::write(
        mods.join("otherui.jar.disabled"),
        breaking("otherui", "Other UI"),
    )
    .await
    .unwrap();
    let (_api, _provider, sources) = mock_sources(vulkan_switch_routes());
    let options = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: Vec::new(),
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.failed, ["VulkanMod: сначала удалите: Some UI"]);
    assert!(!mods.join("vulkanmod.jar").exists());
    assert!(!mods.join("sodium.jar").exists());
}

#[tokio::test]
async fn vulkanmod_the_loader_refuses_is_reported_instead_of_sodium() {
    let vulkanmod = boost_jar(
        &serde_json::json!({ "schemaVersion": 1, "id": "vulkanmod", "name": "VulkanMod", "version": "0.5.5", "depends": { "fabricloader": ">=0.99.0" } }),
    );
    let (temp, store, installer) =
        served_fixture(HashMap::from([("vulkanmod.jar", vulkanmod)])).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _provider, sources) = mock_sources(vulkan_switch_routes());
    let options = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: Vec::new(),
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.engine, None);
    assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
    assert!(
        report.failed[0].starts_with("VulkanMod: "),
        "{:?}",
        report.failed
    );
    assert!(
        report.failed[0].contains("Fabric Loader"),
        "{:?}",
        report.failed
    );
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(!mods.join("sodium.jar").exists());
    assert!(!mods.join("vulkanmod.jar").exists());
}

#[tokio::test]
async fn mods_against_vulkanmod_do_not_matter_where_it_has_no_build() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let mut instance = seed_instance();
    let mut fast = file_record(
        &ContentFile {
            provider: "modrinth".into(),
            project_id: "5ZwdcRci".into(),
            file_id: "fast".into(),
            display_name: "ImmediatelyFast".into(),
            filename: "immediatelyfast.jar".into(),
            channel: chelauncher_domain::content::ReleaseChannel::Release,
            minecraft_versions: vec!["1.20.1".into()],
            loaders: vec![LoaderType::Fabric],
            dependencies: Vec::new(),
            length: 3,
            download_url: None,
            sha1: None,
        },
        Uuid::new_v4(),
    )
    .unwrap();
    fast.project_name = Some("ImmediatelyFast".into());
    instance.managed_mods.push(fast);
    store.create_atomic(&instance).await.unwrap();
    let routes = modrinth_mod("AANobbMI", "sodium", "Sodium", "sodium.jar")
        .into_iter()
        .collect::<HashMap<_, _>>();
    let (_api, _provider, sources) = mock_sources(routes);
    let options = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: Vec::new(),
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.engine.as_deref(), Some("Sodium"));
    assert!(report.unavailable.contains(&"VulkanMod".to_string()));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(
        temp.path()
            .join("instances/Test/minecraft/mods/sodium.jar")
            .exists()
    );
}

#[tokio::test]
async fn vulkan_choice_on_forge_falls_back_to_the_usual_core() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let mut instance = seed_instance();
    instance.loader = LoaderSpec {
        loader_type: LoaderType::Forge,
        version: Some("47.4.0".into()),
    };
    store.create_atomic(&instance).await.unwrap();
    let mut routes = modrinth_mod("sk9rgfiA", "embeddium", "Embeddium", "embeddium.jar")
        .into_iter()
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/sk9rgfiA/version".into(),
        serde_json::json!([modrinth_version(
            "embeddium-forge",
            "sk9rgfiA",
            &["forge"],
            &serde_json::json!([])
        )]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let options = BoostOptions {
        engine: RenderEngine::Vulkan,
        extras: Vec::new(),
    };
    let report = installer
        .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.engine.as_deref(), Some("Embeddium"));
    assert_eq!(report.installed, ["Embeddium"]);
    // VulkanMod is never offered for Forge: the choice was saved for another loader.
    assert!(!report.unavailable.contains(&"VulkanMod".to_string()));
    // Without VulkanMod nothing excludes the mods it would have left out.
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert!(
        temp.path()
            .join("instances/Test/minecraft/mods/embeddium-forge.jar")
            .exists()
    );
}

#[tokio::test]
#[ignore = "downloads real JARs from Modrinth into temporary instances, never launches Minecraft"]
async fn live_boost_fabric_1211() {
    let sources = ContentSources::new(None, Arc::new(crate::ModrinthProvider::new().unwrap()));
    let downloads = Arc::new(chelauncher_platform::HttpDownloadManager::new().unwrap());
    for (engine, expected) in [
        (RenderEngine::Auto, "Sodium"),
        (RenderEngine::Vulkan, "VulkanMod"),
    ] {
        let (_temp, store, installer) = fixture(vec![], false).await;
        let installer = installer.with_downloads(downloads.clone());
        let mut instance = seed_instance();
        instance.minecraft_version = "1.21.1".into();
        instance.loader.version = Some("0.20.1".into());
        store.create_atomic(&instance).await.unwrap();
        let options = BoostOptions {
            engine,
            extras: crate::BOOST_EXTRAS
                .iter()
                .map(|item| item.id.to_string())
                .collect(),
        };
        let report = installer
            .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
            .await
            .unwrap();
        println!(
            "{expected} installed {:?}, unavailable {:?}, skipped {:?}, failed {:?}",
            report.installed, report.unavailable, report.skipped, report.failed
        );
        assert_eq!(report.engine.as_deref(), Some(expected));
        assert!(report.instance.overrides.performance_flags);
        let mut unique = HashSet::new();
        for entry in &report.instance.managed_mods {
            assert!(unique.insert(entry.filename.to_lowercase()));
            let jar = installer
                .instances_root
                .join("Test/minecraft/mods")
                .join(&entry.filename);
            assert!(jar.is_file());
        }
        let repeat = installer
            .install_fps_boost(&sources, instance.id, &options, CancellationToken::new())
            .await
            .unwrap();
        println!(
            "Repeat {expected} installed {:?}, skipped {:?}, failed {:?}",
            repeat.installed, repeat.skipped, repeat.failed
        );
        assert_eq!(repeat.engine.as_deref(), Some(expected));
        assert!(repeat.installed.is_empty());
    }
}
