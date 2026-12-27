use super::*;
use serde_json::json;

fn fabric(id: &str, depends: &serde_json::Value) -> Vec<u8> {
    boost_jar(&json!({
        "schemaVersion": 1, "id": id, "version": "2.0.0", "depends": depends,
        "suggests": {"optional": "*"}, "recommends": {"extra": "*"}
    }))
}

#[tokio::test]
async fn cross_catalog_duplicate_and_second_click_are_successful_without_writes() {
    let (temp, store, installer) = served_fixture(HashMap::new()).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = more_culling_routes();
    routes.insert(
        "/v1/mods/348521".into(),
        json!({"data":{
            "id":348_521, "name":"Cloth Config API (Fabric/Forge/NeoForge)", "slug":"cloth-config",
            "summary":"", "downloadCount":1, "classId":6, "links":{}
        }}),
    );
    let (api, _, sources) = mock_sources(routes);
    add_from_modrinth(&installer, &sources, instance.id, "cloth-config").await;
    let before = store.get(instance.id).await.unwrap().unwrap();
    for (provider, id) in [("modrinth", "9s6osm5g"), ("curseforge", "348521")] {
        let added = installer
            .install_mod(
                &sources,
                instance.id,
                provider,
                id,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(added, before);
    }
    assert!(api.requests("/v1/mods/348521/files").is_empty());
    assert_eq!(
        std::fs::read_dir(temp.path().join("instances/Test/minecraft/mods"))
            .unwrap()
            .count(),
        1
    );
}

#[tokio::test]
async fn reads_transitive_requirements_from_archives_and_links_shared_libraries() {
    let files = HashMap::from([
        (
            "first.jar",
            fabric(
                "first",
                &json!({"minecraft":"1.20.1", "java":">=17", "cloth-config":">=1"}),
            ),
        ),
        ("second.jar", fabric("second", &json!({"cloth-config":"*"}))),
        (
            "cloth-config.jar",
            fabric(
                "cloth-config",
                &json!({"fabric-api-base":"*", "fabricloader":">=0.12"}),
            ),
        ),
        (
            "fabric-api.jar",
            boost_jar(
                &json!({"schemaVersion":1,"id":"fabric-api","version":"2.0.0","provides":["fabric-api-base"]}),
            ),
        ),
    ]);
    let (temp, store, installer) = served_fixture(files).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = two_modrinth_mods();
    routes.extend(more_culling_routes());
    routes.extend(modrinth_mod(
        "P7dR8mSH",
        "fabric-api",
        "Fabric API",
        "fabric-api.jar",
    ));
    let (api, _, sources) = mock_sources(routes);
    for slug in ["first", "second"] {
        add_from_modrinth(&installer, &sources, instance.id, slug).await;
    }
    let result = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(result.managed_mods.len(), 4);
    let lib = boost_record(&result, "9s6osm5g");
    let base = boost_record(&result, "P7dR8mSH");
    assert_eq!(lib.required_dependencies, [base.id]);
    assert!(!base.manually_installed && !lib.manually_installed);
    let first = boost_record(&result, "FirstId");
    let second = boost_record(&result, "SecondId");
    assert_eq!(first.required_dependencies, [lib.id]);
    assert_eq!(second.required_dependencies, [lib.id]);
    assert!(api.requests("/mr/project/optional").is_empty());
    assert_eq!(api.requests("/mr/project/cloth-config").len(), 1);
    let kept = installer.remove_mod(instance.id, first.id).await.unwrap();
    assert_eq!(kept.managed_mods.len(), 3);
    assert!(
        temp.path()
            .join("instances/Test/minecraft/mods/cloth-config.jar")
            .is_file()
    );
    assert!(
        installer
            .remove_mod(instance.id, second.id)
            .await
            .unwrap()
            .managed_mods
            .is_empty()
    );
}

#[tokio::test]
async fn wrong_or_missing_library_is_never_committed() {
    for mismatch in [true, false] {
        let (temp, store, installer) = served_fixture(HashMap::from([
            ("first.jar", fabric("first", &json!({"cloth-config":"*"}))),
            ("cloth-config.jar", fabric("unrelated", &json!({}))),
        ]))
        .await;
        let instance = seed_instance();
        store.create_atomic(&instance).await.unwrap();
        let mut routes = two_modrinth_mods();
        if mismatch {
            routes.extend(more_culling_routes());
        }
        let (_api, _, sources) = mock_sources(routes);
        let error = installer
            .install_mod(
                &sources,
                instance.id,
                "modrinth",
                "first",
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(error,DomainError::Incompatible(ref message) if message.contains("cloth-config")),
            "{error:?}"
        );
        assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
        assert!(
            !temp
                .path()
                .join("instances/Test/minecraft/mods/first.jar")
                .exists()
        );
    }
}

#[tokio::test]
async fn version_only_modrinth_pin_resolves_the_owning_project_and_exact_file() {
    let (_temp, store, installer) = fixture(vec![], false).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = two_modrinth_mods();
    routes.get_mut("/mr/project/FirstId/version").unwrap()[0]["dependencies"] = json!([
        {"project_id":null,"version_id":"pinned","dependency_type":"required"},
        {"project_id":"Other","version_id":"ignore","dependency_type":"optional"},
        {"project_id":"Bundled","dependency_type":"embedded"}
    ]);
    let mut pinned = routes["/mr/project/SecondId/version"][0].clone();
    pinned["id"] = json!("pinned");
    pinned["files"][0]["filename"] = json!("second-pinned.jar");
    routes.insert("/mr/version/pinned".into(), pinned);
    routes.insert(
        "/mr/project/SecondId".into(),
        routes["/mr/project/second"].clone(),
    );
    let (api, _, sources) = mock_sources(routes);
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    let result = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    let dep = boost_record(&result, "SecondId");
    assert_eq!(dep.modrinth_version_id.as_deref(), Some("pinned"));
    assert_eq!(
        boost_record(&result, "FirstId").required_dependencies,
        [dep.id]
    );
    assert_eq!(api.requests("/mr/version/pinned").len(), 1);
    assert!(api.requests("/mr/project/SecondId/version").is_empty());
}

#[tokio::test]
async fn update_can_bring_a_library_declared_only_in_the_new_jar() {
    let (_temp, store, installer) = served_fixture(HashMap::from([
        ("first.jar", fabric("first", &json!({}))),
        ("first2.jar", fabric("first", &json!({"cloth-config":"*"}))),
        ("cloth-config.jar", fabric("cloth-config", &json!({}))),
    ]))
    .await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let mut routes = two_modrinth_mods();
    let (_initial, _, sources) = mock_sources(routes.clone());
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    routes.extend(more_culling_routes());
    let mut updated = routes["/mr/project/FirstId/version"][0].clone();
    updated["id"] = json!("updated");
    updated["name"] = json!("First 2");
    updated["files"][0]["filename"] = json!("first2.jar");
    routes
        .get_mut("/mr/project/FirstId/version")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .insert(0, updated);
    let (_api, _, sources) = mock_sources(routes);
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(report.instance.managed_mods.len(), 2);
    assert_eq!(
        boost_record(&report.instance, "FirstId").required_dependencies,
        [boost_record(&report.instance, "9s6osm5g").id]
    );
}

#[tokio::test]
#[ignore = "downloads real client mods to an isolated temporary installation"]
async fn live_jade_and_more_culling_with_required_libraries() {
    let sources = ContentSources::new(None, Arc::new(crate::ModrinthProvider::new().unwrap()));
    let (_temp, store, installer) = fixture(vec![], false).await;
    let installer = installer.with_downloads(Arc::new(
        chelauncher_platform::HttpDownloadManager::new().unwrap(),
    ));
    let mut instance = seed_instance();
    instance.minecraft_version = "1.21.1".into();
    instance.loader.version = Some("0.20.1".into());
    store.create_atomic(&instance).await.unwrap();
    for slug in ["jade", "moreculling"] {
        let added = installer
            .install_mod(
                &sources,
                instance.id,
                "modrinth",
                slug,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        let previews = installer.mod_inventory(instance.id).await.unwrap();
        let ids = previews
            .iter()
            .flat_map(|m| m.mod_ids.iter().chain(&m.provides))
            .collect::<HashSet<_>>();
        let mut files = HashSet::new();
        for preview in &previews {
            assert!(files.insert(&preview.filename));
            for required in &preview.requires {
                assert!(
                    matches!(
                        required.as_str(),
                        "java" | "minecraft" | "fabricloader" | "mixinextras"
                    ) || ids.contains(required),
                    "missing {required} for {}",
                    preview.filename
                );
            }
        }
        println!("{slug}: {files:?}");
        let repeat = installer
            .install_mod(
                &sources,
                instance.id,
                "modrinth",
                slug,
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(repeat, added);
    }
    let instance = store.get(instance.id).await.unwrap().unwrap();
    let jade = instance
        .managed_mods
        .iter()
        .find(|m| m.filename.to_ascii_lowercase().starts_with("jade"))
        .unwrap();
    let api = boost_record(&instance, "P7dR8mSH");
    assert!(jade.required_dependencies.contains(&api.id));
    assert!(
        instance
            .managed_mods
            .iter()
            .any(|m| m.modrinth_project_id.as_deref() == Some("9s6osm5g"))
    );
}

fn other_loader_file(loader: LoaderType, id: &str, parent: bool) -> Vec<u8> {
    if loader == LoaderType::Quilt {
        let deps = if parent {
            json!(["net.test:second", "quilt_loader", {"id":"extra","optional":true}])
        } else {
            json!([])
        };
        let bytes =
            serde_json::to_vec(&json!({"quilt_loader":{"id":id,"version":"2.0.0","depends":deps}}))
                .unwrap();
        return zip_archive(&[("quilt.mod.json", &bytes)]);
    }
    let (path, required) = if loader == LoaderType::NeoForge {
        ("META-INF/neoforge.mods.toml", "type = \"required\"")
    } else {
        ("META-INF/mods.toml", "mandatory = true")
    };
    let mut body = format!("[[mods]]\nmodId = \"{id}\"\nversion = \"2.0.0\"\n");
    if parent {
        use std::fmt::Write as _;
        write!(
            body,
            r#"
[[dependencies.first]]
modId = "second"
{required}
versionRange = "[1.0,)"
side = "BOTH"
[[dependencies.first]]
modId = "server"
{required}
side = "SERVER"
[[dependencies.first]]
modId = "optional"
type = "optional"
mandatory = false
"#
        )
        .unwrap();
    }
    zip_archive(&[(path, body.as_bytes())])
}

#[tokio::test]
async fn non_fabric_loaders_install_only_client_requirements() {
    for (loader, slug, version) in [
        (LoaderType::Forge, "forge", "47.2.0"),
        (LoaderType::NeoForge, "neoforge", "47.1.1"),
        (LoaderType::Quilt, "quilt", "0.27.1"),
    ] {
        let (_temp, store, installer) = served_fixture(HashMap::from([
            ("first.jar", other_loader_file(loader, "first", true)),
            ("second.jar", other_loader_file(loader, "second", false)),
        ]))
        .await;
        let mut instance = seed_instance();
        instance.loader = LoaderSpec {
            loader_type: loader,
            version: Some(version.into()),
        };
        store.create_atomic(&instance).await.unwrap();
        let mut routes = two_modrinth_mods();
        for path in [
            "/mr/project/FirstId/version",
            "/mr/project/SecondId/version",
        ] {
            routes.get_mut(path).unwrap()[0]["loaders"] = json!([slug]);
        }
        let (api, _, sources) = mock_sources(routes);
        add_from_modrinth(&installer, &sources, instance.id, "first").await;
        let result = store.get(instance.id).await.unwrap().unwrap();
        assert_eq!(result.managed_mods.len(), 2, "{slug}");
        assert_eq!(
            boost_record(&result, "FirstId").required_dependencies,
            [boost_record(&result, "SecondId").id]
        );
        for skip in ["server", "extra", "optional", "quilt-loader"] {
            assert!(api.requests(&format!("/mr/project/{skip}")).is_empty());
        }
    }
}

#[tokio::test]
async fn local_jar_protects_its_library_even_if_the_manifest_has_no_edge() {
    let (temp, store, installer) = served_fixture(HashMap::from([
        ("first.jar", fabric("first", &json!({"second":"*"}))),
        ("second.jar", fabric("second", &json!({}))),
    ]))
    .await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _, sources) = mock_sources(two_modrinth_mods());
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    let result = store.get(instance.id).await.unwrap().unwrap();
    let second = boost_record(&result, "SecondId").id;
    let dir = temp.path().join("instances/Test/minecraft/mods");
    std::fs::write(
        dir.join("manual.jar"),
        fabric("manual", &json!({"second":"*"})),
    )
    .unwrap();
    let after = installer
        .remove_mod(instance.id, boost_record(&result, "FirstId").id)
        .await
        .unwrap();
    assert_eq!(after.managed_mods.len(), 1);
    assert!(
        matches!(installer.set_mod_enabled(instance.id,second,false).await,Err(DomainError::Conflict(reason)) if reason.contains("manual.jar"))
    );
    assert!(
        matches!(installer.remove_mod(instance.id,second).await,Err(DomainError::Conflict(reason)) if reason.contains("manual.jar"))
    );
    assert!(dir.join("second.jar").is_file());
    assert!(dir.join("manual.jar").is_file());
}

#[tokio::test]
async fn disabled_library_is_neither_duplicated_nor_silently_switched_on() {
    let (temp, store, installer) = served_fixture(HashMap::from([
        ("first.jar", fabric("first", &json!({"second":"*"}))),
        ("second.jar", fabric("second", &json!({}))),
    ]))
    .await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _, sources) = mock_sources(two_modrinth_mods());
    add_from_modrinth(&installer, &sources, instance.id, "second").await;
    let result = store.get(instance.id).await.unwrap().unwrap();
    let second = boost_record(&result, "SecondId").id;
    let off = installer
        .set_mod_enabled(instance.id, second, false)
        .await
        .unwrap();
    let add = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "first",
            None,
            CancellationToken::new(),
        )
        .await;
    assert!(matches!(add,Err(DomainError::Conflict(reason)) if reason.contains("second")));
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), off);
    let dir = temp.path().join("instances/Test/minecraft/mods");
    assert!(dir.join("second.jar.disabled").is_file());
    assert!(!dir.join("first.jar").exists());
}

#[tokio::test]
#[ignore = "downloads real Waystones and Balm JARs into temporary instances"]
async fn live_waystones_client_dependencies() {
    let sources = ContentSources::new(None, Arc::new(crate::ModrinthProvider::new().unwrap()));
    let downloads = Arc::new(chelauncher_platform::HttpDownloadManager::new().unwrap());
    for (loader, game, version) in [
        (LoaderType::Forge, "1.20.1", "47.4.10"),
        (LoaderType::NeoForge, "1.21.1", "21.1.219"),
        (LoaderType::Quilt, "1.20.1", "0.29.2"),
        (LoaderType::Fabric, "1.21.1", "0.20.1"),
    ] {
        let (_temp, store, installer) = fixture(vec![], false).await;
        let installer = installer.with_downloads(downloads.clone());
        let mut instance = seed_instance();
        instance.minecraft_version = game.into();
        instance.loader = LoaderSpec {
            loader_type: loader,
            version: Some(version.into()),
        };
        store.create_atomic(&instance).await.unwrap();
        let added = installer
            .install_mod(
                &sources,
                instance.id,
                "modrinth",
                "waystones",
                None,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        let previews = installer.mod_inventory(instance.id).await.unwrap();
        println!(
            "{loader:?} {game} files: {:?}",
            previews
                .iter()
                .map(|item| &item.filename)
                .collect::<Vec<_>>()
        );
        let record = |id: &str| {
            let item = previews
                .iter()
                .find(|p| p.mod_ids.iter().any(|key| key == id))
                .unwrap();
            added
                .managed_mods
                .iter()
                .find(|m| m.filename == item.filename)
                .unwrap()
        };
        let parent = record("waystones");
        let dependency = record("balm");
        assert!(parent.required_dependencies.contains(&dependency.id));
        assert!(parent.manually_installed && !dependency.manually_installed);
        assert!(installer.remove_mod(added.id, dependency.id).await.is_err());
        let cleaned = installer.remove_mod(added.id, parent.id).await.unwrap();
        assert!(cleaned.managed_mods.is_empty());
    }
}

#[tokio::test]
async fn simultaneous_clicks_add_one_copy_of_each_file() {
    let (temp, store, installer) = served_fixture(HashMap::from([
        ("first.jar", fabric("first", &json!({"second":"*"}))),
        ("second.jar", fabric("second", &json!({}))),
    ]))
    .await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (_api, _, sources) = mock_sources(two_modrinth_mods());
    let add = || {
        installer.install_mod(
            &sources,
            instance.id,
            "modrinth",
            "first",
            None,
            CancellationToken::new(),
        )
    };
    let (a, b) = tokio::join!(add(), add());
    let result = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(a.unwrap(), result);
    assert_eq!(b.unwrap(), result);
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(
        boost_record(&result, "FirstId").required_dependencies,
        [boost_record(&result, "SecondId").id]
    );
    assert_eq!(
        std::fs::read_dir(temp.path().join("instances/Test/minecraft/mods"))
            .unwrap()
            .count(),
        2
    );
}

#[tokio::test]
async fn nested_library_is_satisfied_locally_without_a_catalog_call() {
    let nested = fabric("second", &json!({}));
    let root = zip_archive(&[
        ("fabric.mod.json", br#"{"schemaVersion":1,"id":"first","version":"2.0.0","jars":[{"file":"libs/second.jar"}],"depends":{"second":"*","fabricloader":"*","minecraft":"1.20.1"}}"#),
        ("libs/second.jar",&nested),
    ]);
    let (_temp, store, installer) = served_fixture(HashMap::from([("first.jar", root)])).await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (api, _, sources) = mock_sources(two_modrinth_mods());
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    let result = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(result.managed_mods.len(), 1);
    assert!(result.managed_mods[0].required_dependencies.is_empty());
    assert!(api.requests("/mr/project/second").is_empty());
    assert_eq!(
        installer.mod_inventory(instance.id).await.unwrap()[0].provides,
        ["second"]
    );
}

#[tokio::test]
async fn reciprocal_jar_requirements_do_not_restart_resolution() {
    let (_temp, store, installer) = served_fixture(HashMap::from([
        ("first.jar", fabric("first", &json!({"second":"*"}))),
        ("second.jar", fabric("second", &json!({"first":"*"}))),
    ]))
    .await;
    let instance = seed_instance();
    store.create_atomic(&instance).await.unwrap();
    let (api, _, sources) = mock_sources(two_modrinth_mods());
    add_from_modrinth(&installer, &sources, instance.id, "first").await;
    let result = store.get(instance.id).await.unwrap().unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(api.requests("/mr/project/first").len(), 1);
    assert_eq!(api.requests("/mr/project/second").len(), 1);
}

#[tokio::test]
#[ignore = "requires CurseForge configuration and downloads client mods into a temporary pack"]
async fn live_cloth_duplicate_and_jade_from_curseforge() {
    use chelauncher_domain::content::ContentSearchQuery;
    let key = std::env::var("CHELAUNCHER_CURSEFORGE_API_KEY")
        .expect("configure CurseForge to run this test");
    let cf = CurseForgeProvider::new(crate::CurseForgeApiKey::new(key).unwrap()).unwrap();
    let sources = ContentSources::new(
        Some(Arc::new(cf)),
        Arc::new(crate::ModrinthProvider::new().unwrap()),
    );
    let (_temp, store, installer) = fixture(vec![], false).await;
    let installer = installer.with_downloads(Arc::new(
        chelauncher_platform::HttpDownloadManager::new().unwrap(),
    ));
    let mut instance = seed_instance();
    instance.minecraft_version = "1.21.1".into();
    instance.loader.version = Some("0.20.1".into());
    store.create_atomic(&instance).await.unwrap();
    let site = sources.get("curseforge").unwrap();
    let find = |title: &'static str| {
        let site = site.clone();
        async move {
            let query = ContentSearchQuery {
                kind: ContentKind::Mod,
                text: title.into(),
                minecraft_version: Some("1.21.1".into()),
                loader: Some(LoaderType::Fabric),
                category: None,
                page: 0,
                page_size: 20,
            };
            site.search(&query, CancellationToken::new())
                .await
                .unwrap()
                .items
                .into_iter()
                .find(|p| project_name_key(&p.name) == project_name_key(title))
                .unwrap()
        }
    };
    add_from_modrinth(&installer, &sources, instance.id, "9s6osm5g").await;
    let original = store.get(instance.id).await.unwrap().unwrap();
    assert!(
        original
            .managed_mods
            .iter()
            .any(|m| m.modrinth_project_id.as_deref() == Some("9s6osm5g"))
    );
    let cloth = find("Cloth Config API").await;
    let again = installer
        .install_mod(
            &sources,
            instance.id,
            "curseforge",
            &cloth.project_id,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(again, original);
    let jade = find("Jade").await;
    let complete_pack = installer
        .install_mod(
            &sources,
            instance.id,
            "curseforge",
            &jade.project_id,
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let previews = installer.mod_inventory(instance.id).await.unwrap();
    let by_id = |id: &str| {
        let file = previews
            .iter()
            .find(|p| p.mod_ids.iter().any(|key| key == id))
            .unwrap();
        complete_pack
            .managed_mods
            .iter()
            .find(|m| m.filename == file.filename)
            .unwrap()
    };
    assert!(
        by_id("jade")
            .required_dependencies
            .contains(&by_id("fabric-api").id)
    );
    assert_eq!(
        previews
            .iter()
            .filter(|p| p.filename.to_lowercase().starts_with("cloth-config"))
            .count(),
        1
    );
    println!("Verified Cloth Config duplicate across sites and a linked Fabric API for Jade");
}
