//! Resource packs, shader packs and maps: plain files placed into the game folder.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use chelauncher_domain::{
    DomainError, Result,
    content::{ContentFile, ContentKind},
};
use chelauncher_platform::safe_path::checked_join;
use tokio_util::sync::CancellationToken;

use super::{CurseForgeInstaller, check_cancelled, io_error};
use crate::{
    CurseForgeProvider,
    sources::{ContentSources, FileTarget},
};

/// Which pack or map to install, and for which game version.
#[derive(Debug, Clone, Copy)]
pub struct AssetRequest<'a> {
    pub provider: &'a str,
    pub project_id: &'a str,
    /// `None` picks the newest file that fits, from either site.
    pub file_id: Option<&'a str>,
    pub minecraft_version: &'a str,
}

/// A resource pack, shader or map listed in a modpack manifest.
#[derive(Debug, Clone)]
pub(super) struct PackAsset {
    pub file: ContentFile,
    pub kind: ContentKind,
    /// A map without its own folder in the archive is named after its project.
    pub project_name: String,
}

impl CurseForgeInstaller {
    /// Puts a pack or map into the game folder and returns the name it got there.
    pub async fn install_asset(
        &self,
        sources: &ContentSources,
        game_directory: &Path,
        request: AssetRequest<'_>,
        cancellation: CancellationToken,
    ) -> Result<String> {
        let AssetRequest {
            provider,
            project_id,
            file_id,
            minecraft_version,
        } = request;
        let source = sources.get(provider)?;
        let project = source.project(project_id, cancellation.clone()).await?;
        let folder = asset_folder(project.kind)?;
        let target = FileTarget {
            minecraft_version,
            loader: None,
        };
        let file = match file_id {
            Some(file_id) => {
                source
                    .file(project_id, file_id, cancellation.clone())
                    .await?
            }
            None => match sources
                .file_anywhere(&source, &project, target, &cancellation)
                .await?
            {
                Some((file, _)) => file,
                // Packs usually keep working on newer versions; the newest file is a fair guess.
                None => source
                    .files(project_id, None, None, cancellation.clone())
                    .await?
                    .into_iter()
                    .find(|file| file.download_url.is_some())
                    .ok_or_else(|| {
                        DomainError::Incompatible(format!(
                            "У «{}» нет файлов для скачивания.",
                            project.name
                        ))
                    })?,
            },
        };
        validate_archive_name(&file.filename)?;
        let stage = self.stage()?;
        let archive = stage.path().join(&file.filename);
        let file_source = sources.get(&file.provider)?;
        self.downloads
            .download(
                &file_source.download_request(&file, archive.clone())?,
                cancellation.clone(),
            )
            .await?;
        check_cancelled(&cancellation)?;
        let destination_root = game_directory.join(folder);
        tokio::fs::create_dir_all(&destination_root)
            .await
            .map_err(io_error)?;
        if project.kind != ContentKind::World {
            let destination = checked_join(&destination_root, Path::new(&file.filename))?;
            if tokio::fs::try_exists(&destination)
                .await
                .map_err(io_error)?
            {
                return Err(DomainError::Conflict(format!(
                    "«{}» уже установлен.",
                    project.name
                )));
            }
            tokio::fs::copy(&archive, &destination)
                .await
                .map_err(io_error)?;
            return Ok(project.name);
        }
        self.unpack_world(
            &archive,
            &stage.path().join("world"),
            &destination_root,
            &project.name,
            cancellation,
        )
        .await
    }

    /// Puts the resource packs, shaders and maps of a modpack into its prepared game folder.
    /// They are plain files, not tracked mods. A file the pack already ships in its overrides
    /// stays as the author packed it.
    pub(super) async fn install_pack_assets(
        &self,
        provider: &CurseForgeProvider,
        assets: &[PackAsset],
        game: &Path,
        scratch: &Path,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let mut names = HashSet::new();
        for (index, asset) in assets.iter().enumerate() {
            let file = &asset.file;
            validate_archive_name(&file.filename)?;
            let folder = asset_folder(asset.kind)?;
            // Each map unpacks in its own scratch folder under a free name; only packs can collide.
            if asset.kind != ContentKind::World
                && !names.insert((folder, file.filename.to_ascii_lowercase()))
            {
                return Err(DomainError::Conflict(format!(
                    "Несколько файлов сборки используют имя {}.",
                    file.filename
                )));
            }
            check_cancelled(cancellation)?;
            let destination_root = game.join(folder);
            if asset.kind == ContentKind::World {
                let work = scratch.join(index.to_string());
                let archive = checked_join(&work, Path::new(&file.filename))?;
                self.downloads
                    .download(
                        &provider.download_request(file, archive.clone())?,
                        cancellation.clone(),
                    )
                    .await?;
                let unpacked = self
                    .unpack_world(
                        &archive,
                        &work.join("world"),
                        &destination_root,
                        &asset.project_name,
                        cancellation.clone(),
                    )
                    .await;
                match unpacked {
                    Ok(_) => {}
                    // A map is an extra: one without a usable world is left out, not the pack.
                    // Cancellation and disk errors still stop the install.
                    Err(
                        error @ (DomainError::InvalidInput { .. }
                        | DomainError::IntegrityFailure { .. }),
                    ) => {
                        tracing::warn!(%error, map = %asset.project_name, "skipping a modpack map");
                    }
                    Err(error) => return Err(error),
                }
                continue;
            }
            let destination = checked_join(&destination_root, Path::new(&file.filename))?;
            if tokio::fs::try_exists(&destination)
                .await
                .map_err(io_error)?
            {
                tracing::warn!(file = %file.filename, "modpack overrides already contain this file");
                continue;
            }
            self.downloads
                .download(
                    &provider.download_request(file, destination)?,
                    cancellation.clone(),
                )
                .await?;
        }
        Ok(())
    }

    /// Unpacks a downloaded map into `saves` under a free folder name and returns that name.
    async fn unpack_world(
        &self,
        archive: &Path,
        unpacked: &Path,
        saves: &Path,
        project_name: &str,
        cancellation: CancellationToken,
    ) -> Result<String> {
        self.extractor
            .extract_zip(archive, unpacked, &[], cancellation)
            .await?;
        let world = world_root(unpacked).await?;
        let base = world
            .file_name()
            .filter(|_| world.as_path() != unpacked)
            .map_or_else(
                || folder_name(project_name),
                |name| folder_name(&name.to_string_lossy()),
            );
        let mut name = base.clone();
        let mut attempt = 2;
        while tokio::fs::try_exists(saves.join(&name))
            .await
            .map_err(io_error)?
        {
            name = format!("{base} ({attempt})");
            attempt += 1;
        }
        let destination = checked_join(saves, Path::new(&name))?;
        copy_tree(&world, &destination).await?;
        Ok(name)
    }
}

fn asset_folder(kind: ContentKind) -> Result<&'static str> {
    match kind {
        ContentKind::ResourcePack => Ok("resourcepacks"),
        ContentKind::ShaderPack => Ok("shaderpacks"),
        ContentKind::World => Ok("saves"),
        ContentKind::Mod | ContentKind::Modpack => Err(DomainError::InvalidInput {
            field: "projectId",
            reason: "only resource packs, shaders and maps go into the game folder".into(),
        }),
    }
}

/// How many folders deep a map may sit in its archive: authors wrap it in a folder or two,
/// next to a readme or a resource pack.
const WORLD_DEPTH: usize = 3;

/// The shallowest folder holding `level.dat`, from the archive root down to `WORLD_DEPTH`.
async fn world_root(unpacked: &Path) -> Result<PathBuf> {
    let mut level = vec![unpacked.to_path_buf()];
    for depth in 0..=WORLD_DEPTH {
        let mut deeper = Vec::new();
        for folder in level {
            if tokio::fs::try_exists(folder.join("level.dat"))
                .await
                .map_err(io_error)?
            {
                return Ok(folder);
            }
            if depth == WORLD_DEPTH {
                continue;
            }
            let mut entries = tokio::fs::read_dir(&folder).await.map_err(io_error)?;
            while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
                // Archives packed on macOS carry resource forks beside the real files.
                if entry.file_type().await.map_err(io_error)?.is_dir()
                    && entry.file_name() != "__MACOSX"
                {
                    deeper.push(entry.path());
                }
            }
        }
        // The folder listing order depends on the disk; the choice should not.
        deeper.sort();
        level = deeper;
    }
    Err(DomainError::InvalidInput {
        field: "world",
        reason: "в архиве нет мира (файла level.dat)".into(),
    })
}

/// Copies rather than renames: the staging folder may be on another disk than the game.
async fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    let mut pending = vec![(from.to_path_buf(), to.to_path_buf())];
    while let Some((source, destination)) = pending.pop() {
        tokio::fs::create_dir_all(&destination)
            .await
            .map_err(io_error)?;
        let mut entries = tokio::fs::read_dir(&source).await.map_err(io_error)?;
        while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
            let target = destination.join(entry.file_name());
            if entry.file_type().await.map_err(io_error)?.is_dir() {
                pending.push((entry.path(), target));
            } else {
                tokio::fs::copy(entry.path(), target)
                    .await
                    .map_err(io_error)?;
            }
        }
    }
    Ok(())
}

fn folder_name(name: &str) -> String {
    let cleaned = name
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .collect::<String>();
    let cleaned = cleaned.trim().trim_end_matches('.').to_owned();
    if cleaned.is_empty() {
        "Мир".into()
    } else {
        cleaned
    }
}

fn validate_archive_name(filename: &str) -> Result<()> {
    if filename.to_ascii_lowercase().ends_with(".zip")
        && !filename.contains(['/', '\\', ':'])
        && !filename.chars().any(char::is_control)
    {
        Ok(())
    } else {
        Err(DomainError::InvalidInput {
            field: "filename",
            reason: "a pack or map must be a ZIP archive".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_names_are_safe_folder_names() {
        assert_eq!(folder_name("Sky: Block?"), "Sky_ Block_");
        assert_eq!(folder_name("..."), "Мир");
        assert!(validate_archive_name("Faithful 32x.zip").is_ok());
        assert!(validate_archive_name("evil.jar").is_err());
        assert!(validate_archive_name("../escape.zip").is_err());
    }

    #[tokio::test]
    async fn finds_the_world_inside_a_wrapping_folder() {
        let temp = tempfile::tempdir().unwrap();
        let world = temp.path().join("My Map");
        tokio::fs::create_dir_all(world.join("region"))
            .await
            .unwrap();
        tokio::fs::write(world.join("level.dat"), b"nbt")
            .await
            .unwrap();
        assert_eq!(world_root(temp.path()).await.unwrap(), world);
        let copy = temp.path().join("copy");
        copy_tree(&world, &copy).await.unwrap();
        assert!(copy.join("level.dat").exists());
        assert!(copy.join("region").is_dir());
    }

    async fn put_world(folder: &Path) {
        tokio::fs::create_dir_all(folder).await.unwrap();
        tokio::fs::write(folder.join("level.dat"), b"nbt")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn finds_the_shallowest_world_a_few_folders_down() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        // A wrapper with a readme, and the map one folder further down.
        tokio::fs::create_dir_all(root.join("SkyMap"))
            .await
            .unwrap();
        tokio::fs::write(root.join("SkyMap/readme.txt"), b"hi")
            .await
            .unwrap();
        put_world(&root.join("SkyMap/SkyMap World")).await;
        put_world(&root.join("SkyMap/SkyMap World/backup/old")).await;
        put_world(&root.join("__MACOSX/a")).await;
        assert_eq!(
            world_root(root).await.unwrap(),
            root.join("SkyMap/SkyMap World")
        );

        let only_forks = tempfile::tempdir().unwrap();
        put_world(&only_forks.path().join("__MACOSX/Map")).await;
        assert!(matches!(
            world_root(only_forks.path()).await,
            Err(DomainError::InvalidInput { .. })
        ));

        let too_deep = tempfile::tempdir().unwrap();
        put_world(&too_deep.path().join("a/b/c/d")).await;
        assert!(world_root(too_deep.path()).await.is_err());
        let deepest = tempfile::tempdir().unwrap();
        put_world(&deepest.path().join("a/b/c")).await;
        assert_eq!(
            world_root(deepest.path()).await.unwrap(),
            deepest.path().join("a/b/c")
        );
    }
}
