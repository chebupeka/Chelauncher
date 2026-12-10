//! `CustomSkinLoader` in every modded game: an offline skin reaches the game only through it.

use std::path::Path;

use chelauncher_domain::{Result, instance::LoaderType};
use chelauncher_platform::safe_path::checked_join;
use tokio_util::sync::CancellationToken;

use super::{CurseForgeInstaller, io_error, manage::DISABLED_SUFFIX, validate_mod_filename};
use crate::sources::{ContentSources, FileTarget};

const PROJECT: &str = "customskinloader";
/// Marks the copy the launcher brings, so a copy the player installed always wins over it.
const OWN_PREFIX: &str = "chelauncher-";

#[derive(Debug, PartialEq, Eq)]
enum Owner {
    Launcher,
    /// Installed by the player, enabled or switched off on purpose.
    Player,
}

impl CurseForgeInstaller {
    /// Puts `CustomSkinLoader` into the game's mods unless the game already has a copy.
    /// A vanilla game and a version the mod is not built for are left as they are.
    pub async fn ensure_skin_mod(
        &self,
        sources: &ContentSources,
        game_directory: &Path,
        minecraft_version: &str,
        loader: LoaderType,
        cancellation: CancellationToken,
    ) -> Result<()> {
        if loader == LoaderType::Vanilla {
            return Ok(());
        }
        let mods = game_directory.join("mods");
        let copies = skin_mod_files(&mods).await?;
        if copies.iter().any(|(_, owner)| *owner == Owner::Player) {
            // Two copies of one mod stop Forge and Fabric from starting.
            for (name, _) in copies.iter().filter(|(_, owner)| *owner == Owner::Launcher) {
                tokio::fs::remove_file(mods.join(name))
                    .await
                    .map_err(io_error)?;
            }
            return Ok(());
        }
        if !copies.is_empty() {
            return Ok(());
        }
        let source = sources.get("modrinth")?;
        let target = FileTarget {
            minecraft_version,
            loader: Some(loader),
        };
        let Some(file) = sources
            .best_file(&source, PROJECT, target, &cancellation)
            .await?
        else {
            return Ok(());
        };
        validate_mod_filename(&file.filename)?;
        let destination =
            checked_join(&mods, Path::new(&format!("{OWN_PREFIX}{}", file.filename)))?;
        self.downloads
            .download(&source.download_request(&file, destination)?, cancellation)
            .await
            .map(drop)
    }
}

async fn skin_mod_files(mods: &Path) -> Result<Vec<(String, Owner)>> {
    let mut entries = match tokio::fs::read_dir(mods).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error(error)),
    };
    let mut copies = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(owner) = skin_mod_owner(&name) {
            copies.push((name, owner));
        }
    }
    Ok(copies)
}

#[allow(clippy::case_sensitive_file_extension_comparisons)] // The name is lowercased first.
fn skin_mod_owner(filename: &str) -> Option<Owner> {
    let name = filename.to_ascii_lowercase();
    if !name.contains(PROJECT) {
        return None;
    }
    if name.starts_with(OWN_PREFIX) && name.ends_with(".jar") {
        Some(Owner::Launcher)
    } else if name.ends_with(".jar") || name.ends_with(&format!(".jar{DISABLED_SUFFIX}")) {
        Some(Owner::Player)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_the_launcher_copy_from_the_players() {
        assert_eq!(
            skin_mod_owner("chelauncher-CustomSkinLoader_Universal-15.1.jar"),
            Some(Owner::Launcher)
        );
        assert_eq!(
            skin_mod_owner("CustomSkinLoader_Fabric-14.28.jar"),
            Some(Owner::Player)
        );
        assert_eq!(
            skin_mod_owner("CustomSkinLoader_ForgeV2-14.28.jar.disabled"),
            Some(Owner::Player)
        );
        // An unfinished download is not a mod yet.
        assert_eq!(
            skin_mod_owner("chelauncher-CustomSkinLoader_Universal-15.1.jar.part"),
            None
        );
        assert_eq!(skin_mod_owner("sodium-fabric-0.6.0.jar"), None);
    }

    struct NoLoaders;
    impl chelauncher_core::LoaderRegistry for NoLoaders {
        fn provider(
            &self,
            loader_type: LoaderType,
        ) -> Result<std::sync::Arc<dyn chelauncher_core::LoaderProvider>> {
            Err(chelauncher_domain::DomainError::Incompatible(format!(
                "{loader_type:?}"
            )))
        }
    }

    #[tokio::test]
    #[ignore = "needs network access to api.modrinth.com"]
    async fn live_skin_mod_for_every_loader() {
        use std::sync::Arc;

        let temp = tempfile::tempdir().unwrap();
        let store = Arc::new(
            chelauncher_storage::SqliteStore::open(
                temp.path().join("state.db"),
                temp.path().join("instances"),
            )
            .await
            .unwrap(),
        );
        let installer = CurseForgeInstaller::new(
            store,
            Arc::new(chelauncher_platform::HttpDownloadManager::new().unwrap()),
            Arc::new(chelauncher_platform::SafeZipExtractor),
            Arc::new(NoLoaders),
            temp.path().join("instances"),
            temp.path().to_path_buf(),
        );
        let sources = ContentSources::new(None, Arc::new(crate::ModrinthProvider::new().unwrap()));
        let jars = |game: &Path| {
            std::fs::read_dir(game.join("mods"))
                .map(|entries| {
                    entries
                        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };
        for (version, loader, expected) in [
            ("1.20.1", LoaderType::Forge, true),
            ("1.21.1", LoaderType::NeoForge, true),
            ("1.21.1", LoaderType::Fabric, true),
            ("1.20.1", LoaderType::Quilt, true),
            ("1.12.2", LoaderType::Forge, true),
            ("1.7.10", LoaderType::Forge, false),
            ("1.21.1", LoaderType::Vanilla, false),
        ] {
            let game = temp.path().join(format!("{version}-{loader:?}"));
            installer
                .ensure_skin_mod(&sources, &game, version, loader, CancellationToken::new())
                .await
                .unwrap();
            let found = jars(&game);
            println!("{version} {loader:?}: {found:?}");
            assert_eq!(
                found
                    .iter()
                    .any(|name| skin_mod_owner(name) == Some(Owner::Launcher)),
                expected,
                "{version} {loader:?}"
            );
        }

        // A copy the player adds later replaces the launcher's on the next launch.
        let game = temp.path().join("1.21.1-Fabric");
        std::fs::write(game.join("mods/CustomSkinLoader_Fabric-14.28.jar"), b"jar").unwrap();
        installer
            .ensure_skin_mod(
                &sources,
                &game,
                "1.21.1",
                LoaderType::Fabric,
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(jars(&game), ["CustomSkinLoader_Fabric-14.28.jar"]);
    }
}
