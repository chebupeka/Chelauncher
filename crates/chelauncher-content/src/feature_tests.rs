//! End-to-end pack tests with temporary `SQLite` and real ZIP/JAR files. Network access requires an opt-in test.
use super::*;

#[tokio::test]
async fn pin_persists_preview_does_not_install_and_stale_selection_is_rejected() {
    let (temp, store, installer, pack) = installed_root().await;
    let root = mod_id(&pack, 1);
    let mut routes = mod_routes();
    let mut newer = raw_file(1, 11, "root-2.jar");
    newer["dependencies"] = serde_json::json!([{"modId":2,"relationType":3}]);
    routes.insert(
        "/v1/mods/1/files/11".into(),
        serde_json::json!({"data":newer}),
    );
    routes.insert(
        "/v1/mods/1/files".into(),
        serde_json::json!({"data":[raw_file(1,10,"root.jar"),newer],"pagination":{"totalCount":2}}),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let preview = installer
        .preview_updates(&sources, pack.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(preview.len(), 1);
    assert_eq!(preview[0].mod_id, root);
    let files = temp.path().join("instances/Test/minecraft/mods");
    assert!(files.join("root.jar").is_file());
    assert!(!files.join("root-2.jar").exists());
    let choices = [UpdateChoice {
        mod_id: root,
        current: preview[0].current.clone(),
        file_id: preview[0].file.file_id.clone(),
    }];
    installer.pin_mod(pack.id, root, true).await.unwrap();
    assert!(
        store
            .get(pack.id)
            .await
            .unwrap()
            .unwrap()
            .overrides
            .pinned_mods
            .contains(&root)
    );
    assert!(
        installer
            .preview_updates(&sources, pack.id, CancellationToken::new())
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        installer
            .update_selected(&sources, pack.id, Some(&choices), CancellationToken::new())
            .await
            .is_err()
    );
    installer.pin_mod(pack.id, root, false).await.unwrap();
    let report = installer
        .update_selected(&sources, pack.id, Some(&choices), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 1);
    assert!(files.join("root-2.jar").is_file());
    assert!(!files.join("root.jar").exists());
    assert!(
        installer
            .update_selected(&sources, pack.id, Some(&choices), CancellationToken::new())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn bulk_actions_keep_files_and_dependencies_consistent() {
    let (temp, _, installer, pack) = installed_root().await;
    let root = mod_id(&pack, 1);
    let dep = mod_id(&pack, 2);
    let files = temp.path().join("instances/Test/minecraft/mods");
    assert!(installer.disable_mods(pack.id, &[dep]).await.is_err());
    assert!(installer.disable_mods(pack.id, &[dep, dep]).await.is_err());
    assert!(files.join("dep.jar").is_file());
    let next = installer.disable_mods(pack.id, &[dep, root]).await.unwrap();
    assert!(next.managed_mods.iter().all(|m| !m.enabled));
    assert!(!files.join("root.jar").exists());
    assert!(!files.join("dep.jar").exists());
    let next = installer.remove_mods(pack.id, &[root, dep]).await.unwrap();
    assert!(next.managed_mods.is_empty());
    assert!(
        !std::fs::read_dir(files)
            .unwrap()
            .flatten()
            .any(|e| e.path().is_file())
    );
}

#[tokio::test]
async fn local_batch_and_mrpack_roundtrip_with_dependency_and_configuration() {
    use crate::modrinth::ExportLookup;
    let (temp, store, installer) = fixture(vec![], false).await;
    let pack = seed_instance();
    store.create_atomic(&pack).await.unwrap();
    let root = temp.path().join("root.jar");
    let base = temp.path().join("base.jar");
    std::fs::write(&root,zip_archive(&[("fabric.mod.json",br#"{"schemaVersion":1,"id":"myroot","version":"1.0.0","depends":{"base":"*","minecraft":">=1.20"}}"#)])).unwrap();
    std::fs::write(
        &base,
        zip_archive(&[(
            "fabric.mod.json",
            br#"{"schemaVersion":1,"id":"base","version":"2.0.0"}"#,
        )]),
    )
    .unwrap();
    let game = temp.path().join("instances/Test/minecraft");
    assert!(
        installer
            .install_local_jars(pack.id, vec![root.clone()])
            .await
            .is_err()
    );
    assert!(!game.join("mods/root.jar").exists());
    let added = installer
        .install_local_jars(pack.id, vec![root.clone(), base])
        .await
        .unwrap();
    assert_eq!(added.managed_mods.len(), 2);
    assert!(
        installer
            .install_local_jars(pack.id, vec![root])
            .await
            .is_err()
    );
    std::fs::create_dir_all(game.join("config")).unwrap();
    std::fs::write(game.join("config/style.json"), "{}").unwrap();
    std::fs::write(game.join("config/token.json"), "private").unwrap();
    let provider = verify_hash_matching(&installer, &pack, &game, temp.path()).await;
    let file = temp.path().join("test.mrpack");
    let report = installer
        .export_mrpack(
            &provider,
            pack.id,
            file.clone(),
            true,
            true,
            ExportLookup::Offline,
        )
        .await
        .unwrap();
    assert_eq!((report.included, report.linked, report.settings), (2, 0, 1));
    let imported = installer.import_mrpack(file, true).await.unwrap();
    assert_ne!(imported.id, pack.id);
    assert_eq!(imported.loader, pack.loader);
    let copied = temp
        .path()
        .join("instances")
        .join(&imported.directory_name)
        .join("minecraft");
    assert!(copied.join("config/style.json").exists());
    assert!(!copied.join("config/token.json").exists());
    assert_eq!(
        std::fs::read(copied.join("mods/root.jar")).unwrap(),
        std::fs::read(game.join("mods/root.jar")).unwrap()
    );
    assert_eq!(
        imported
            .managed_mods
            .iter()
            .find(|m| m.filename == "root.jar")
            .unwrap()
            .required_dependencies
            .len(),
        1
    );
    assert!(store.get(imported.id).await.unwrap().is_some());
}

async fn verify_hash_matching(
    installer: &CurseForgeInstaller,
    pack: &InstanceManifest,
    game: &std::path::Path,
    base: &std::path::Path,
) -> std::sync::Arc<crate::ModrinthProvider> {
    use crate::modrinth::ExportLookup;
    use sha1::Digest as _;
    use sha2::Digest as _;
    let bytes = std::fs::read(game.join("mods/root.jar")).unwrap();
    let sha1 = hex::encode(sha1::Sha1::digest(&bytes));
    let sha512 = hex::encode(sha2::Sha512::digest(&bytes));
    let api_url = "https://cdn.modrinth.com/data/project/versions/version/published.jar";
    let versions = serde_json::json!({(sha512.clone()): {
        "id":"version","project_id":"project",
        "files":[{"url":"https://cdn.modrinth.com/other.jar","primary":true,"filename":"other.jar","size":bytes.len(),"hashes":{}},
                 {"url":api_url,"primary":false,"filename":"published.jar","size":bytes.len(),
                   "hashes":{"sha1":sha1,"sha512":sha512}}]
    }});
    let (api, _) = crate::test_support::mock_api(std::collections::HashMap::from([(
        "/mr/version_files".to_owned(),
        versions,
    )]));
    let provider = api.modrinth();
    let file = base.join("test.mrpack");
    assert!(
        installer
            .export_mrpack(
                &provider,
                pack.id,
                file.clone(),
                false,
                false,
                ExportLookup::Offline
            )
            .await
            .is_err()
    );
    assert!(!file.exists());
    assert!(
        installer
            .export_mrpack(
                &provider,
                pack.id,
                file.clone(),
                false,
                false,
                ExportLookup::Versions
            )
            .await
            .is_err()
    );
    assert!(api.requests("/mr/version_files").is_empty());
    let by_hash = base.join("published.mrpack");
    let matched = installer
        .export_mrpack(
            &provider,
            pack.id,
            by_hash.clone(),
            true,
            false,
            ExportLookup::Hashes,
        )
        .await
        .unwrap();
    assert_eq!((matched.linked, matched.included), (1, 1));
    let query = api.requests("/mr/version_files");
    assert_eq!(query.len(), 1);
    assert_eq!(query[0]["algorithm"], "sha512");
    let sent = query[0]["hashes"].as_array().unwrap();
    assert_eq!(sent.len(), 2);
    assert!(sent.iter().all(|h| h.as_str().unwrap().len() == 128));
    assert!(sent.iter().any(|h| h == &sha512));
    assert_eq!(query[0].as_object().unwrap().len(), 2);
    let mut archive = zip::ZipArchive::new(std::fs::File::open(by_hash).unwrap()).unwrap();
    let manifest: serde_json::Value =
        serde_json::from_reader(archive.by_name("modrinth.index.json").unwrap()).unwrap();
    assert_eq!(manifest["files"][0]["downloads"][0], api_url);
    assert_eq!(manifest["files"][0]["path"], "mods/root.jar");
    assert!(archive.by_name("overrides/mods/root.jar").is_err());
    assert!(archive.by_name("overrides/mods/base.jar").is_ok());
    provider
}

#[tokio::test]
async fn mrpack_layers_optional_files_and_rejected_paths() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let manifest = serde_json::json!({"game":"minecraft","formatVersion":1,"name":"Example","versionId":"v1",
        "dependencies":{"minecraft":"1.21.1","fabric-loader":"0.16.0"},
        "files":(["unsupported","optional"].iter().map(|side|serde_json::json!({
          "path":format!("mods/{side}.jar"),"hashes":{"sha1":"a".repeat(40),"sha512":"a".repeat(128)},
          "downloads":["https://127.0.0.1/never"],"fileSize":1,"env":{"client":side,"server":"required"}
        })).collect::<Vec<_>>())});
    let data = serde_json::to_vec(&manifest).unwrap();
    let path = temp.path().join("test.mrpack");
    std::fs::write(
        &path,
        zip_archive(&[
            ("modrinth.index.json", &data),
            ("client-overrides/config/file", b"client"),
            ("overrides/config/file", b"default"),
            ("server-overrides/server.properties", b"server"),
        ]),
    )
    .unwrap();
    let pack = installer.import_mrpack(path.clone(), false).await.unwrap();
    let game = temp
        .path()
        .join("instances")
        .join(pack.directory_name)
        .join("minecraft");
    assert_eq!(std::fs::read(game.join("config/file")).unwrap(), b"client");
    assert!(!game.join("server.properties").exists());
    assert!(installer.import_mrpack(path.clone(), true).await.is_err());
    for name in [
        "overrides/../../escape",
        "overrides/a:stream",
        "overrides/COM1.txt",
        "client-overrides/NUL",
        "overrides/foo\\bar",
        "C:/ops",
        "/abs",
        "overrides/.. /escape",
    ] {
        std::fs::write(
            &path,
            zip_archive(&[("modrinth.index.json", &data), (name, b"oops")]),
        )
        .unwrap();
        assert!(
            installer.import_mrpack(path.clone(), false).await.is_err(),
            "path {name} accepted"
        );
    }
    assert_eq!(store.list().await.unwrap().len(), 1);
}

#[tokio::test]
#[ignore = "contacts Modrinth for one public Fabric API release, in a temporary instance"]
async fn live_linked_mrpack_roundtrip() {
    use crate::modrinth::{ExportLookup, ModrinthProvider};
    let (temp, store, installer) = fixture(vec![], false).await;
    let provider = ModrinthProvider::new().unwrap();
    // Public Fabric API 0.116.19+1.21.1. No input from any local library is used.
    let version = "xAFIszFy";
    let downloads = provider
        .export_links(ExportLookup::Versions, &[version.to_owned()])
        .await
        .unwrap();
    let (sha512, file) = downloads
        .iter()
        .find(|(_, f)| {
            std::path::Path::new(f.url.path())
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        })
        .unwrap();
    assert_eq!(file.size, 2_453_994);
    let mut index = serde_json::json!({
        "game":"minecraft","formatVersion":1,"name":"Public roundtrip","versionId":"v1",
        "dependencies":{"minecraft":"1.21.1","fabric-loader":"0.16.14"},
        "files":[{"path":"mods/public.jar","hashes":{"sha1":file.sha1,"sha512":sha512},
            "downloads":[file.url.as_str()],"fileSize":file.size,"env":{"client":"required","server":"required"}}]
    });
    let path = temp.path().join("public.mrpack");
    let write = |value: &serde_json::Value| {
        let data = serde_json::to_vec(value).unwrap();
        std::fs::write(&path, zip_archive(&[("modrinth.index.json", &data)])).unwrap();
    };
    write(&index);
    let original = installer.import_mrpack(path.clone(), false).await.unwrap();
    assert_eq!(original.managed_mods.len(), 1);
    let item = &original.managed_mods[0];
    assert_eq!(item.modrinth_project_id.as_deref(), Some("P7dR8mSH"));
    assert_eq!(item.modrinth_version_id.as_deref(), Some(version));
    for mode in [ExportLookup::Versions, ExportLookup::Hashes] {
        let output = temp.path().join(format!("{mode:?}.mrpack"));
        let report = installer
            .export_mrpack(&provider, original.id, output.clone(), false, false, mode)
            .await
            .unwrap();
        assert_eq!((report.linked, report.included, report.settings), (1, 0, 0));
        assert!(output.metadata().unwrap().len() < 8192);
        let fresh = installer.import_mrpack(output, false).await.unwrap();
        assert_ne!(original.id, fresh.id);
        assert_eq!(
            fresh.managed_mods[0].modrinth_version_id.as_deref(),
            Some(version)
        );
    }
    index["files"][0]["hashes"]["sha512"] = serde_json::json!("0".repeat(128));
    write(&index);
    assert!(installer.import_mrpack(path, false).await.is_err());
    assert_eq!(store.list().await.unwrap().len(), 3);
}

#[tokio::test]
#[ignore = "read-only check of active JARs in a supplied local instance, always offline"]
async fn local_instance_export_import() {
    use crate::modrinth::ExportLookup;
    let input = std::path::PathBuf::from(std::env::var_os("CHELAUNCHER_TEST_INSTANCE").unwrap());
    let source: InstanceManifest =
        serde_json::from_slice(&std::fs::read(input.join("instance.json")).unwrap()).unwrap();
    let (temp, store, installer) = fixture(vec![], false).await;
    let mut pack = seed_instance();
    pack.loader = source.loader;
    pack.minecraft_version = source.minecraft_version;
    pack.managed_mods = source.managed_mods;
    pack.validate().unwrap();
    store.create_atomic(&pack).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&mods).unwrap();
    let mut included = Vec::new();
    for entry in std::fs::read_dir(input.join("minecraft/mods")).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        let lower = name.to_ascii_lowercase();
        if !entry
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            || !entry.file_type().unwrap().is_file()
        {
            continue;
        }
        std::fs::copy(entry.path(), mods.join(&name)).unwrap();
        if !lower.starts_with("chelauncher-menu-")
            && !lower.starts_with("chelauncher-customskinloader")
        {
            included.push(name);
        }
    }
    let file = temp.path().join("offline.mrpack");
    let provider = crate::ModrinthProvider::new().unwrap();
    let report = installer
        .export_mrpack(
            &provider,
            pack.id,
            file.clone(),
            true,
            false,
            ExportLookup::Offline,
        )
        .await
        .unwrap();
    assert_eq!(report.included, included.len());
    assert_eq!((report.linked, report.settings), (0, 0));
    let copy = installer.import_mrpack(file, true).await.unwrap();
    assert_eq!(pack.loader, copy.loader);
    assert_eq!(pack.minecraft_version, copy.minecraft_version);
    assert_eq!(copy.managed_mods.len(), included.len());
    let target = temp
        .path()
        .join("instances")
        .join(&copy.directory_name)
        .join("minecraft/mods");
    for name in &included {
        assert!(
            std::fs::read(mods.join(name)).unwrap() == std::fs::read(target.join(name)).unwrap()
        );
    }
    let plan = crate::server_plan(&target, &copy.loader, &copy.minecraft_version, &[]).unwrap();
    assert_eq!(plan.files.len(), included.len());
    println!(
        "Verified {}: {} byte-identical JARs, {} candidates for server, {} server compatibility warnings",
        copy.minecraft_version,
        included.len(),
        plan.files.iter().filter(|m| m.included).count(),
        plan.issues.len()
    );
}

struct Published(Vec<u8>);
#[async_trait]
impl DownloadManager for Published {
    async fn download(&self, request: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
        assert_eq!(
            request.url.as_str(),
            "https://cdn.modrinth.com/data/project/versions/version/missing.jar"
        );
        assert!(request.headers.is_empty());
        tokio::fs::write(&request.destination, &self.0)
            .await
            .unwrap();
        Ok(request.destination.clone())
    }
}

#[tokio::test]
async fn room_copy_reuses_exact_jars_and_only_publishes_verified_files() {
    use sha1::Digest as _;
    use sha2::Digest as _;
    let (temp, store, installer) = fixture(vec![], false).await;
    let pack = seed_instance();
    store.create_atomic(&pack).await.unwrap();
    let game = temp.path().join("instances/Test/minecraft");
    let mods = game.join("mods");
    let host = temp.path().join("host");
    for dir in [&mods, &host] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let shared = zip_archive(&[(
        "fabric.mod.json",
        br#"{"schemaVersion":1,"id":"base","version":"2.0.0"}"#,
    )]);
    let missing=zip_archive(&[("fabric.mod.json",br#"{"schemaVersion":1,"id":"more","name":"More","version":"1.0.0","depends":{"base":"*","minecraft":">=1.20"}}"#)]);
    let server = zip_archive(&[(
        "fabric.mod.json",
        br#"{"schemaVersion":1,"id":"private","version":"1","environment":"server"}"#,
    )]);
    let client = zip_archive(&[(
        "fabric.mod.json",
        br#"{"schemaVersion":1,"id":"hud","version":"1","environment":"client"}"#,
    )]);
    for (name, data) in [
        ("base.jar", &shared),
        ("missing.jar", &missing),
        ("private.jar", &server),
        ("hud.jar", &client),
    ] {
        std::fs::write(host.join(name), data).unwrap();
    }
    std::fs::write(mods.join("renamed.jar"), &shared).unwrap();
    std::fs::write(mods.join("my.jar"), &client).unwrap();
    std::fs::write(game.join("options.txt"), "custom").unwrap();
    let files = crate::room_inventory(&host, &host, &pack).unwrap();
    assert_eq!(files.len(), 2);
    let needed = crate::room_missing(&mods, &files).unwrap();
    assert_eq!(needed.len(), 1);
    let sha1 = hex::encode(sha1::Sha1::digest(&missing));
    let sha512 = hex::encode(sha2::Sha512::digest(&missing));
    assert_eq!(needed[0].sha512, sha512);
    let versions = serde_json::json!({(sha512.clone()):{
        "id":"version","project_id":"project",
        "files":[{"url":"https://cdn.modrinth.com/data/project/versions/version/missing.jar","primary":true,
            "filename":"missing.jar","size":missing.len(),"hashes":{"sha1":sha1,"sha512":sha512}}]
    }});
    let (api, _) =
        crate::test_support::mock_api(HashMap::from([("/mr/version_files".to_owned(), versions)]));
    let provider = api.modrinth();
    let bad = installer.with_downloads(Arc::new(Published(vec![0; missing.len()])));
    assert!(
        bad.install_room_copy(&provider, None, &pack, files.clone())
            .await
            .is_err()
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("instances"))
            .unwrap()
            .count(),
        1
    );
    let good = installer.with_downloads(Arc::new(Published(missing)));
    let copy = good
        .install_room_copy(&provider, None, &pack, files.clone())
        .await
        .unwrap();
    let destination = temp
        .path()
        .join("instances")
        .join(&copy.directory_name)
        .join("minecraft");
    assert_ne!(copy.id, pack.id);
    assert_eq!(copy.managed_mods.len(), 2);
    assert!(
        copy.managed_mods
            .iter()
            .any(|m| m.modrinth_project_id.as_deref() == Some("project"))
    );
    assert!(!destination.join("options.txt").exists());
    assert!(
        crate::room_missing(&destination.join("mods"), &files)
            .unwrap()
            .is_empty()
    );
    assert_eq!(std::fs::read(mods.join("renamed.jar")).unwrap(), shared);
    assert_eq!(std::fs::read(mods.join("my.jar")).unwrap(), client);
    assert_eq!(std::fs::read_dir(mods).unwrap().count(), 2);
}

#[tokio::test]
async fn room_includes_only_required_client_libraries_and_checks_versions() {
    let (temp, store, installer) = fixture(vec![], false).await;
    let mut pack = seed_instance();
    pack.loader.loader_type = chelauncher_domain::instance::LoaderType::Forge;
    pack.loader.version = Some("47.4.0".into());
    pack.minecraft_version = "1.20.1".into();
    store.create_atomic(&pack).await.unwrap();
    let mods = temp.path().join("instances/Test/minecraft/mods");
    let server = temp.path().join("host");
    for folder in [&mods, &server] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let archive = |id: &str, version: &str, deps: &str| {
        let meta =
            format!("[[mods]]\nmodId='{id}'\ndisplayName='{id}'\nversion='{version}'\n{deps}");
        zip_archive(&[("META-INF/mods.toml", meta.as_bytes())])
    };
    let both = archive(
        "worldtool",
        "1.0",
        r"
[[dependencies.worldtool]]
modId='embeddium'
mandatory=true
versionRange='[2.0,)'
side='CLIENT'
[[dependencies.worldtool]]
modId='modmenu'
mandatory=false
side='CLIENT'
",
    );
    let newer = archive("embeddium", "2.1", "");
    let old = archive("embeddium", "1.0", "");
    std::fs::write(server.join("world.jar"), &both).unwrap();
    std::fs::write(mods.join("world.jar"), &both).unwrap();
    std::fs::write(mods.join("menu.jar"), archive("modmenu", "3.0", "")).unwrap();
    std::fs::write(mods.join("old.jar.disabled"), &old).unwrap();
    let (api, _) = crate::test_support::mock_api(HashMap::new());
    let provider = api.modrinth();
    let inventory = || crate::room_inventory(&server, &mods, &pack).unwrap();
    let missing = inventory();
    assert_eq!(missing.len(), 1);
    assert!(
        installer
            .install_room_copy(&provider, None, &pack, missing)
            .await
            .is_err()
    );
    std::fs::write(mods.join("client.jar"), &old).unwrap();
    assert!(
        installer
            .install_room_copy(&provider, None, &pack, inventory())
            .await
            .is_err()
    );
    std::fs::write(mods.join("client.jar"), &newer).unwrap();
    let selected = inventory();
    assert_eq!(
        selected.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["worldtool", "embeddium"]
    );
    let copy = installer
        .install_room_copy(&provider, None, &pack, selected)
        .await
        .unwrap();
    assert_eq!(copy.managed_mods.len(), 2);
    assert!(mods.join("menu.jar").is_file());
}
