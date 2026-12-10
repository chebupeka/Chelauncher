//! Chelauncher Menu, the launcher's own mod that gives a modded game's main menu its themes.
//! The jars are built from mods/chelauncher-menu and ship inside the launcher.

use std::path::Path;

use chelauncher_domain::{Result, instance::LoaderType};

use super::{io_error, manage::DISABLED_SUFFIX};

/// Every copy the launcher brings starts with this, so any other jar is the player's.
const OWN_PREFIX: &str = "chelauncher-menu-";

struct Build {
    minecraft_version: &'static str,
    loaders: &'static [LoaderType],
    filename: &'static str,
    bytes: &'static [u8],
}

const BUILDS: &[Build] = &[
    Build {
        minecraft_version: "1.20.1",
        loaders: &[LoaderType::Fabric, LoaderType::Quilt],
        filename: "chelauncher-menu-fabric-1.20.1-0.1.0.jar",
        bytes: include_bytes!("../menu-mod/chelauncher-menu-fabric-1.20.1-0.1.0.jar"),
    },
    Build {
        minecraft_version: "1.20.1",
        // NeoForge for 1.20.1 still loads Forge mods.
        loaders: &[LoaderType::Forge, LoaderType::NeoForge],
        filename: "chelauncher-menu-forge-1.20.1-0.1.0.jar",
        bytes: include_bytes!("../menu-mod/chelauncher-menu-forge-1.20.1-0.1.0.jar"),
    },
];

fn build_for(minecraft_version: &str, loader: LoaderType) -> Option<&'static Build> {
    BUILDS.iter().find(|build| {
        build.minecraft_version == minecraft_version && build.loaders.contains(&loader)
    })
}

/// Puts the menu mod built for this game into its mods and takes out copies built for
/// another one. A copy the player switched off stays off; a game without a build is left alone.
pub async fn ensure_menu_mod(
    game_directory: &Path,
    minecraft_version: &str,
    loader: LoaderType,
) -> Result<()> {
    place(
        &game_directory.join("mods"),
        build_for(minecraft_version, loader),
    )
    .await
}

async fn place(mods: &Path, wanted: Option<&Build>) -> Result<()> {
    let mut present = false;
    let mut switched_off = false;
    for name in own_copies(mods).await? {
        match wanted {
            Some(build) if name == build.filename => present = true,
            Some(build) if name == format!("{}{DISABLED_SUFFIX}", build.filename) => {
                switched_off = true;
            }
            _ => tokio::fs::remove_file(mods.join(&name))
                .await
                .map_err(io_error)?,
        }
    }
    let Some(build) = wanted else {
        return Ok(());
    };
    let destination = mods.join(build.filename);
    if switched_off
        || present
            && tokio::fs::metadata(&destination)
                .await
                .is_ok_and(|file| file.len() == build.bytes.len() as u64)
    {
        return Ok(());
    }
    tokio::fs::create_dir_all(mods).await.map_err(io_error)?;
    // A half-written jar would stop the loader, so the game only ever sees a whole one.
    let partial = mods.join(format!("{}.part", build.filename));
    tokio::fs::write(&partial, build.bytes)
        .await
        .map_err(io_error)?;
    tokio::fs::rename(&partial, &destination)
        .await
        .map_err(io_error)
}

/// The launcher's copies in a mods folder, switched off ones included.
#[allow(clippy::case_sensitive_file_extension_comparisons)] // The launcher names its copies itself.
async fn own_copies(mods: &Path) -> Result<Vec<String>> {
    let mut entries = match tokio::fs::read_dir(mods).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error(error)),
    };
    let mut copies = Vec::new();
    while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(OWN_PREFIX)
            && (name.ends_with(".jar") || name.ends_with(&format!(".jar{DISABLED_SUFFIX}")))
        {
            copies.push(name);
        }
    }
    Ok(copies)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_build_for_each_loader() {
        let name = |version, loader| build_for(version, loader).map(|build| build.filename);
        assert_eq!(
            name("1.20.1", LoaderType::Quilt),
            Some("chelauncher-menu-fabric-1.20.1-0.1.0.jar")
        );
        assert_eq!(
            name("1.20.1", LoaderType::NeoForge),
            Some("chelauncher-menu-forge-1.20.1-0.1.0.jar")
        );
        assert_eq!(name("1.20.1", LoaderType::Vanilla), None);
        assert_eq!(name("1.21.1", LoaderType::Fabric), None);
    }

    #[tokio::test]
    async fn keeps_one_current_copy_and_respects_a_switched_off_one() {
        let temp = tempfile::tempdir().unwrap();
        let mods = temp.path().join("mods");
        let names = || {
            let mut names = std::fs::read_dir(&mods)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            names.sort();
            names
        };
        let fabric = "chelauncher-menu-fabric-1.20.1-0.1.0.jar";

        ensure_menu_mod(temp.path(), "1.20.1", LoaderType::Fabric)
            .await
            .unwrap();
        assert_eq!(names(), [fabric]);

        // An older build goes, the player's own mods stay.
        std::fs::write(
            mods.join("chelauncher-menu-fabric-1.20.1-0.0.9.jar"),
            b"old",
        )
        .unwrap();
        std::fs::write(mods.join("sodium-fabric-0.5.11.jar"), b"jar").unwrap();
        ensure_menu_mod(temp.path(), "1.20.1", LoaderType::Fabric)
            .await
            .unwrap();
        assert_eq!(names(), [fabric, "sodium-fabric-0.5.11.jar"]);

        std::fs::rename(mods.join(fabric), mods.join(format!("{fabric}.disabled"))).unwrap();
        ensure_menu_mod(temp.path(), "1.20.1", LoaderType::Fabric)
            .await
            .unwrap();
        assert_eq!(
            names(),
            [
                format!("{fabric}.disabled").as_str(),
                "sodium-fabric-0.5.11.jar"
            ]
        );

        // A version without a build loses the launcher's copies.
        ensure_menu_mod(temp.path(), "1.21.1", LoaderType::Fabric)
            .await
            .unwrap();
        assert_eq!(names(), ["sodium-fabric-0.5.11.jar"]);
    }

    #[test]
    fn every_build_is_a_jar() {
        for build in BUILDS {
            assert!(build.bytes.starts_with(b"PK"), "{}", build.filename);
        }
    }
}
