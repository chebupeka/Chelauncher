//! What is already on disk: versions and packs that start without downloading the game again.

use std::{collections::HashMap, fs, path::Path, time::SystemTime};

use chelauncher_domain::{instance::LoaderType, version::MinecraftReleaseType};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Quick-launch folders of modded versions are named `<loader>-<minecraft version>`.
const LOADER_PREFIXES: [(&str, LoaderType); 4] = [
    ("fabric", LoaderType::Fabric),
    ("quilt", LoaderType::Quilt),
    ("forge", LoaderType::Forge),
    ("neoforge", LoaderType::NeoForge),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledVersion {
    pub minecraft_version: String,
    pub loader_type: LoaderType,
    pub release_type: MinecraftReleaseType,
    pub released_at: Option<DateTime<Utc>>,
    /// When the game last started from its quick-launch folder; `None` if only a pack used it.
    pub last_played_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionFile {
    id: String,
    #[serde(rename = "type")]
    release_type: Option<MinecraftReleaseType>,
    release_time: Option<DateTime<Utc>>,
    inherits_from: Option<String>,
}

/// Official versions whose client is downloaded, plus modded versions that have already
/// started from the quick-launch folder; the most recently played come first.
pub fn installed_versions(
    minecraft_root: &Path,
    quick_launch_root: &Path,
) -> Vec<InstalledVersion> {
    let vanilla = vanilla_versions(&minecraft_root.join("versions"));
    let mut installed: Vec<_> = vanilla
        .values()
        .map(|file| InstalledVersion {
            minecraft_version: file.id.clone(),
            loader_type: LoaderType::Vanilla,
            release_type: file.release_type.unwrap_or(MinecraftReleaseType::Unknown),
            released_at: file.release_time,
            last_played_at: last_played(&quick_launch_root.join(&file.id).join("minecraft")),
        })
        .collect();
    for entry in fs::read_dir(quick_launch_root)
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((prefix, minecraft_version)) = name.split_once('-') else {
            continue;
        };
        let Some(&(_, loader_type)) = LOADER_PREFIXES.iter().find(|(known, _)| *known == prefix)
        else {
            continue;
        };
        let Some(base) = vanilla.get(minecraft_version) else {
            continue;
        };
        if let Some(played) = last_played(&entry.path().join("minecraft")) {
            installed.push(InstalledVersion {
                minecraft_version: minecraft_version.to_owned(),
                loader_type,
                release_type: base.release_type.unwrap_or(MinecraftReleaseType::Unknown),
                released_at: base.release_time,
                last_played_at: Some(played),
            });
        }
    }
    installed.sort_by(|left, right| {
        right
            .last_played_at
            .cmp(&left.last_played_at)
            .then(right.released_at.cmp(&left.released_at))
            .then((left.loader_type as u8).cmp(&(right.loader_type as u8)))
    });
    installed
}

/// The game writes its options and logs on its first start, so a folder with neither has
/// never got as far as the main menu: its loader may still be missing.
pub fn has_started(game_directory: &Path) -> bool {
    last_played(game_directory).is_some()
}

fn last_played(game_directory: &Path) -> Option<DateTime<Utc>> {
    ["options.txt", "logs"]
        .iter()
        .filter_map(|name| fs::metadata(game_directory.join(name)).ok())
        .filter_map(|metadata| metadata.modified().ok())
        .max()
        .map(|time: SystemTime| time.into())
}

/// Version folders holding both the client jar and its own (not inherited) metadata.
fn vanilla_versions(versions: &Path) -> HashMap<String, VersionFile> {
    fs::read_dir(versions)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let folder = entry.path();
            if !folder.join(format!("{id}.jar")).is_file() {
                return None;
            }
            let bytes = fs::read(folder.join(format!("{id}.json"))).ok()?;
            let file: VersionFile = serde_json::from_slice(&bytes).ok()?;
            (file.id == id && file.inherits_from.is_none()).then_some((id, file))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_version(root: &Path, id: &str, json: &str) {
        let folder = root.join("versions").join(id);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{id}.json")), json).unwrap();
        fs::write(folder.join(format!("{id}.jar")), b"jar").unwrap();
    }

    fn play(quick: &Path, folder: &str) {
        let game = quick.join(folder).join("minecraft");
        fs::create_dir_all(&game).unwrap();
        fs::write(game.join("options.txt"), b"").unwrap();
    }

    #[test]
    fn official_versions_need_their_jar_and_own_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        write_version(
            root,
            "1.20.1",
            r#"{"id":"1.20.1","type":"release","releaseTime":"2023-06-12T13:25:51+00:00"}"#,
        );
        write_version(
            root,
            "1.20.1-forge-47.3.0",
            r#"{"id":"1.20.1-forge-47.3.0","inheritsFrom":"1.20.1"}"#,
        );
        fs::create_dir_all(root.join("versions/1.21")).unwrap();
        fs::write(root.join("versions/1.21/1.21.json"), r#"{"id":"1.21"}"#).unwrap();

        let installed = installed_versions(root, &root.join("play"));

        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].minecraft_version, "1.20.1");
        assert_eq!(installed[0].loader_type, LoaderType::Vanilla);
        assert_eq!(installed[0].release_type, MinecraftReleaseType::Release);
        assert!(installed[0].last_played_at.is_none());
    }

    #[test]
    fn modded_versions_count_once_the_game_started_in_their_folder() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let quick = root.join("play");
        write_version(root, "1.20.1", r#"{"id":"1.20.1","type":"release"}"#);
        play(&quick, "neoforge-1.20.1");
        play(&quick, "fabric-1.19.2");
        fs::create_dir_all(quick.join("forge-1.20.1/minecraft")).unwrap();

        let installed = installed_versions(root, &quick);

        let modded: Vec<_> = installed
            .iter()
            .filter(|version| version.loader_type != LoaderType::Vanilla)
            .collect();
        assert_eq!(modded.len(), 1);
        assert_eq!(modded[0].loader_type, LoaderType::NeoForge);
        assert_eq!(modded[0].minecraft_version, "1.20.1");
        assert_eq!(
            installed[0].loader_type,
            LoaderType::NeoForge,
            "played first"
        );
    }
}
