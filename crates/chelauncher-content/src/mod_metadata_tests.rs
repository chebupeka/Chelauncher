use super::*;
use crate::{CurseForgeInstaller, test_support::mock_sources};
use async_trait::async_trait;
use chelauncher_core::{
    DownloadManager, DownloadRequest, InstanceRepository, LoaderProvider, LoaderRegistry,
};
use chelauncher_domain::{
    DomainError, Result,
    instance::{
        InstalledMod, InstanceChangeSet, InstanceManifest, InstanceOrigin, InstanceOverrides,
        InstanceState, ModSource,
    },
};
use chelauncher_platform::SafeZipExtractor;
use chelauncher_storage::SqliteStore;
use chrono::Utc;
use serde_json::json;
use std::io::Write;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zip::write::SimpleFileOptions;

fn jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in entries {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn fabric_jar(json: &serde_json::Value) -> Vec<u8> {
    jar(&[("fabric.mod.json", json.to_string().as_bytes())])
}

fn parse(bytes: Vec<u8>, loader: LoaderType) -> Option<JarMetadata> {
    parse_archive(
        &mut ZipArchive::new(Cursor::new(bytes)).unwrap(),
        loader,
        0,
        Side::Client,
    )
}

fn fabric_mod(json: &serde_json::Value) -> JarMetadata {
    parse(fabric_jar(json), LoaderType::Fabric).unwrap()
}

/// Shapes of real `fabric.mod.json` files, trimmed to what the checks read.
fn sodium_json(version: &str) -> serde_json::Value {
    json!({ "schemaVersion": 1, "id": "sodium", "version": format!("{version}+mc1.21.11"), "name": "Sodium",
        "environment": "client", "provides": ["indium"],
        "depends": { "fabricloader": ">=0.16.0", "fabric-block-view-api-v2": "*" },
        "breaks": { "embeddium": "*", "vulkanmod": "*", "fabric-api": "<0.140.0", "moreculling": "<1.6.0-beta.2" } })
}

fn voxy_json() -> serde_json::Value {
    json!({ "schemaVersion": 1, "id": "voxy", "version": "0.2.16-beta", "name": "Voxy",
        "depends": { "minecraft": ["1.21.11"], "fabricloader": ">=0.14.22", "fabric-api": ">=0.91.1",
            "sodium": ["=0.8.4", "=0.8.6", "=0.8.7", "=0.8.11", "=0.8.12"] },
        "breaks": { "voxyworldgenv2": "=2.2.2" } })
}

fn immediatelyfast_json() -> serde_json::Value {
    json!({ "schemaVersion": 1, "id": "immediatelyfast", "version": "1.6.15+1.21.1", "name": "ImmediatelyFast",
        "depends": { "java": ">=21", "minecraft": ">=1.21 <=1.21.1", "fabricloader": ">=0.16.0" },
        "breaks": { "vulkanmod": "*" } })
}

fn vulkanmod_json() -> serde_json::Value {
    json!({ "schemaVersion": 1, "id": "vulkanmod", "version": "0.6.7+1.21.1", "name": "VulkanMod",
        "depends": { "fabricloader": ">=0.18.0", "minecraft": ["1.21", "1.21.1"] } })
}

fn sodium_extra_json() -> serde_json::Value {
    json!({ "schemaVersion": 1, "id": "sodium-extra", "version": "0.9.5+mc1.21.1", "name": "Sodium Extra",
        "depends": { "fabricloader": ">=0.20.1", "sodium": "0.8.13+mc1.21.1", "minecraft": "1.21.1" } })
}

const FERRITECORE_TOML: &str = r#"
modLoader = "javafml"
loaderVersion = "[1,)"
license = "MIT"
[[mods]]
modId = "ferritecore"
version = "7.0.3"
displayName = "Ferrite Core"
description = '''
Reduces memory usage.
'''
[[dependencies.ferritecore]]
modId = "neoforge"
type = "required"
versionRange = "[21.1.218,)"
ordering = "NONE"
side = "BOTH"
[[dependencies.ferritecore]]
modId = "minecraft"
type = "required"
versionRange = "[1.21.1,1.22)"
ordering = "NONE"
side = "BOTH"
"#;

const EMBEDDIUM_TOML: &str = r#"
modLoader="javafml"
loaderVersion="[1,)"
license="LGPL-3.0-only"
[[mods]]
modId="embeddium"
version="1.0.15+mc1.21.1"
displayName="Embeddium"
[[dependencies.embeddium]] #optional
    modId = "neoforge" #mandatory
    type = "required" #mandatory
    mandatory = true
    versionRange = "[21.1.15,)" #mandatory
    side = "CLIENT"
[[dependencies.embeddium]]
    modId = "sodium"
    type = "incompatible"
    versionRange = "[0,)"
    side = "CLIENT"
"#;

const FORGE_TOML: &str = r#"
modLoader = "javafml"
loaderVersion = "[47,)"
[[mods]]
modId = "ferritecore"
version = "${file.jarVersion}"
displayName = "Ferrite Core"
[[dependencies.ferritecore]]
modId = "forge"
mandatory = true
versionRange = "[46.0.1,)"
side = "BOTH"
[[dependencies.ferritecore]]
modId = "minecraft"
mandatory = true
versionRange = "[1.20,1.21)"
side = "BOTH"
[[dependencies.ferritecore]]
modId = "serveronly"
mandatory = true
side = "SERVER"
[[dependencies.ferritecore]]
modId = "jei"
mandatory = false
versionRange = "[15,)"
side = "BOTH"
"#;

/// `META-INF/neoforge.mods.toml` of jei-1.21.1-neoforge-19.64.0.455, comments left out.
const JEI_NEOFORGE_TOML: &str = r#"
modLoader="javafml" #mandatory
loaderVersion="[4,)" #mandatory
license="The MIT License (MIT)"
[[mods]] #mandatory
modId="jei" #mandatory
version="19.64.0.455" #mandatory
displayName="Just Enough Items" #mandatory
[[dependencies.jei]]
    modId="mezz_config" #mandatory
    type="required" #mandatory
    versionRange="[0.6.3,1.0.0)" #mandatory
    ordering="AFTER"
    side="BOTH"
[[dependencies.jei]]
    modId="mezz_config_gui"
    type="optional"
    versionRange="[0.5.5,)"
    ordering="AFTER"
    side="CLIENT"
[[dependencies.jei]]
    modId="neoforge" #mandatory
    type="required" #mandatory
    versionRange="[21.1.238,)" #mandatory
    ordering="NONE"
    side="BOTH"
[[dependencies.jei]]
    modId="minecraft" #mandatory
    type="required" #mandatory
    versionRange="[1.21, 1.21.1)" #mandatory
    ordering="NONE"
    side="BOTH"
"#;

/// `META-INF/mods.toml` of jei-1.21.1-forge-19.64.0.455, comments left out.
const JEI_FORGE_TOML: &str = r#"
modLoader="javafml" #mandatory
loaderVersion="[51,)" #mandatory
license="The MIT License (MIT)"
[[mods]] #mandatory
modId="jei" #mandatory
version="19.64.0.455" #mandatory
displayName="Just Enough Items" #mandatory
[[dependencies.jei]]
    modId="mezz_config" #mandatory
    mandatory=true #mandatory
    versionRange="[0.6.3,1.0.0)" #mandatory
    ordering="AFTER"
    side="BOTH"
[[dependencies.jei]]
    modId="forge" #mandatory
    mandatory=true #mandatory
    versionRange="[51.0.31,)" #mandatory
    ordering="NONE"
    side="BOTH"
[[dependencies.jei]]
    modId="minecraft" #mandatory
    mandatory=true #mandatory
    versionRange="[1.21, 1.21.1)" #mandatory
    ordering="NONE"
    side="BOTH"
"#;

fn loader(loader_type: LoaderType, version: &str) -> LoaderSpec {
    LoaderSpec {
        loader_type,
        version: Some(version.into()),
    }
}

fn installed(filename: &str, metadata: JarMetadata) -> InstalledJar {
    InstalledJar {
        filename: filename.into(),
        enabled: true,
        metadata: Arc::new(metadata),
    }
}

fn new_jar<'a>(file_key: &'a str, name: &'a str, metadata: &'a JarMetadata) -> NewJar<'a> {
    NewJar {
        file_key,
        name,
        metadata,
    }
}

#[test]
fn reads_fabric_metadata_with_nested_jars() {
    let nested = fabric_jar(
        &json!({ "schemaVersion": 1, "id": "fabric-api-base", "version": "1.0.5+4ebb5c083e" }),
    );
    let mut fabric = sodium_json("0.8.14");
    fabric["jars"] = json!([{ "file": "META-INF/jars/fabric-api-base.jar" }]);
    let bytes = jar(&[
        ("fabric.mod.json", fabric.to_string().as_bytes()),
        ("META-INF/jars/fabric-api-base.jar", &nested),
    ]);
    let metadata = parse(bytes, LoaderType::Fabric).unwrap();
    assert_eq!(metadata.mods[0].id, "sodium");
    assert_eq!(metadata.mods[0].name.as_deref(), Some("Sodium"));
    assert_eq!(
        metadata.mods[0].version.as_deref(),
        Some("0.8.14+mc1.21.11")
    );
    let bundled = metadata
        .bundled
        .iter()
        .map(|item| (item.id.as_str(), item.version.as_deref()))
        .collect::<Vec<_>>();
    assert_eq!(
        bundled,
        [
            ("indium", None),
            ("fabric-api-base", Some("1.0.5+4ebb5c083e"))
        ]
    );
    assert!(metadata.requirements.contains(&Requirement {
        id: "fabric-api".into(),
        relation: Relation::Breaks,
        constraint: Constraint::Semantic("<0.140.0".into()),
    }));
    let voxy = fabric_mod(&voxy_json());
    let sodium = voxy
        .requirements
        .iter()
        .find(|requirement| requirement.id == "sodium")
        .unwrap();
    assert_eq!(sodium.relation, Relation::Depends);
    assert_eq!(
        sodium.constraint.allows(Some("0.8.12+mc1.21.11")),
        Some(true)
    );
    assert_eq!(
        sodium.constraint.allows(Some("0.8.14+mc1.21.11")),
        Some(false)
    );
}

#[test]
fn skips_fabric_files_the_client_never_loads_or_cannot_parse() {
    let server =
        json!({ "schemaVersion": 1, "id": "server", "version": "1", "environment": "server" });
    assert!(parse(fabric_jar(&server), LoaderType::Fabric).is_none());
    let legacy = json!({ "id": "legacy", "version": "1", "requires": {} });
    assert!(parse(fabric_jar(&legacy), LoaderType::Fabric).is_none());
    assert!(
        parse(
            jar(&[("fabric.mod.json", b"{ not json")]),
            LoaderType::Fabric
        )
        .is_none()
    );
    // A raw line break inside a string is what many real files contain.
    let multiline = b"{\"schemaVersion\": 1, \"id\": \"lines\", \"version\": \"1.0\", \"description\": \"a\nb\"}";
    assert_eq!(
        parse(jar(&[("fabric.mod.json", multiline)]), LoaderType::Fabric)
            .unwrap()
            .mods[0]
            .id,
        "lines"
    );
    // Placeholders of development builds are unknown versions, not versions.
    let placeholder = json!({ "schemaVersion": 1, "id": "dev", "version": "${version}" });
    assert_eq!(fabric_mod(&placeholder).mods[0].version, None);
}

#[test]
fn reads_quilt_metadata_in_its_own_shapes() {
    let quilt = json!({ "schema_version": 1, "quilt_loader": {
        "id": "quilted_fabric_api", "version": "7.7.0+0.92.2-1.20.1", "metadata": { "name": "QFAPI" },
        "provides": ["fabric-api", { "id": "org.quiltmc:fabric", "version": "0.92.2" }],
        "depends": [
            { "id": "quilt_loader", "versions": ">=0.25.0" },
            { "id": "minecraft", "versions": { "all": [">=1.20-", "<1.20.2-"] } },
            { "id": "org.quiltmc:quilt_base", "versions": [">=6.0.0", "=5.9.0"] },
            "quilted_fabric_api_base",
            { "id": "optional_mod", "optional": true },
            { "id": "conditional_mod", "unless": "other" }
        ],
        "breaks": [{ "id": "old_mod", "versions": "<2.0.0" }] } });
    let metadata = parse(
        jar(&[("quilt.mod.json", quilt.to_string().as_bytes())]),
        LoaderType::Quilt,
    )
    .unwrap();
    assert_eq!(metadata.mods[0].id, "quilted_fabric_api");
    assert_eq!(metadata.mods[0].name.as_deref(), Some("QFAPI"));
    let bundled = metadata
        .bundled
        .iter()
        .map(|item| item.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(bundled, ["fabric-api", "fabric"]);
    let ids = metadata
        .requirements
        .iter()
        .map(|requirement| (requirement.id.as_str(), requirement.relation))
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            ("quilt_loader", Relation::Depends),
            ("minecraft", Relation::Depends),
            ("quilt_base", Relation::Depends),
            ("quilted_fabric_api_base", Relation::Depends),
            ("old_mod", Relation::Breaks),
        ]
    );
    let minecraft = &metadata.requirements[1].constraint;
    assert_eq!(minecraft.allows(Some("1.20.1")), Some(true));
    assert_eq!(minecraft.allows(Some("1.20.2")), Some(false));
    // Quilt also loads Fabric mods.
    assert_eq!(
        parse(fabric_jar(&voxy_json()), LoaderType::Quilt)
            .unwrap()
            .mods[0]
            .id,
        "voxy"
    );
}

#[test]
fn reads_neoforge_and_forge_tables() {
    let ferritecore = parse(
        jar(&[("META-INF/neoforge.mods.toml", FERRITECORE_TOML.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap();
    assert_eq!(ferritecore.mods[0].version.as_deref(), Some("7.0.3"));
    assert_eq!(
        ferritecore.requirements[0],
        Requirement {
            id: "neoforge".into(),
            relation: Relation::Depends,
            constraint: Constraint::Maven("[21.1.218,)".into()),
        }
    );
    // The loader range stays a requirement on `javafml`, which NeoForge leaves unjudged.
    assert_eq!(ferritecore.requirements.len(), 3);
    let embeddium = parse(
        jar(&[("META-INF/neoforge.mods.toml", EMBEDDIUM_TOML.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap();
    assert_eq!(embeddium.requirements[1].relation, Relation::Breaks);
    assert_eq!(embeddium.requirements[1].id, "sodium");

    let forge = parse(
        jar(&[
            (
                "META-INF/MANIFEST.MF",
                b"Manifest-Version: 1.0\r\nImplementation-Version: 6.0.1\r\n\r\n",
            ),
            ("META-INF/mods.toml", FORGE_TOML.as_bytes()),
        ]),
        LoaderType::Forge,
    )
    .unwrap();
    assert_eq!(forge.mods[0].version.as_deref(), Some("6.0.1"));
    // Server-side and optional dependencies cannot stop the client from starting.
    let ids = forge
        .requirements
        .iter()
        .map(|requirement| requirement.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["forge", "minecraft", "javafml"]);
    assert!(
        parse(
            jar(&[("META-INF/mods.toml", b"modLoader = [")]),
            LoaderType::Forge
        )
        .is_none()
    );
}

#[test]
fn multi_loader_jars_are_read_for_the_instance_loader() {
    let fabric = json!({ "schemaVersion": 1, "id": "asyncparticles", "version": "20.1.4.4",
        "depends": { "fabricloader": ">=0.17.0" } });
    let toml = "modLoader = \"javafml\"\nloaderVersion = \"[47,)\"\n[[mods]]\nmodId = \"asyncparticles\"\nversion = \"20.1.4.4\"\n";
    let bytes = jar(&[
        ("fabric.mod.json", fabric.to_string().as_bytes()),
        ("META-INF/mods.toml", toml.as_bytes()),
    ]);
    let on_fabric = parse(bytes.clone(), LoaderType::Fabric).unwrap();
    assert_eq!(on_fabric.requirements[0].id, "fabricloader");
    let on_forge = parse(bytes.clone(), LoaderType::Forge).unwrap();
    assert_eq!(on_forge.requirements[0].id, "javafml");
    // NeoForge before 20.5 still read mods.toml.
    assert!(parse(bytes, LoaderType::NeoForge).is_some());
}

#[test]
fn refuses_what_the_loader_would_refuse() {
    let fabric = loader(LoaderType::Fabric, "0.15.11");
    let modernfix = json!({ "schemaVersion": 1, "id": "modernfix", "version": "5.25.2+mc1.20.1", "name": "ModernFix",
        "depends": { "minecraft": ">=1.16.2", "fabricloader": ">=0.16.10" } });
    let metadata = fabric_mod(&modernfix);
    let unfit = check(
        &fabric,
        "1.20.1",
        &[new_jar("modrinth:mf", "ModernFix", &metadata)],
        &[],
    )
    .unwrap_err();
    assert_eq!(unfit.file_key, "modrinth:mf");
    assert_eq!(
        unfit.reason,
        "Для «ModernFix» нужен Fabric Loader ≥0.16.10, в сборке 0.15.11."
    );
    assert!(
        check(
            &loader(LoaderType::Fabric, "0.16.14"),
            "1.20.1",
            &[new_jar("modrinth:mf", "ModernFix", &metadata)],
            &[]
        )
        .is_ok()
    );

    let vulkan = fabric_mod(&vulkanmod_json());
    let unfit = check(
        &loader(LoaderType::Fabric, "0.18.1"),
        "1.21.4",
        &[new_jar("modrinth:vk", "VulkanMod", &vulkan)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «VulkanMod» нужен Minecraft 1.21 или 1.21.1, в сборке 1.21.4."
    );
}

#[test]
fn checks_versions_of_mods_already_in_the_instance() {
    let fabric = loader(LoaderType::Fabric, "0.17.2");
    let sodium = installed("sodium.jar", fabric_mod(&sodium_json("0.8.14")));
    let voxy = fabric_mod(&voxy_json());
    let unfit = check(
        &fabric,
        "1.21.11",
        &[new_jar("modrinth:voxy", "Voxy", &voxy)],
        std::slice::from_ref(&sodium),
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Voxy» нужен «Sodium» =0.8.4 или =0.8.6 или =0.8.7 или =0.8.11 или =0.8.12, в сборке 0.8.14+mc1.21.11."
    );
    // The matching Sodium planned together with Voxy satisfies it.
    let pinned = fabric_mod(&sodium_json("0.8.12"));
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[
                new_jar("modrinth:voxy", "Voxy", &voxy),
                new_jar("modrinth:sodium", "Sodium", &pinned)
            ],
            &[]
        )
        .is_ok()
    );
    // A switched-off file does not load, so it neither satisfies nor conflicts.
    let disabled = InstalledJar {
        enabled: false,
        ..sodium
    };
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[new_jar("modrinth:voxy", "Voxy", &voxy)],
            &[disabled]
        )
        .is_ok()
    );
}

#[test]
fn a_planned_dependency_newer_than_wanted_is_named_for_replacement() {
    let fabric = loader(LoaderType::Fabric, "0.17.2");
    let voxy = fabric_mod(&voxy_json());
    let sodium = fabric_mod(&sodium_json("0.8.14"));
    let unfit = check(
        &fabric,
        "1.21.11",
        &[
            new_jar("modrinth:voxy", "Voxy", &voxy),
            new_jar("modrinth:sodium", "Sodium", &sodium),
        ],
        &[],
    )
    .unwrap_err();
    assert_eq!(unfit.file_key, "modrinth:voxy");
    assert_eq!(unfit.too_new.as_deref(), Some("modrinth:sodium"));
    // Sodium is only planned, not in the instance yet.
    assert_eq!(
        unfit.reason,
        "Для «Voxy» нужен «Sodium» =0.8.4 или =0.8.6 или =0.8.7 или =0.8.11 или =0.8.12, а ставится 0.8.14+mc1.21.11."
    );
    // A dependency older than wanted gains nothing from older builds of it.
    let addon = fabric_mod(
        &json!({ "schemaVersion": 1, "id": "addon", "version": "2.0", "name": "Addon",
        "depends": { "sodium": ">=0.8.14" } }),
    );
    let old = fabric_mod(&sodium_json("0.8.12"));
    let unfit = check(
        &fabric,
        "1.21.11",
        &[
            new_jar("modrinth:addon", "Addon", &addon),
            new_jar("modrinth:sodium", "Sodium", &old),
        ],
        &[],
    )
    .unwrap_err();
    assert_eq!(unfit.file_key, "modrinth:addon");
    assert_eq!(unfit.too_new, None);
    // A copy already in the instance is not a planned file to swap.
    let unfit = check(
        &fabric,
        "1.21.11",
        &[new_jar("modrinth:voxy", "Voxy", &voxy)],
        &[installed("sodium.jar", sodium)],
    )
    .unwrap_err();
    assert_eq!(unfit.too_new, None);
}

#[test]
fn breaks_count_in_both_directions() {
    let fabric = loader(LoaderType::Fabric, "0.18.1");
    let fast = fabric_mod(&immediatelyfast_json());
    let vulkan = fabric_mod(&vulkanmod_json());
    let unfit = check(
        &fabric,
        "1.21.1",
        &[new_jar("modrinth:if", "ImmediatelyFast", &fast)],
        &[installed("vulkanmod.jar", vulkan.clone())],
    )
    .unwrap_err();
    assert_eq!(unfit.reason, "«ImmediatelyFast» несовместим с «VulkanMod».");
    // An installed mod that breaks the new one blames the new file.
    let unfit = check(
        &fabric,
        "1.21.1",
        &[new_jar("modrinth:vk", "VulkanMod", &vulkan)],
        &[installed("fast.jar", fast)],
    )
    .unwrap_err();
    assert_eq!(unfit.file_key, "modrinth:vk");
    // Versioned breaks only hit matching versions.
    let api = |version: &str| {
        fabric_mod(
            &json!({ "schemaVersion": 1, "id": "fabric-api", "version": version, "name": "Fabric API" }),
        )
    };
    let sodium = fabric_mod(&sodium_json("0.8.14"));
    let unfit = check(
        &fabric,
        "1.21.11",
        &[new_jar("modrinth:sodium", "Sodium", &sodium)],
        &[installed("api.jar", api("0.139.2+1.21.11"))],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "«Sodium» несовместим с «Fabric API» <0.140.0, в сборке 0.139.2+1.21.11."
    );
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[new_jar("modrinth:sodium", "Sodium", &sodium)],
            &[installed("api.jar", api("0.141.0+1.21.11"))]
        )
        .is_ok()
    );
}

#[test]
fn uncertain_cases_are_let_through() {
    let fabric = loader(LoaderType::Fabric, "0.17.2");
    // A dependency missing altogether may come from a nested JAR or the loader itself.
    let voxy = fabric_mod(&voxy_json());
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[new_jar("modrinth:voxy", "Voxy", &voxy)],
            &[]
        )
        .is_ok()
    );
    // Snapshot names are rewritten by the loader, so the game version is not judged.
    assert!(
        check(
            &fabric,
            "25w45a",
            &[new_jar("modrinth:voxy", "Voxy", &voxy)],
            &[]
        )
        .is_ok()
    );
    // A copy nested in another mod may lose to one the loader picks elsewhere.
    let mut holder = fabric_mod(&json!({ "schemaVersion": 1, "id": "holder", "version": "1.0" }));
    holder.bundled.push(ModInfo {
        id: "sodium".into(),
        name: Some("Sodium".into()),
        version: Some("0.8.14".into()),
    });
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[new_jar("modrinth:voxy", "Voxy", &voxy)],
            &[installed("holder.jar", holder)]
        )
        .is_ok()
    );
    // Java and MixinExtras come with the runtime and the loader; their versions are not known.
    let modern = fabric_mod(&json!({ "schemaVersion": 1, "id": "async", "version": "1",
        "depends": { "java": ">=99", "mixinextras": ">=9.0.0" } }));
    assert!(
        check(
            &fabric,
            "1.20.1",
            &[new_jar("modrinth:a", "Async", &modern)],
            &[]
        )
        .is_ok()
    );
    // Problems older than this installation are not its to solve.
    let sodium = installed("sodium.jar", fabric_mod(&sodium_json("0.8.14")));
    let old_voxy = installed("voxy.jar", voxy.clone());
    let lithium = fabric_mod(&json!({ "schemaVersion": 1, "id": "lithium", "version": "0.20.0" }));
    assert!(
        check(
            &fabric,
            "1.21.11",
            &[new_jar("modrinth:lithium", "Lithium", &lithium)],
            &[sodium, old_voxy]
        )
        .is_ok()
    );
}

#[test]
fn quilt_is_checked_against_its_own_loader_and_known_fabric_level() {
    let extra = fabric_mod(&sodium_extra_json());
    let unfit = check(
        &loader(LoaderType::Quilt, "0.30.1"),
        "1.21.1",
        &[new_jar("modrinth:extra", "Sodium Extra", &extra)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Sodium Extra» нужен Fabric Loader ≥0.20.1, в сборке 0.19.3 (Quilt Loader 0.30.1)."
    );
    // Every stable release is known, older ones too.
    let unfit = check(
        &loader(LoaderType::Quilt, "0.29.2"),
        "1.21.1",
        &[new_jar("modrinth:extra", "Sodium Extra", &extra)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Sodium Extra» нужен Fabric Loader ≥0.20.1, в сборке 0.17.2 (Quilt Loader 0.29.2)."
    );
    // Newer Quilt releases do not always stand in for newer Fabric Loader releases.
    let sodium = fabric_mod(&sodium_json("0.8.14"));
    for (quilt, fits) in [("0.26.2", true), ("0.26.3", false), ("0.28.0", true)] {
        let result = check(
            &loader(LoaderType::Quilt, quilt),
            "1.21.11",
            &[new_jar("modrinth:sodium", "Sodium", &sodium)],
            &[],
        );
        assert_eq!(result.is_ok(), fits, "{quilt}");
    }
    // Prereleases and releases newer than the table are not mapped, so they are left alone.
    assert!(
        check(
            &loader(LoaderType::Quilt, "0.31.0-beta.5"),
            "1.21.1",
            &[new_jar("modrinth:extra", "Sodium Extra", &extra)],
            &[]
        )
        .is_ok()
    );
    let quilt = json!({ "schema_version": 1, "quilt_loader": { "id": "qmod", "version": "1.0.0",
        "depends": [{ "id": "quilt_loader", "versions": ">=0.31.0" }] } });
    let quilt = parse(
        jar(&[("quilt.mod.json", quilt.to_string().as_bytes())]),
        LoaderType::Quilt,
    )
    .unwrap();
    let unfit = check(
        &loader(LoaderType::Quilt, "0.30.1"),
        "1.21.1",
        &[new_jar("modrinth:q", "QMod", &quilt)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «QMod» нужен Quilt Loader ≥0.31.0, в сборке 0.30.1."
    );
}

#[test]
fn neoforge_and_forge_ranges_are_checked() {
    let ferritecore = parse(
        jar(&[("META-INF/neoforge.mods.toml", FERRITECORE_TOML.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap();
    let unfit = check(
        &loader(LoaderType::NeoForge, "21.1.200"),
        "1.21.1",
        &[new_jar("modrinth:fc", "FerriteCore", &ferritecore)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «FerriteCore» нужен NeoForge ≥21.1.218, в сборке 21.1.200."
    );
    assert!(
        check(
            &loader(LoaderType::NeoForge, "21.1.219"),
            "1.21.1",
            &[new_jar("modrinth:fc", "FerriteCore", &ferritecore)],
            &[]
        )
        .is_ok()
    );
    let embeddium = parse(
        jar(&[("META-INF/neoforge.mods.toml", EMBEDDIUM_TOML.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap();
    let sodium = jar(&[(
        "META-INF/neoforge.mods.toml",
        b"modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\n[[mods]]\nmodId=\"sodium\"\nversion=\"0.6.13+mc1.21.1\"\ndisplayName=\"Sodium\"\n",
    )]);
    let unfit = check(
        &loader(LoaderType::NeoForge, "21.1.219"),
        "1.21.1",
        &[new_jar("modrinth:emb", "Embeddium", &embeddium)],
        &[installed(
            "sodium.jar",
            parse(sodium, LoaderType::NeoForge).unwrap(),
        )],
    )
    .unwrap_err();
    assert_eq!(unfit.reason, "«Embeddium» несовместим с «Sodium».");

    let forge = parse(
        jar(&[("META-INF/mods.toml", FORGE_TOML.as_bytes())]),
        LoaderType::Forge,
    )
    .unwrap();
    let unfit = check(
        &loader(LoaderType::Forge, "45.2.0"),
        "1.20.1",
        &[new_jar("curseforge:1", "FerriteCore", &forge)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «FerriteCore» нужен Forge ≥46.0.1, в сборке 45.2.0."
    );
    let unfit = check(
        &loader(LoaderType::Forge, "46.0.14"),
        "1.20.1",
        &[new_jar("curseforge:1", "FerriteCore", &forge)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «FerriteCore» нужен Forge ≥47, в сборке 46.0.14."
    );
    assert!(
        check(
            &loader(LoaderType::Forge, "47.3.0"),
            "1.20.1",
            &[new_jar("curseforge:1", "FerriteCore", &forge)],
            &[]
        )
        .is_ok()
    );
}

/// A `NeoForge` mod with one dependency of the given kind.
fn neoforge_mod(id: &str, dependency: &str, kind: &str, range: &str) -> JarMetadata {
    let toml = format!(
        "modLoader=\"javafml\"\nloaderVersion=\"[1,)\"\n[[mods]]\nmodId=\"{id}\"\nversion=\"1.0\"\ndisplayName=\"{id}\"\n[[dependencies.{id}]]\nmodId=\"{dependency}\"\ntype=\"{kind}\"\nversionRange=\"{range}\"\n"
    );
    parse(
        jar(&[("META-INF/neoforge.mods.toml", toml.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap()
}

#[test]
fn neoforge_also_accepts_the_versions_it_declares_compatible() {
    let jei = parse(
        jar(&[("META-INF/neoforge.mods.toml", JEI_NEOFORGE_TOML.as_bytes())]),
        LoaderType::NeoForge,
    )
    .unwrap();
    let neoforge = loader(LoaderType::NeoForge, "21.1.265");
    // NeoForge on 1.21.1 also counts the game as 1.21, so JEI's "[1.21, 1.21.1)" loads.
    assert!(
        check(
            &neoforge,
            "1.21.1",
            &[new_jar("modrinth:jei", "JEI", &jei)],
            &[]
        )
        .is_ok()
    );
    // NeoForge's own range is still its real version's to meet.
    let unfit = check(
        &loader(LoaderType::NeoForge, "21.1.200"),
        "1.21.1",
        &[new_jar("modrinth:jei", "JEI", &jei)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «JEI» нужен NeoForge ≥21.1.238, в сборке 21.1.200."
    );
    // Other releases get no such allowance.
    let unfit = check(
        &loader(LoaderType::NeoForge, "21.4.150"),
        "1.21.4",
        &[new_jar("modrinth:jei", "JEI", &jei)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «JEI» нужен Minecraft ≥1.21 <1.21.1, в сборке 1.21.4."
    );
    // NeoForge on 1.21.1 also counts itself as 21.0.166.
    let ballast = neoforge_mod("ballast", "neoforge", "required", "[21.0.0-beta,21.1.227)");
    assert!(
        check(
            &neoforge,
            "1.21.1",
            &[new_jar("m:b", "Ballast", &ballast)],
            &[]
        )
        .is_ok()
    );
    // A range missing both versions is refused, naming the real one.
    let old = neoforge_mod("old", "minecraft", "required", "[1.20.6,1.21)");
    let unfit = check(&neoforge, "1.21.1", &[new_jar("m:o", "Old", &old)], &[]).unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Old» нужен Minecraft ≥1.20.6 <1.21, в сборке 1.21.1."
    );
    // The allowance never turns away a mod that breaks only the real version.
    let rival = neoforge_mod("rival", "neoforge", "incompatible", "[21.1.0,)");
    let unfit = check(&neoforge, "1.21.1", &[new_jar("m:r", "Rival", &rival)], &[]).unwrap_err();
    assert_eq!(
        unfit.reason,
        "«Rival» несовместим с NeoForge ≥21.1.0, в сборке 21.1.265."
    );
    let seventh = neoforge_mod("seventh", "minecraft", "required", "[1.21.7]");
    assert!(
        check(
            &loader(LoaderType::NeoForge, "21.8.47"),
            "1.21.8",
            &[new_jar("m:s", "Seventh", &seventh)],
            &[]
        )
        .is_ok()
    );
}

#[test]
fn forge_also_accepts_the_versions_it_declares_compatible() {
    // Forge on 1.21.1 counts the game as 1.21 and itself as 51.0.33 too.
    let jei = parse(
        jar(&[("META-INF/mods.toml", JEI_FORGE_TOML.as_bytes())]),
        LoaderType::Forge,
    )
    .unwrap();
    let forge = loader(LoaderType::Forge, "52.1.0");
    assert!(
        check(
            &forge,
            "1.21.1",
            &[new_jar("curseforge:jei", "JEI", &jei)],
            &[]
        )
        .is_ok()
    );
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[51,52)\"\n[[mods]]\nmodId=\"capped\"\nversion=\"1.0\"\n[[dependencies.capped]]\nmodId=\"forge\"\nmandatory=true\nversionRange=\"[51.0.20,52)\"\n";
    let capped = parse(
        jar(&[("META-INF/mods.toml", toml.as_bytes())]),
        LoaderType::Forge,
    )
    .unwrap();
    assert!(check(&forge, "1.21.1", &[new_jar("c:c", "Capped", &capped)], &[]).is_ok());
    let toml = "modLoader=\"javafml\"\nloaderVersion=\"[47,)\"\n[[mods]]\nmodId=\"capped\"\nversion=\"1.0\"\n[[dependencies.capped]]\nmodId=\"forge\"\nmandatory=true\nversionRange=\"[47.1.3,47.1.80)\"\n";
    let capped = parse(
        jar(&[("META-INF/mods.toml", toml.as_bytes())]),
        LoaderType::Forge,
    )
    .unwrap();
    assert!(
        check(
            &loader(LoaderType::Forge, "47.4.0"),
            "1.20.1",
            &[new_jar("c:c", "Capped", &capped)],
            &[]
        )
        .is_ok()
    );
    // Builds older than the stand-in predate it, and NeoForge for 1.20.1 forked before it.
    let unfit = check(
        &loader(LoaderType::Forge, "47.1.0"),
        "1.20.1",
        &[new_jar("c:c", "Capped", &capped)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Capped» нужен Forge ≥47.1.3 <47.1.80, в сборке 47.1.0."
    );
    let unfit = check(
        &loader(LoaderType::NeoForge, "47.1.106"),
        "1.20.1",
        &[new_jar("c:c", "Capped", &capped)],
        &[],
    )
    .unwrap_err();
    assert_eq!(
        unfit.reason,
        "Для «Capped» нужен NeoForge ≥47.1.3 <47.1.80, в сборке 47.1.106."
    );
}

#[test]
fn forge_1_16_5_also_accepts_mods_built_for_1_16_3_and_1_16_4() {
    // Requirements of EnchantmentDescriptions-1.16.5-7.1.20 and Tom's Simple Storage for 1.16.5.
    let forge = loader(LoaderType::Forge, "36.2.42");
    for minecraft in ["[1.16.4]", "[1.16.3]", "[1.16.3, 1.16.4]"] {
        let toml = format!(
            "modLoader=\"javafml\"\nloaderVersion=\"[35,]\"\n[[mods]]\nmodId=\"older\"\nversion=\"7.1.20\"\n[[dependencies.older]]\nmodId=\"forge\"\nmandatory=true\nversionRange=\"[35,]\"\n[[dependencies.older]]\nmodId=\"minecraft\"\nmandatory=true\nversionRange=\"{minecraft}\"\n"
        );
        let older = parse(
            jar(&[("META-INF/mods.toml", toml.as_bytes())]),
            LoaderType::Forge,
        )
        .unwrap();
        let new = [new_jar("c:o", "Older", &older)];
        assert!(check(&forge, "1.16.5", &new, &[]).is_ok(), "{minecraft}");
        // 1.16.2 is not on Forge's list.
        assert!(check(&forge, "1.16.2", &new, &[]).is_err(), "{minecraft}");
    }
}

#[test]
fn scans_enabled_disabled_and_untracked_jars() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(
        temp.path().join("sodium.jar"),
        fabric_jar(&sodium_json("0.8.14")),
    )
    .unwrap();
    std::fs::write(
        temp.path().join("voxy.jar.disabled"),
        fabric_jar(&voxy_json()),
    )
    .unwrap();
    std::fs::write(temp.path().join("notes.txt"), b"x").unwrap();
    std::fs::write(temp.path().join("broken.jar"), b"jar").unwrap();
    std::fs::write(temp.path().join("half.jar.part"), b"x").unwrap();
    let cache = JarMetadataCache::default();
    let mut jars = scan_mods(temp.path(), LoaderType::Fabric, &cache).unwrap();
    jars.sort_by(|left, right| left.filename.cmp(&right.filename));
    let found = jars
        .iter()
        .map(|jar| {
            (
                jar.filename.as_str(),
                jar.enabled,
                jar.metadata.mods[0].id.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        [("sodium.jar", true, "sodium"), ("voxy.jar", false, "voxy")]
    );
    // A changed file is read again.
    std::fs::write(
        temp.path().join("sodium.jar"),
        fabric_jar(&immediatelyfast_json()),
    )
    .unwrap();
    let jars = scan_mods(temp.path(), LoaderType::Fabric, &cache).unwrap();
    assert!(
        jars.iter()
            .any(|jar| jar.filename == "sodium.jar" && jar.metadata.mods[0].id == "immediatelyfast")
    );
    assert!(
        scan_mods(&temp.path().join("missing"), LoaderType::Fabric, &cache)
            .unwrap()
            .is_empty()
    );
}

// The installer with real JAR bytes per downloaded file name.

fn incompatible(error: DomainError) -> String {
    match error {
        DomainError::Incompatible(reason) => reason,
        other => panic!("expected Incompatible, got {other:?}"),
    }
}

fn conflict(error: DomainError) -> String {
    match error {
        DomainError::Conflict(reason) => reason,
        other => panic!("expected Conflict, got {other:?}"),
    }
}

struct JarDownloads(HashMap<String, Vec<u8>>);

#[async_trait]
impl DownloadManager for JarDownloads {
    async fn download(&self, request: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
        let name = request
            .destination
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let bytes = self
            .0
            .get(&name)
            .cloned()
            .unwrap_or_else(|| b"jar".to_vec());
        tokio::fs::create_dir_all(request.destination.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&request.destination, bytes).await.unwrap();
        Ok(request.destination.clone())
    }
}

struct NoLoaders;

impl LoaderRegistry for NoLoaders {
    fn provider(&self, _: LoaderType) -> Result<Arc<dyn LoaderProvider>> {
        Err(DomainError::Incompatible("not used by mod installs".into()))
    }
}

async fn fixture(
    jars: &[(&str, Vec<u8>)],
    loader_version: &str,
) -> (
    tempfile::TempDir,
    Arc<SqliteStore>,
    CurseForgeInstaller,
    InstanceManifest,
) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("instances");
    let scratch = temp.path().join("temp");
    tokio::fs::create_dir_all(&scratch).await.unwrap();
    let store = Arc::new(
        SqliteStore::open(temp.path().join("state.db"), root.clone())
            .await
            .unwrap(),
    );
    let downloads = jars
        .iter()
        .map(|(name, bytes)| ((*name).to_owned(), bytes.clone()))
        .collect();
    let installer = CurseForgeInstaller::new(
        store.clone(),
        Arc::new(JarDownloads(downloads)),
        Arc::new(SafeZipExtractor),
        Arc::new(NoLoaders),
        root,
        scratch,
    );
    let now = Utc::now();
    let instance = InstanceManifest {
        manifest_version: 1,
        id: Uuid::new_v4(),
        display_name: "Test".into(),
        directory_name: "Test".into(),
        created_at: now,
        updated_at: now,
        minecraft_version: "1.21.1".into(),
        loader: loader(LoaderType::Fabric, loader_version),
        origin: InstanceOrigin::Local,
        icon: None,
        state: InstanceState::Ready,
        managed_mods: vec![],
        changes: InstanceChangeSet::default(),
        overrides: InstanceOverrides::default(),
    };
    store.create_atomic(&instance).await.unwrap();
    (temp, store, installer, instance)
}

fn mr_project(id: &str, slug: &str, title: &str) -> Vec<(String, serde_json::Value)> {
    let project = json!({ "id": id, "slug": slug, "title": title, "description": "", "downloads": 1, "project_type": "mod" });
    vec![
        (format!("/mr/project/{slug}"), project.clone()),
        (format!("/mr/project/{id}"), project),
    ]
}

/// A Modrinth version of `project` with one file; dependencies are required project ids.
fn mr_version(project: &str, id: &str, file: &str, dependencies: &[&str]) -> serde_json::Value {
    json!({ "id": id, "project_id": project, "name": file, "version_type": "release",
        "game_versions": ["1.21.1"], "loaders": ["fabric"],
        "files": [{ "url": format!("https://cdn.modrinth.com/data/{project}/{file}"), "filename": file, "primary": true, "size": 3, "hashes": {} }],
        "dependencies": dependencies.iter().map(|dependency| json!({ "project_id": dependency, "dependency_type": "required" })).collect::<Vec<_>>() })
}

fn simple_mod(id: &str, version: &str, depends: &serde_json::Value) -> Vec<u8> {
    fabric_jar(
        &json!({ "schemaVersion": 1, "id": id, "version": version, "name": id, "depends": depends }),
    )
}

#[tokio::test]
async fn falls_back_to_an_older_file_the_loader_accepts() {
    let jars = [
        (
            "extra-new.jar",
            simple_mod("extra", "2.0.0", &json!({ "fabricloader": ">=0.20.1" })),
        ),
        (
            "extra-mid.jar",
            simple_mod("extra", "1.5.0", &json!({ "fabricloader": ">=0.18.0" })),
        ),
        (
            "extra-old.jar",
            simple_mod("extra", "1.0.0", &json!({ "fabricloader": ">=0.15.0" })),
        ),
    ];
    let (temp, store, installer, instance) = fixture(&jars, "0.16.14").await;
    let mut routes = mr_project("ExtraId", "extra", "Extra")
        .into_iter()
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/ExtraId/version".into(),
        json!([
            mr_version("ExtraId", "v3", "extra-new.jar", &[]),
            mr_version("ExtraId", "v2", "extra-mid.jar", &[]),
            mr_version("ExtraId", "v1", "extra-old.jar", &[])
        ]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "extra",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 1);
    assert_eq!(
        result.managed_mods[0].modrinth_version_id.as_deref(),
        Some("v1")
    );
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), result);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("extra-old.jar").exists());
    assert!(!mods.join("extra-new.jar").exists());
    assert_eq!(
        std::fs::read_dir(temp.path().join("temp")).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn names_the_requirement_when_no_file_fits() {
    let jars = [
        (
            "extra-new.jar",
            simple_mod("extra", "2.0.0", &json!({ "fabricloader": ">=0.20.1" })),
        ),
        (
            "extra-old.jar",
            simple_mod("extra", "1.0.0", &json!({ "fabricloader": ">=0.18.0" })),
        ),
    ];
    let (temp, store, installer, instance) = fixture(&jars, "0.16.14").await;
    let mut routes = mr_project("ExtraId", "extra", "Extra")
        .into_iter()
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/ExtraId/version".into(),
        json!([
            mr_version("ExtraId", "v2", "extra-new.jar", &[]),
            mr_version("ExtraId", "v1", "extra-old.jar", &[])
        ]),
    );
    routes.insert(
        "/mr/version/v2".into(),
        mr_version("ExtraId", "v2", "extra-new.jar", &[]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    // A file the player picked is not swapped for an older one.
    for (project, file) in [("extra", None), ("ExtraId", Some("v2"))] {
        let error = installer
            .install_mod(
                &sources,
                instance.id,
                "modrinth",
                project,
                file,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(
            incompatible(error),
            "Для «Extra» нужен Fabric Loader ≥0.20.1, в сборке 0.16.14."
        );
    }
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
    assert!(
        !temp
            .path()
            .join("instances/Test/minecraft/mods/extra-old.jar")
            .exists()
    );
}

#[tokio::test]
async fn dependency_falls_back_to_an_older_file_too() {
    let jars = [
        (
            "culling.jar",
            simple_mod("moreculling", "1.0.10", &json!({})),
        ),
        (
            "cloth-new.jar",
            simple_mod(
                "cloth-config",
                "16.0.0",
                &json!({ "fabricloader": ">=0.18.0" }),
            ),
        ),
        (
            "cloth-old.jar",
            simple_mod(
                "cloth-config",
                "15.0.140",
                &json!({ "fabricloader": ">=0.14.0" }),
            ),
        ),
    ];
    let (temp, _store, installer, instance) = fixture(&jars, "0.16.14").await;
    let mut routes = mr_project("CullId", "moreculling", "More Culling")
        .into_iter()
        .chain(mr_project("ClothId", "cloth-config", "Cloth Config API"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/CullId/version".into(),
        json!([mr_version("CullId", "cv", "culling.jar", &["ClothId"])]),
    );
    routes.insert(
        "/mr/project/ClothId/version".into(),
        json!([
            mr_version("ClothId", "new", "cloth-new.jar", &[]),
            mr_version("ClothId", "old", "cloth-old.jar", &[])
        ]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "moreculling",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let cloth = result
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("ClothId"))
        .unwrap();
    assert_eq!(cloth.modrinth_version_id.as_deref(), Some("old"));
    let culling = result
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("CullId"))
        .unwrap();
    assert_eq!(culling.required_dependencies, [cloth.id]);
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("cloth-old.jar").exists());
    assert!(!mods.join("cloth-new.jar").exists());
}

/// Voxy pinned to Sodium 0.8.11 and 0.8.12, and the given Sodium builds, newest first.
fn voxy_and_sodium(sodium: &[&str], pinned: Option<&str>) -> HashMap<String, serde_json::Value> {
    let mut routes = mr_project("VoxyId", "voxy", "Voxy")
        .into_iter()
        .chain(mr_project("AANobbMI", "sodium", "Sodium"))
        .collect::<HashMap<_, _>>();
    let mut voxy = mr_version("VoxyId", "voxy-v", "voxy.jar", &["AANobbMI"]);
    if let Some(version) = pinned {
        voxy["dependencies"][0]["version_id"] = json!(version);
    }
    routes.insert("/mr/project/VoxyId/version".into(), json!([voxy]));
    let versions = sodium
        .iter()
        .map(|patch| {
            mr_version(
                "AANobbMI",
                &format!("s{patch}"),
                &format!("sodium-{patch}.jar"),
                &[],
            )
        })
        .collect::<Vec<_>>();
    for version in &versions {
        routes.insert(
            format!("/mr/version/{}", version["id"].as_str().unwrap()),
            version.clone(),
        );
    }
    routes.insert("/mr/project/AANobbMI/version".into(), json!(versions));
    routes
}

fn voxy_jars(sodium: &[&str]) -> Vec<(String, Vec<u8>)> {
    let voxy = simple_mod(
        "voxy",
        "0.2.16",
        &json!({ "sodium": ["=0.8.11", "=0.8.12"] }),
    );
    sodium
        .iter()
        .map(|patch| {
            (
                format!("sodium-{patch}.jar"),
                simple_mod("sodium", &format!("0.8.{patch}"), &json!({})),
            )
        })
        .chain([("voxy.jar".to_owned(), voxy)])
        .collect()
}

async fn install_voxy(sodium: &[&str], pinned: Option<&str>) -> Result<InstanceManifest> {
    let jars = voxy_jars(sodium);
    let jars = jars
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.clone()))
        .collect::<Vec<_>>();
    let (_temp, _store, installer, instance) = fixture(&jars, "0.16.14").await;
    let (_api, _provider, sources) = mock_sources(voxy_and_sodium(sodium, pinned));
    installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "voxy",
            None,
            CancellationToken::new(),
        )
        .await
}

fn sodium_version(instance: &InstanceManifest) -> Option<&str> {
    instance
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("AANobbMI"))
        .and_then(|item| item.modrinth_version_id.as_deref())
}

#[tokio::test]
async fn dependency_newer_than_the_mod_accepts_gives_way_to_an_older_build() {
    // Voxy stays; Sodium goes back until a build Voxy names.
    let result = install_voxy(&["14", "13", "12"], None).await.unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(sodium_version(&result), Some("s12"));
    // Within the few tries no fitting build turns up, and the first refusal is named.
    let error = install_voxy(&["16", "15", "14", "13", "12"], None)
        .await
        .unwrap_err();
    assert_eq!(
        incompatible(error),
        "Для «Voxy» нужен «sodium» =0.8.11 или =0.8.12, а ставится 0.8.16."
    );
    // The build Modrinth links for Voxy is taken first.
    let result = install_voxy(&["16", "15", "14", "13", "12"], Some("s12"))
        .await
        .unwrap();
    assert_eq!(sodium_version(&result), Some("s12"));
    // A linked build that does not exist leaves the newest one to try.
    let result = install_voxy(&["13", "12"], Some("gone")).await.unwrap();
    assert_eq!(sodium_version(&result), Some("s12"));
}

#[tokio::test]
async fn dependency_older_than_the_mod_needs_takes_an_older_mod_instead() {
    let jars = [
        (
            "root-new.jar",
            simple_mod("root", "2.0.0", &json!({ "lib": ">=2.0.0" })),
        ),
        (
            "root-old.jar",
            simple_mod("root", "1.0.0", &json!({ "lib": ">=1.0.0" })),
        ),
        ("lib.jar", simple_mod("lib", "1.9.0", &json!({}))),
    ];
    let (_temp, _store, installer, instance) = fixture(&jars, "0.16.14").await;
    let mut routes = mr_project("RootId", "root", "Root")
        .into_iter()
        .chain(mr_project("LibId", "lib", "Lib"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/RootId/version".into(),
        json!([
            mr_version("RootId", "root-v2", "root-new.jar", &["LibId"]),
            mr_version("RootId", "root-v1", "root-old.jar", &["LibId"])
        ]),
    );
    routes.insert(
        "/mr/project/LibId/version".into(),
        json!([mr_version("LibId", "lib-v", "lib.jar", &[])]),
    );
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
    let mut versions = version_ids(&result);
    versions.sort_unstable();
    assert_eq!(versions, ["lib-v", "root-v1"]);
}

#[tokio::test]
async fn dependency_already_in_the_folder_is_reused_by_mod_id() {
    let cloth = simple_mod("cloth-config", "15.0.140", &json!({}));
    let culling = simple_mod(
        "moreculling",
        "1.0.10",
        &json!({ "cloth-config": ">=15.0.0" }),
    );
    let jars = [
        ("cloth-config-mr.jar", cloth.clone()),
        ("moreculling.jar", culling),
    ];
    let (temp, store, installer, mut instance) = fixture(&jars, "0.16.14").await;
    // Cloth Config came from CurseForge under a title the other site does not use.
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("cloth-config-15.0.140-fabric.jar"), &cloth).unwrap();
    let cloth_id = Uuid::new_v4();
    instance.managed_mods.push(InstalledMod {
        id: cloth_id,
        project_id: Some(348_521),
        file_id: Some(1),
        display_name: "cloth-config-15.0.140-fabric.jar".into(),
        filename: "cloth-config-15.0.140-fabric.jar".into(),
        version: None,
        source: ModSource::CurseForge,
        required_dependencies: vec![],
        manually_installed: true,
        enabled: true,
        sha256: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        project_name: Some("Cloth API Config Port".into()),
    });
    store.save_manifest(&instance).await.unwrap();
    let mut routes = mr_project("CullId", "moreculling", "More Culling")
        .into_iter()
        .chain(mr_project("ClothId", "cloth-config", "Cloth Config API"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/CullId/version".into(),
        json!([mr_version("CullId", "cv", "moreculling.jar", &["ClothId"])]),
    );
    routes.insert(
        "/mr/project/ClothId/version".into(),
        json!([mr_version("ClothId", "clv", "cloth-config-mr.jar", &[])]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "moreculling",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    let culling = result
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("CullId"))
        .unwrap();
    assert_eq!(culling.required_dependencies, [cloth_id]);
    assert!(!mods.join("cloth-config-mr.jar").exists());
    assert!(mods.join("moreculling.jar").exists());
}

#[tokio::test]
async fn hand_placed_copy_counts_as_installed() {
    let sodium_jar = fabric_jar(&sodium_json("0.8.14"));
    let (temp, store, installer, instance) =
        fixture(&[("sodium-mr.jar", sodium_jar.clone())], "0.16.14").await;
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("sodium-by-hand.jar"), &sodium_jar).unwrap();
    let mut routes = mr_project("AANobbMI", "sodium", "Sodium")
        .into_iter()
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/AANobbMI/version".into(),
        json!([mr_version("AANobbMI", "sv", "sodium-mr.jar", &[])]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let unchanged = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "sodium",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(unchanged, instance);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
    assert!(!mods.join("sodium-mr.jar").exists());
}

#[tokio::test]
async fn switched_off_dependency_must_be_enabled_first() {
    let cloth = simple_mod("cloth-config", "15.0.140", &json!({}));
    let jars = [
        ("cloth-config-mr.jar", cloth.clone()),
        (
            "moreculling.jar",
            simple_mod("moreculling", "1.0.10", &json!({})),
        ),
    ];
    let (temp, store, installer, instance) = fixture(&jars, "0.16.14").await;
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(mods.join("cloth.jar.disabled"), &cloth).unwrap();
    let mut routes = mr_project("CullId", "moreculling", "More Culling")
        .into_iter()
        .chain(mr_project("ClothId", "cloth-config", "Cloth Config API"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/CullId/version".into(),
        json!([mr_version("CullId", "cv", "moreculling.jar", &["ClothId"])]),
    );
    routes.insert(
        "/mr/project/ClothId/version".into(),
        json!([mr_version("ClothId", "clv", "cloth-config-mr.jar", &[])]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let error = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "moreculling",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(
        conflict(error),
        "Сначала включите «cloth.jar»: без этого мод не запустится."
    );
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
}

#[tokio::test]
async fn switched_off_spare_copy_does_not_hide_the_enabled_one() {
    let jars = [
        (
            "cloth-config-mr.jar",
            simple_mod("cloth-config", "15.0.140", &json!({})),
        ),
        (
            "moreculling.jar",
            simple_mod("moreculling", "1.0.10", &json!({})),
        ),
    ];
    let (temp, store, installer, mut instance) = fixture(&jars, "0.16.14").await;
    // The old copy kept in reserve comes first in the folder listing.
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&mods).unwrap();
    std::fs::write(
        mods.join("cloth-config-15.0.127-fabric.jar.disabled"),
        simple_mod("cloth-config", "15.0.127", &json!({})),
    )
    .unwrap();
    std::fs::write(
        mods.join("cloth-config-15.0.140-fabric.jar"),
        simple_mod("cloth-config", "15.0.140", &json!({})),
    )
    .unwrap();
    let cloth_id = Uuid::new_v4();
    instance.managed_mods.push(InstalledMod {
        id: cloth_id,
        project_id: Some(348_521),
        file_id: Some(1),
        display_name: "cloth-config-15.0.140-fabric.jar".into(),
        filename: "cloth-config-15.0.140-fabric.jar".into(),
        version: None,
        source: ModSource::CurseForge,
        required_dependencies: vec![],
        manually_installed: true,
        enabled: true,
        sha256: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        project_name: Some("Cloth API Config Port".into()),
    });
    store.save_manifest(&instance).await.unwrap();
    let mut routes = mr_project("CullId", "moreculling", "More Culling")
        .into_iter()
        .chain(mr_project("ClothId", "cloth-config", "Cloth Config API"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/CullId/version".into(),
        json!([mr_version("CullId", "cv", "moreculling.jar", &["ClothId"])]),
    );
    routes.insert(
        "/mr/project/ClothId/version".into(),
        json!([mr_version("ClothId", "clv", "cloth-config-mr.jar", &[])]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "moreculling",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let culling = result
        .managed_mods
        .iter()
        .find(|item| item.modrinth_project_id.as_deref() == Some("CullId"))
        .unwrap();
    assert_eq!(culling.required_dependencies, [cloth_id]);
    assert!(!mods.join("cloth-config-mr.jar").exists());
    assert!(mods.join("moreculling.jar").exists());
}

#[tokio::test]
async fn title_with_loader_list_is_the_same_project() {
    let (_temp, store, installer, mut instance) = fixture(&[], "0.16.14").await;
    let cloth_id = Uuid::new_v4();
    instance.managed_mods.push(InstalledMod {
        id: cloth_id,
        project_id: Some(348_521),
        file_id: Some(1),
        display_name: "Cloth Config".into(),
        filename: "cloth-config-15.0.140-fabric.jar".into(),
        version: None,
        source: ModSource::CurseForge,
        required_dependencies: vec![],
        manually_installed: true,
        enabled: true,
        sha256: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        project_name: Some("Cloth Config API (Fabric/Forge/NeoForge)".into()),
    });
    store.save_manifest(&instance).await.unwrap();
    let mut routes = mr_project("CullId", "moreculling", "More Culling")
        .into_iter()
        .chain(mr_project("ClothId", "cloth-config", "Cloth Config API"))
        .collect::<HashMap<_, _>>();
    routes.insert(
        "/mr/project/CullId/version".into(),
        json!([mr_version("CullId", "cv", "moreculling.jar", &["ClothId"])]),
    );
    let (_api, _provider, sources) = mock_sources(routes);
    let result = installer
        .install_mod(
            &sources,
            instance.id,
            "modrinth",
            "moreculling",
            None,
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(result.managed_mods.len(), 2);
    assert_eq!(result.managed_mods[1].required_dependencies, [cloth_id]);
    let unchanged = installer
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
    assert_eq!(unchanged, result);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), result);
}

// «Обновить все» with real JAR bytes: the old files are in place, the site offers newer ones.

fn mr_record(project: &str, title: &str, version: &str, file: &str) -> InstalledMod {
    InstalledMod {
        id: Uuid::new_v4(),
        project_id: None,
        file_id: None,
        display_name: file.into(),
        filename: file.into(),
        version: None,
        source: ModSource::Modrinth,
        required_dependencies: vec![],
        manually_installed: true,
        enabled: true,
        sha256: None,
        modrinth_project_id: Some(project.into()),
        modrinth_version_id: Some(version.into()),
        project_name: Some(title.into()),
    }
}

/// Puts the old files into the mods folder and records them in the instance.
async fn put_mods(
    temp: &tempfile::TempDir,
    store: &SqliteStore,
    instance: &mut InstanceManifest,
    mods: Vec<(InstalledMod, Vec<u8>)>,
) {
    let folder = temp.path().join("instances/Test/minecraft/mods");
    std::fs::create_dir_all(&folder).unwrap();
    for (record, bytes) in mods {
        std::fs::write(folder.join(&record.filename), bytes).unwrap();
        instance.managed_mods.push(record);
    }
    store.save_manifest(instance).await.unwrap();
}

/// The versions of a Modrinth project the update check sees, newest first.
fn mr_versions(project: &str, versions: &[(&str, &str, &[&str])]) -> (String, serde_json::Value) {
    (
        format!("/mr/project/{project}/version"),
        versions
            .iter()
            .map(|(id, file, dependencies)| mr_version(project, id, file, dependencies))
            .collect(),
    )
}

fn version_ids(instance: &InstanceManifest) -> Vec<&str> {
    instance
        .managed_mods
        .iter()
        .map(|item| item.modrinth_version_id.as_deref().unwrap())
        .collect()
}

#[tokio::test]
async fn update_needing_a_newer_loader_keeps_the_old_file() {
    let jars = [
        (
            "extra-2.jar",
            simple_mod("extra", "2.0.0", &json!({ "fabricloader": ">=0.20.1" })),
        ),
        (
            "lib-2.jar",
            simple_mod("lib", "2.0.0", &json!({ "fabricloader": ">=0.15.0" })),
        ),
    ];
    let (temp, store, installer, mut instance) = fixture(&jars, "0.16.14").await;
    put_mods(
        &temp,
        &store,
        &mut instance,
        vec![
            (
                mr_record("ExtraId", "Extra", "extra-v1", "extra-1.jar"),
                simple_mod("extra", "1.0.0", &json!({ "fabricloader": ">=0.15.0" })),
            ),
            (
                mr_record("LibId", "Lib", "lib-v1", "lib-1.jar"),
                simple_mod("lib", "1.0.0", &json!({})),
            ),
        ],
    )
    .await;
    let (_api, _provider, sources) = mock_sources(HashMap::from([
        mr_versions(
            "ExtraId",
            &[
                ("extra-v2", "extra-2.jar", &[]),
                ("extra-v1", "extra-1.jar", &[]),
            ],
        ),
        mr_versions(
            "LibId",
            &[("lib-v2", "lib-2.jar", &[]), ("lib-v1", "lib-1.jar", &[])],
        ),
    ]));
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(
        report.skipped,
        ["Extra (Для «Extra» нужен Fabric Loader ≥0.20.1, в сборке 0.16.14)"]
    );
    assert_eq!(version_ids(&report.instance), ["extra-v1", "lib-v2"]);
    assert_eq!(
        store.get(instance.id).await.unwrap().unwrap(),
        report.instance
    );
    let mods = temp.path().join("instances/Test/minecraft/mods");
    assert!(mods.join("extra-1.jar").exists());
    assert!(!mods.join("extra-2.jar").exists());
    assert!(mods.join("lib-2.jar").exists());
    assert!(!mods.join("lib-1.jar").exists());
    assert_eq!(
        std::fs::read_dir(temp.path().join("temp")).unwrap().count(),
        0
    );
}

#[tokio::test]
async fn update_refused_by_a_mod_in_the_folder_is_skipped_with_what_needs_it() {
    let jars = [
        ("sodium-14.jar", simple_mod("sodium", "0.8.14", &json!({}))),
        (
            "addon-2.jar",
            simple_mod("addon", "2.0.0", &json!({ "sodium": ">=0.8.14" })),
        ),
    ];
    let (temp, store, installer, mut instance) = fixture(&jars, "0.16.14").await;
    put_mods(
        &temp,
        &store,
        &mut instance,
        vec![
            (
                mr_record("AANobbMI", "Sodium", "sodium-12", "sodium-12.jar"),
                simple_mod("sodium", "0.8.12", &json!({})),
            ),
            (
                mr_record("AddonId", "Addon", "addon-1", "addon-1.jar"),
                simple_mod("addon", "1.0.0", &json!({ "sodium": ">=0.8.0" })),
            ),
        ],
    )
    .await;
    // Put there by hand and pinned to exact Sodium builds, as Voxy is.
    let mods = temp.path().join("instances/Test/minecraft/mods");
    std::fs::write(
        mods.join("voxy.jar"),
        simple_mod(
            "voxy",
            "0.2.16",
            &json!({ "sodium": ["=0.8.11", "=0.8.12"] }),
        ),
    )
    .unwrap();
    let (_api, _provider, sources) = mock_sources(HashMap::from([
        mr_versions(
            "AANobbMI",
            &[
                ("sodium-14", "sodium-14.jar", &[]),
                ("sodium-12", "sodium-12.jar", &[]),
            ],
        ),
        mr_versions(
            "AddonId",
            &[
                ("addon-2", "addon-2.jar", &[]),
                ("addon-1", "addon-1.jar", &[]),
            ],
        ),
    ]));
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    // Without the new Sodium the new addon has nothing to run on either.
    assert_eq!(report.updated, 0);
    assert_eq!(
        report.skipped,
        [
            "Sodium (Для «voxy» нужен «sodium» =0.8.11 или =0.8.12, а ставится 0.8.14)",
            "Addon (Для «Addon» нужен «sodium» ≥0.8.14, в сборке 0.8.12)"
        ]
    );
    assert_eq!(report.instance, instance);
    assert_eq!(store.get(instance.id).await.unwrap().unwrap(), instance);
    for kept in ["sodium-12.jar", "addon-1.jar", "voxy.jar"] {
        assert!(mods.join(kept).exists(), "{kept}");
    }
    assert!(!mods.join("sodium-14.jar").exists());
    assert!(!mods.join("addon-2.jar").exists());
}

#[tokio::test]
async fn dependency_an_update_brings_is_checked_too() {
    let jars = [
        (
            "root-2.jar",
            simple_mod("root", "2.0.0", &json!({ "dep": "*" })),
        ),
        (
            "dep-1.jar",
            simple_mod("dep", "1.0.0", &json!({ "fabricloader": ">=0.20.1" })),
        ),
        (
            "other-2.jar",
            simple_mod("other", "2.0.0", &json!({ "helper": "*" })),
        ),
        ("helper-1.jar", simple_mod("helper", "1.0.0", &json!({}))),
    ];
    let (temp, store, installer, mut instance) = fixture(&jars, "0.16.14").await;
    put_mods(
        &temp,
        &store,
        &mut instance,
        vec![
            (
                mr_record("RootId", "Root", "root-v1", "root-1.jar"),
                simple_mod("root", "1.0.0", &json!({})),
            ),
            (
                mr_record("OtherId", "Other", "other-v1", "other-1.jar"),
                simple_mod("other", "1.0.0", &json!({})),
            ),
        ],
    )
    .await;
    let routes = mr_project("DepId", "dep", "Dep")
        .into_iter()
        .chain(mr_project("HelperId", "helper", "Helper"))
        .chain([
            mr_versions(
                "RootId",
                &[
                    ("root-v2", "root-2.jar", &["DepId"]),
                    ("root-v1", "root-1.jar", &[]),
                ],
            ),
            mr_versions(
                "OtherId",
                &[
                    ("other-v2", "other-2.jar", &["HelperId"]),
                    ("other-v1", "other-1.jar", &[]),
                ],
            ),
            mr_versions("DepId", &[("dep-v1", "dep-1.jar", &[])]),
            mr_versions("HelperId", &[("helper-v1", "helper-1.jar", &[])]),
        ])
        .collect::<HashMap<_, _>>();
    let (_api, _provider, sources) = mock_sources(routes);
    let report = installer
        .update_mods(&sources, instance.id, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(
        report.skipped,
        ["Root (Для «Dep» нужен Fabric Loader ≥0.20.1, в сборке 0.16.14)"]
    );
    // Only the dependency of the update that went in joins the instance.
    assert_eq!(
        version_ids(&report.instance),
        ["root-v1", "other-v2", "helper-v1"]
    );
    let helper = report.instance.managed_mods[2].id;
    assert_eq!(
        report.instance.managed_mods[1].required_dependencies,
        [helper]
    );
    assert_eq!(
        store.get(instance.id).await.unwrap().unwrap(),
        report.instance
    );
    let mods = temp.path().join("instances/Test/minecraft/mods");
    for kept in ["root-1.jar", "other-2.jar", "helper-1.jar"] {
        assert!(mods.join(kept).exists(), "{kept}");
    }
    for gone in ["root-2.jar", "dep-1.jar", "other-1.jar"] {
        assert!(!mods.join(gone).exists(), "{gone}");
    }
}
