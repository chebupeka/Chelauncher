//! Optional startup-only agents for known, verified vanilla clients.

use std::{
    io,
    path::{Path, PathBuf},
};

use chelauncher_core::LaunchRequest;
use chelauncher_domain::{
    instance::LoaderType,
    launch::{FrameMeasurement, VanillaFeatures},
    settings::VanillaMode,
};
use sha2::{Digest, Sha256};
use tokio::{fs, io::AsyncWriteExt};

use crate::{java::external_vm_options, metadata::VersionMetadata};

const PROFILES: &str = include_str!("../../../mods/vanilla-optimizer/profiles.txt");
const AGENT: &[u8] = include_bytes!("../optimizer/vanilla-optimizer.jar");
const LWJGL_AGENT: &[u8] = include_bytes!("../optimizer/lwjgl-unsafe-agent-2.0.jar");
const LWJGL_LICENSE: &[u8] =
    include_bytes!("../../../mods/vanilla-optimizer/LWJGL-AGENT-LICENSE.txt");
const LWJGL_PATH: &str = "org/lwjgl/lwjgl/3.4.1/lwjgl-3.4.1.jar";
const LWJGL_SHA1: &str = "6105690714874b995aa7812e4f7732a21109276c";

pub(crate) async fn configure(
    request: &LaunchRequest<'_>,
    metadata: &VersionMetadata,
    classpath: &[PathBuf],
    args: &mut Vec<String>,
) -> VanillaFeatures {
    let optimize = request.vanilla_mode == VanillaMode::Cjava;
    let measure = request.measure_vanilla;
    if request.instance.loader.loader_type != LoaderType::Vanilla {
        return VanillaFeatures::default();
    }
    let mut features = VanillaFeatures {
        mode: Some(request.vanilla_mode),
        measurement: if measure {
            FrameMeasurement::Unavailable
        } else {
            FrameMeasurement::Disabled
        },
        ..VanillaFeatures::default()
    };
    let installation = request.installation;
    if !(optimize || measure)
        || !request.java.managed
        || external_vm_options()
        || conflicts(args)
        || request.loader.main_class.is_some()
        || !request.loader.libraries.is_empty()
        || !classpath.contains(&installation.client_jar)
        || !installation
            .client_jar
            .ends_with(format!("{}.jar", metadata.id))
        || metadata.id != installation.version_id
        || !supported(metadata)
    {
        return features;
    }

    let Some(root) = installation.libraries_root.parent() else {
        return features;
    };
    let directory = root.join(".chelauncher").join("vanilla-optimizer");
    if !directory.is_absolute() {
        return features;
    }
    #[cfg(windows)]
    if !crate::java::native_agent_path_supported(&request.java.executable, &directory).await {
        tracing::warn!("Java cannot represent the agent path, continuing without agents");
        return features;
    }
    let mode = if optimize { "optimize" } else { "measure" };
    match install(&directory, "vanilla-optimizer.jar", AGENT)
        .await
        .and_then(|path| java_agent_path(&path, request.game_directory))
    {
        Ok(path) => {
            args.push(format!(
                "-javaagent:{}={},{mode}",
                path.display(),
                metadata.id
            ));
            features.render_agent = optimize;
            if measure {
                features.measurement = FrameMeasurement::Active;
            }
        }
        Err(error) => tracing::warn!(%error, "Vanilla agent unavailable, continuing without it"),
    }
    if optimize
        && request.java.major_version == 25
        && needs_lwjgl_fix(metadata, &installation.libraries_root, classpath)
    {
        match install_lwjgl(&directory)
            .await
            .and_then(|path| java_agent_path(&path, request.game_directory))
        {
            Ok(path) => {
                args.push(format!("-javaagent:{}", path.display()));
                features.lwjgl_fix = true;
            }
            Err(error) => tracing::warn!(%error, "LWJGL acceleration unavailable"),
        }
    }
    features
}

/// `HotSpot` splits `-javaagent` at '='. Use a verified relative path if the
/// shared data root contains this separator.
pub fn java_agent_path(path: &Path, working_directory: &Path) -> io::Result<PathBuf> {
    let compatible = |p: &Path| p.to_str().is_some_and(|s| !s.contains('='));
    if path.is_absolute() && compatible(path) {
        return Ok(path.to_owned());
    }
    let base = std::fs::canonicalize(working_directory)?;
    let target = std::fs::canonicalize(path)?;
    for (parents, ancestor) in base.ancestors().enumerate() {
        let Ok(tail) = target.strip_prefix(ancestor) else {
            continue;
        };
        let mut relative = PathBuf::new();
        for _ in 0..parents {
            relative.push("..");
        }
        relative.push(tail);
        if compatible(&relative)
            && std::fs::canonicalize(working_directory.join(&relative))? == target
        {
            return Ok(relative);
        }
        break;
    }
    Err(io::Error::new(
        io::ErrorKind::InvalidInput,
        "Java cannot represent the agent path",
    ))
}

fn conflicts(args: &[String]) -> bool {
    args.iter().any(|arg| {
        [
            "-javaagent:",
            "-agentlib:",
            "-agentpath:",
            "-Xbootclasspath",
            "-Djava.system.class.loader=",
            "-Dchelauncher.",
            "--patch-module",
            "--upgrade-module-path",
            "@",
        ]
        .iter()
        .any(|prefix| arg.starts_with(prefix))
    })
}

// The installer has already verified the full client and library files. The
// embedded agent additionally checks each original class byte-for-byte by SHA-256.
fn supported(metadata: &VersionMetadata) -> bool {
    let Some(client) = &metadata.downloads.client else {
        return false;
    };
    metadata.version_type == "release"
        && metadata.inherits_from.is_none()
        && metadata.main_class == "net.minecraft.client.main.Main"
        && PROFILES
            .lines()
            .filter_map(|s| s.strip_prefix("game "))
            .any(|line| {
                let mut fields = line.split_ascii_whitespace();
                fields.next() == Some(metadata.id.as_str())
                    && fields.next().and_then(|v| v.parse().ok())
                        == Some(metadata.required_java_major())
                    && fields
                        .next()
                        .is_some_and(|sha1| sha1.eq_ignore_ascii_case(&client.sha1))
            })
}

fn needs_lwjgl_fix(metadata: &VersionMetadata, root: &Path, classpath: &[PathBuf]) -> bool {
    matches!(metadata.id.as_str(), "26.1" | "26.1.1" | "26.1.2")
        && classpath.contains(&root.join(LWJGL_PATH))
        && metadata.libraries.iter().any(|library| {
            library.name == "org.lwjgl:lwjgl:3.4.1"
                && library.downloads.artifact.as_ref().is_some_and(|artifact| {
                    artifact.path.as_deref() == Some(LWJGL_PATH)
                        && artifact.sha1.eq_ignore_ascii_case(LWJGL_SHA1)
                })
        })
}

async fn install_lwjgl(root: &Path) -> io::Result<PathBuf> {
    install(root, "LWJGL-AGENT-LICENSE.txt", LWJGL_LICENSE).await?;
    install(root, "lwjgl-unsafe-agent-2.0.jar", LWJGL_AGENT).await
}

async fn matches_file(path: &Path, data: &[u8]) -> bool {
    fs::symlink_metadata(path)
        .await
        .is_ok_and(|m| m.is_file() && m.len() == data.len() as u64)
        && fs::read(path).await.is_ok_and(|bytes| bytes == data)
}

// Content-addressed paths let a new launcher run alongside a previous JVM
// holding the old JAR open. A corrupt file is never passed to -javaagent.
async fn install(root: &Path, name: &str, data: &[u8]) -> io::Result<PathBuf> {
    let digest = hex::encode(Sha256::digest(data));
    let directory = root.join(&digest[..16]);
    let path = directory.join(name);
    if matches_file(&path, data).await {
        return Ok(path);
    }
    fs::create_dir_all(&directory).await?;
    let temp = directory.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
    let mut file = fs::File::create_new(&temp).await?;
    let result = async {
        file.write_all(data).await?;
        file.flush().await?;
        drop(file);
        fs::rename(&temp, &path).await
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(temp).await;
    }
    if matches_file(&path, data).await {
        Ok(path)
    } else {
        Err(result
            .err()
            .unwrap_or_else(|| io::Error::other("embedded file differs after writing")))
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashSet,
        io::{Cursor, Read},
    };

    use super::*;
    use crate::VanillaLaunchPlanner;
    use chelauncher_core::{
        JavaRuntime, LaunchPlanner, LoaderLaunchMetadata, MinecraftInstallation,
    };
    use chelauncher_domain::{
        instance::{
            INSTANCE_MANIFEST_VERSION, InstanceChangeSet, InstanceManifest, InstanceOrigin,
            InstanceOverrides, InstanceState, LoaderSpec,
        },
        profile::{Profile, Session},
        settings::JvmProfile,
    };
    use serde_json::json;

    fn known(version: &str) -> VersionMetadata {
        let header = PROFILES
            .lines()
            .find(|line| line.starts_with(&format!("game {version} ")))
            .unwrap();
        let fields: Vec<_> = header.split_ascii_whitespace().collect();
        serde_json::from_value(json!({
            "id": version, "type": "release", "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": { "majorVersion": fields[2].parse::<u16>().unwrap() },
            "downloads": { "client": {
                "sha1": fields[3], "url": "https://example.org/client", "size": 1
            } },
            "libraries": [{
                "name": "org.lwjgl:lwjgl:3.4.1",
                "downloads": { "artifact": {
                    "path": LWJGL_PATH, "sha1": LWJGL_SHA1, "url": "https://example.org/library", "size": 1
                } }
            }]
        })).unwrap()
    }

    #[test]
    fn embedded_agent_and_launcher_share_the_same_exact_profiles() {
        let mut archive = zip::ZipArchive::new(Cursor::new(AGENT)).unwrap();
        let mut bundled = String::new();
        archive
            .by_name("dev/chelauncher/vanilla/profiles.txt")
            .unwrap()
            .read_to_string(&mut bundled)
            .unwrap();
        assert_eq!(bundled, PROFILES.replace("\r\n", "\n"));
        assert!(
            archive
                .file_names()
                .all(|name| name.starts_with("META-INF/") || name.starts_with("dev/"))
        );
        assert!(archive.by_name("META-INF/ASM-LICENSE.txt").is_ok());
        let mut games = HashSet::new();
        let mut classes = HashSet::new();
        let mut frame_count = 0;
        for line in bundled.lines() {
            let parts: Vec<_> = line.split_ascii_whitespace().collect();
            if parts[0] == "game" {
                assert!(games.insert(parts[1]));
                assert_eq!(parts[3].len(), 40);
                assert!(supported(&known(parts[1])));
                classes.clear();
            } else {
                assert!(classes.insert(parts[1]));
                assert_eq!(parts[2].len(), 64);
                assert!(parts[2].bytes().all(|b| b.is_ascii_hexdigit()));
                frame_count += usize::from(parts[0] == "frames");
            }
        }
        assert_eq!(games.len(), frame_count);
        assert!(games.len() >= 77);
        for id in ["1.8.9", "1.12.2", "1.13.2", "1.16.5", "1.21.1", "26.4.1"] {
            assert!(games.contains(id));
        }
        assert_eq!(
            hex::encode(Sha256::digest(LWJGL_AGENT)),
            "6c07d3508dc090a12076876bdc227a19ce195a41c9e2c6535c3f82213b1b2015"
        );
    }

    #[test]
    fn native_launcher_can_locate_agents_below_a_unicode_data_root() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("用户 = игра");
        let game = root.join("play/1.21.1/minecraft");
        let path = root.join("runtime/agent.jar");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, b"example").unwrap();
        let arg = java_agent_path(&path, &game).unwrap();
        assert_eq!(arg, PathBuf::from("../../../runtime/agent.jar"));
        assert_eq!(std::fs::read(game.join(arg)).unwrap(), b"example");
    }

    #[test]
    fn rejects_different_clients_and_agents() {
        let mut metadata = known("1.21.1");
        assert!(supported(&metadata));
        metadata.inherits_from = Some("unrelated".into());
        assert!(!supported(&metadata));
        metadata.inherits_from = None;
        metadata.downloads.client.as_mut().unwrap().sha1 = "0".repeat(40);
        assert!(!supported(&metadata));
        let mut unknown = known("26.4.1");
        unknown.id = "26.5".into();
        assert!(!supported(&unknown));
        let mut snapshot = known("1.20.1");
        snapshot.version_type = "snapshot".into();
        assert!(!supported(&snapshot));
        for arg in [
            "-javaagent:custom.jar",
            "-agentpath:lib",
            "-agentlib:foo",
            "-Djava.system.class.loader=Loader",
            "-Dchelauncher.frames=elsewhere",
            "@flags",
        ] {
            assert!(conflicts(&[arg.into()]));
        }
        assert!(!conflicts(&["-Xmx4096M".into(), "-XX:+UseZGC".into()]));
    }

    #[test]
    fn lwjgl_fix_requires_original_affected_library_on_classpath() {
        let root = Path::new("libraries");
        let files = [root.join(LWJGL_PATH)];
        for version in ["26.1", "26.1.1", "26.1.2"] {
            let mut md = known(version);
            assert!(needs_lwjgl_fix(&md, root, &files));
            assert!(!needs_lwjgl_fix(&md, root, &[]));
            md.libraries[0].downloads.artifact.as_mut().unwrap().sha1 = "0".repeat(40);
            assert!(!needs_lwjgl_fix(&md, root, &files));
        }
        for version in ["1.21.11", "26.2", "26.3", "26.4.1"] {
            assert!(!needs_lwjgl_fix(&known(version), root, &files));
        }
    }

    async fn test_installation(root: &Path) -> (MinecraftInstallation, InstanceManifest) {
        let version = "1.21.1";
        let metadata = known(version);
        let client = root.join(format!("{version}.jar"));
        let metadata_path = root.join("version.json");
        fs::write(&client, b"immutable test client").await.unwrap();
        fs::write(
            &metadata_path,
            serde_json::json!({
                "id": version, "type": "release", "mainClass": metadata.main_class,
                "javaVersion": {"majorVersion": 21}, "arguments": {"jvm": [], "game": []},
                "downloads": {"client": {"sha1": metadata.downloads.client.as_ref().unwrap().sha1,
                    "size": 21, "url": "https://example.org/client.jar"}}
            })
            .to_string(),
        )
        .await
        .unwrap();
        let installation = MinecraftInstallation {
            version_id: version.into(),
            metadata_path,
            client_jar: client.clone(),
            libraries: vec![client.clone()],
            libraries_root: root.join("libraries"),
            natives_directory: root.join("natives"),
            assets_root: root.join("assets"),
            asset_index_name: "17".into(),
            legacy_assets_directory: None,
            map_legacy_assets_to_resources: false,
            logging_config: None,
            main_class: metadata.main_class,
            required_java_major: 21,
        };
        let now = chrono::Utc::now();
        let instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: uuid::Uuid::new_v4(),
            display_name: "test".into(),
            directory_name: "test".into(),
            created_at: now,
            updated_at: now,
            minecraft_version: version.into(),
            loader: LoaderSpec::vanilla(),
            origin: InstanceOrigin::Local,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: vec![],
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        (installation, instance)
    }

    #[tokio::test]
    async fn planner_selects_agents_only_for_the_requested_vanilla_mode() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let (installation, mut instance) = test_installation(root).await;
        let client = installation.client_jar.clone();
        let now = chrono::Utc::now();
        let session = Session::offline(&Profile::offline("Alex", now).unwrap());
        let java = JavaRuntime {
            executable: root.join("java"),
            managed: true,
            major_version: 21,
            tested_profile: JvmProfile::default(),
        };
        let loader = LoaderLaunchMetadata {
            main_class: None,
            libraries: vec![],
            jvm_args: vec![],
            game_args: vec![],
        };
        let planner = VanillaLaunchPlanner::new();
        for (mode, measure) in [
            (VanillaMode::Legacy, false),
            (VanillaMode::Cjava, true),
            (VanillaMode::Legacy, true),
            (VanillaMode::Cjava, false),
        ] {
            let plan = planner
                .create_plan(LaunchRequest {
                    instance: &instance,
                    session: &session,
                    java: &java,
                    memory_mib: 3584,
                    vanilla_mode: mode,
                    measure_vanilla: measure,
                    installation: &installation,
                    loader: &loader,
                    game_directory: root,
                })
                .await
                .unwrap();
            let renderer = mode == VanillaMode::Cjava && !external_vm_options();
            let timing = measure && !external_vm_options();
            assert_eq!(plan.vanilla.render_agent, renderer);
            assert_eq!(plan.vanilla.measure_frames(), timing);
            if !measure {
                assert_eq!(plan.vanilla.measurement, FrameMeasurement::Disabled);
            }
            assert_eq!(plan.vanilla.mode, Some(mode));
            assert_eq!(
                plan.jvm_args
                    .iter()
                    .filter(|v| v.starts_with("-javaagent:"))
                    .count(),
                usize::from(renderer || timing)
            );
            if renderer || timing {
                let suffix = if renderer {
                    "=1.21.1,optimize"
                } else {
                    "=1.21.1,measure"
                };
                assert!(plan.jvm_args.iter().any(|arg| arg.ends_with(suffix)));
            }
            assert!(plan.jvm_args.contains(&"-Xmx3584M".to_string()));
            assert_eq!(plan.classpath, vec![client.clone()]);
        }
        instance.overrides.extra_jvm_args = vec!["-Xmx2500M".into(), "-javaagent:other.jar".into()];
        let plan = planner
            .create_plan(LaunchRequest {
                instance: &instance,
                session: &session,
                java: &java,
                memory_mib: 4096,
                vanilla_mode: VanillaMode::Cjava,
                measure_vanilla: true,
                installation: &installation,
                loader: &loader,
                game_directory: root,
            })
            .await
            .unwrap();
        assert_eq!(plan.jvm_args, ["-Xmx2500M", "-javaagent:other.jar"]);
        assert!(!plan.vanilla.render_agent);
        assert_eq!(plan.vanilla.measurement, FrameMeasurement::Unavailable);
        assert_eq!(fs::read(client).await.unwrap(), b"immutable test client");
        assert!(!root.join("mods").exists() && !root.join("options.txt").exists());
    }

    #[tokio::test]
    async fn concurrent_launches_share_verified_content_and_can_repair_it() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("игра с пробелами");
        let (one, two) = tokio::join!(
            install(&root, "agent.jar", AGENT),
            install(&root, "agent.jar", AGENT)
        );
        let path = one.unwrap();
        assert_eq!(path, two.unwrap());
        assert_eq!(fs::read(&path).await.unwrap(), AGENT);
        fs::write(&path, vec![1; AGENT.len()]).await.unwrap();
        assert_eq!(path, install(&root, "agent.jar", AGENT).await.unwrap());
        assert_eq!(fs::read(&path).await.unwrap(), AGENT);
        assert!(install(&path, "agent.jar", AGENT).await.is_err());
    }
}
