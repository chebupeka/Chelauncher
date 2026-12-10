use std::{fs, path::Path};

use async_trait::async_trait;
use chelauncher_core::{InstanceAssetManager, MinecraftInstallation};
use chelauncher_domain::{DomainError, Result};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const MAX_ENTRIES: usize = 100_000;
const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;

#[derive(Debug, Default, Clone, Copy)]
pub struct MinecraftInstanceAssetManager;

#[async_trait]
impl InstanceAssetManager for MinecraftInstanceAssetManager {
    async fn prepare(
        &self,
        installation: &MinecraftInstallation,
        game_directory: &Path,
        cancellation: CancellationToken,
    ) -> Result<()> {
        tokio::fs::create_dir_all(game_directory)
            .await
            .map_err(io_error)?;
        if !installation.map_legacy_assets_to_resources {
            return Ok(());
        }
        let source = installation
            .legacy_assets_directory
            .clone()
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: installation.asset_index_name.clone(),
                reason: "legacy asset directory is missing".into(),
            })?;
        let game_directory = game_directory.to_path_buf();
        tokio::task::spawn_blocking(move || {
            prepare_resources(&source, &game_directory, &cancellation)
        })
        .await
        .map_err(|error| DomainError::Internal(error.to_string()))?
    }
}

fn prepare_resources(
    source: &Path,
    game_directory: &Path,
    cancellation: &CancellationToken,
) -> Result<()> {
    if !source.is_dir() {
        return Err(DomainError::IntegrityFailure {
            artifact: source.display().to_string(),
            reason: "legacy asset source is not a directory".into(),
        });
    }
    fs::create_dir_all(game_directory).map_err(io_error)?;
    let destination = game_directory.join("resources");
    let staging = game_directory.join(format!(".resources-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging).map_err(io_error)?;
    let result = (|| {
        let mut budget = CopyBudget::default();
        if destination.is_dir() {
            copy_tree(&destination, &staging, false, cancellation, &mut budget)?;
        }
        copy_tree(source, &staging, true, cancellation, &mut budget)?;
        fs::write(
            staging.join(".chelauncher-managed"),
            b"legacy Minecraft resources\n",
        )
        .map_err(io_error)?;
        replace_directory(&staging, &destination)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

#[derive(Debug, Default)]
struct CopyBudget {
    entries: usize,
    bytes: u64,
}

fn copy_tree(
    source: &Path,
    destination: &Path,
    overwrite: bool,
    cancellation: &CancellationToken,
    budget: &mut CopyBudget,
) -> Result<()> {
    for entry in fs::read_dir(source).map_err(io_error)? {
        if cancellation.is_cancelled() {
            return Err(DomainError::Conflict(
                "legacy resource preparation cancelled".into(),
            ));
        }
        let entry = entry.map_err(io_error)?;
        budget.entries += 1;
        if budget.entries > MAX_ENTRIES {
            return Err(limit_error("too many files"));
        }
        let file_type = entry.file_type().map_err(io_error)?;
        if file_type.is_symlink() {
            return Err(DomainError::IntegrityFailure {
                artifact: entry.path().display().to_string(),
                reason: "symbolic links are not allowed in legacy resources".into(),
            });
        }
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            fs::create_dir_all(&target).map_err(io_error)?;
            copy_tree(&entry.path(), &target, overwrite, cancellation, budget)?;
        } else if file_type.is_file() {
            let size = entry.metadata().map_err(io_error)?.len();
            budget.bytes = budget.bytes.saturating_add(size);
            if budget.bytes > MAX_BYTES {
                return Err(limit_error("files are too large"));
            }
            if target.exists() {
                if !overwrite {
                    continue;
                }
                fs::remove_file(&target).map_err(io_error)?;
            }
            if fs::hard_link(entry.path(), &target).is_err() {
                fs::copy(entry.path(), target).map_err(io_error)?;
            }
        }
    }
    Ok(())
}

fn replace_directory(staging: &Path, destination: &Path) -> Result<()> {
    let backup = destination.with_file_name(format!(".resources-backup-{}", Uuid::new_v4()));
    let had_existing = destination.exists();
    if had_existing {
        fs::rename(destination, &backup).map_err(io_error)?;
    }
    if let Err(error) = fs::rename(staging, destination) {
        if had_existing {
            let _ = fs::rename(&backup, destination);
        }
        return Err(io_error(error));
    }
    if had_existing {
        fs::remove_dir_all(backup).map_err(io_error)?;
    }
    Ok(())
}

fn limit_error(reason: &str) -> DomainError {
    DomainError::IntegrityFailure {
        artifact: "legacy Minecraft resources".into(),
        reason: reason.into(),
    }
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;

    #[tokio::test]
    async fn modern_quick_launch_creates_and_reuses_its_game_directory() {
        let temp = TempDir::new().unwrap();
        let game = temp.path().join("play/1.21.1/minecraft");
        let installation = MinecraftInstallation {
            version_id: "1.21.1".into(),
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
        };
        MinecraftInstanceAssetManager
            .prepare(&installation, &game, CancellationToken::new())
            .await
            .unwrap();
        assert!(game.is_dir());
        fs::write(game.join("options.txt"), b"keep").unwrap();
        MinecraftInstanceAssetManager
            .prepare(&installation, &game, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"keep");
    }

    #[test]
    fn prepares_legacy_resources_and_preserves_extra_files() {
        let temp = TempDir::new().unwrap();
        let source = temp.path().join("legacy");
        let game = temp.path().join("instance/minecraft");
        fs::create_dir_all(source.join("sound")).unwrap();
        fs::create_dir_all(game.join("resources/custom")).unwrap();
        fs::write(source.join("sound/click.ogg"), b"sound").unwrap();
        fs::write(game.join("resources/custom/keep.txt"), b"keep").unwrap();

        prepare_resources(&source, &game, &CancellationToken::new()).unwrap();

        assert_eq!(
            fs::read(game.join("resources/sound/click.ogg")).unwrap(),
            b"sound"
        );
        assert_eq!(
            fs::read(game.join("resources/custom/keep.txt")).unwrap(),
            b"keep"
        );
    }
}
