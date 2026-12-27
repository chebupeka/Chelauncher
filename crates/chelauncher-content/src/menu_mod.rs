//! Chelauncher Menu, the launcher's own mod that gives a modded game's main menu its themes.
//! The jars are built from mods/chelauncher-menu and ship inside the launcher.

use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
};

use chelauncher_domain::{DomainError, Result, instance::LoaderType};

use super::{io_error, manage::DISABLED_SUFFIX};

const OWN_PREFIX: &str = "chelauncher-menu-";

struct Build {
    minecraft_version: &'static str,
    loaders: &'static [LoaderType],
    filename: &'static str,
    parts: [&'static [u8]; 3],
}

const ART: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/menu-assets"));

const BUILDS: &[Build] = &[
    Build {
        minecraft_version: "1.20.1",
        loaders: &[LoaderType::Fabric, LoaderType::Quilt],
        filename: env!("MENU_FABRIC"),
        parts: [
            include_bytes!(concat!(env!("OUT_DIR"), "/menu-fabric-head")),
            ART,
            include_bytes!(concat!(env!("OUT_DIR"), "/menu-fabric-tail")),
        ],
    },
    Build {
        minecraft_version: "1.20.1",
        // NeoForge for 1.20.1 still loads Forge mods.
        loaders: &[LoaderType::Forge, LoaderType::NeoForge],
        filename: env!("MENU_FORGE"),
        parts: [
            include_bytes!(concat!(env!("OUT_DIR"), "/menu-forge-head")),
            ART,
            include_bytes!(concat!(env!("OUT_DIR"), "/menu-forge-tail")),
        ],
    },
];

fn build_for(minecraft_version: &str, loader: LoaderType) -> Option<&'static Build> {
    BUILDS.iter().find(|build| {
        build.minecraft_version == minecraft_version && build.loaders.contains(&loader)
    })
}

/// Puts the menu mod built for this game into its mods and takes out copies built for
/// another one. A copy the player switched off stays off, even across a mod update.
pub async fn ensure_menu_mod(
    game_directory: &Path,
    minecraft_version: &str,
    loader: LoaderType,
) -> Result<()> {
    let mods = game_directory.join("mods");
    let wanted = build_for(minecraft_version, loader);
    tokio::task::spawn_blocking(move || place(&mods, wanted))
        .await
        .map_err(|error| DomainError::Io(error.to_string()))?
        .map_err(io_error)
}

fn place(mods: &Path, wanted: Option<&Build>) -> io::Result<()> {
    let copies = own_copies(mods)?;
    let mut keep = None;
    if let Some(build) = wanted {
        let disabled = format!("{}{DISABLED_SUFFIX}", build.filename);
        let switched_off = copies.contains(&disabled)
            || (!copies.is_empty() && copies.iter().all(|name| name.ends_with(DISABLED_SUFFIX)));
        let name = if switched_off {
            disabled
        } else {
            build.filename.to_owned()
        };
        let destination = mods.join(&name);
        if !copies.contains(&name) || !matches_bundle(&destination, build)? {
            fs::create_dir_all(mods)?;
            // Stream the original ZIP records. No extra in-memory copy or temporary asset jar.
            let mut staged = tempfile::NamedTempFile::new_in(mods)?;
            for part in build.parts {
                staged.write_all(part)?;
            }
            staged.persist(&destination).map_err(|error| error.error)?;
        }
        keep = Some(name);
    }
    for name in copies {
        if keep.as_ref() != Some(&name) {
            fs::remove_file(mods.join(name))?;
        }
    }
    Ok(())
}

fn matches_bundle(file: &Path, build: &Build) -> io::Result<bool> {
    let mut file = fs::File::open(file)?;
    if file.metadata()?.len()
        != build
            .parts
            .iter()
            .map(|part| part.len() as u64)
            .sum::<u64>()
    {
        return Ok(false);
    }
    let mut buffer = vec![0; 128 * 1024];
    for chunk in build.parts.iter().flat_map(|part| part.chunks(128 * 1024)) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

// Only our versioned builds. Leave similarly named add-ons and custom jars alone.
fn bundled_name(name: &str) -> bool {
    let jar = name.strip_suffix(DISABLED_SUFFIX).unwrap_or(name);
    let Some(stem) = jar
        .strip_prefix(OWN_PREFIX)
        .and_then(|s| s.strip_suffix(".jar"))
    else {
        return false;
    };
    let mut parts = stem.split('-');
    let version = |s: &str| {
        s.split('.').count() == 3
            && s.split('.')
                .all(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
    };
    matches!(parts.next(), Some("forge" | "fabric"))
        && parts.next().is_some_and(version)
        && parts.next().is_some_and(version)
        && parts.next().is_none()
}

fn own_copies(mods: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(mods) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut copies = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if bundled_name(&name) && entry.file_type()?.is_file() {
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
            Some("chelauncher-menu-fabric-1.20.1-0.2.0.jar")
        );
        assert_eq!(
            name("1.20.1", LoaderType::NeoForge),
            Some("chelauncher-menu-forge-1.20.1-0.2.0.jar")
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
        let fabric = "chelauncher-menu-fabric-1.20.1-0.2.0.jar";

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
    fn upgrade_preserves_the_disabled_state_and_repairs_same_length_damage() {
        let temp = tempfile::tempdir().unwrap();
        let mods = temp.path();
        let old = mods.join("chelauncher-menu-forge-1.20.1-0.1.0.jar.disabled");
        let custom = mods.join("chelauncher-menu-extra-effects.jar");
        fs::write(&old, b"old").unwrap();
        fs::write(&custom, b"extra").unwrap();
        let build = Build {
            minecraft_version: "1.20.1",
            loaders: &[LoaderType::Forge],
            filename: "chelauncher-menu-forge-1.20.1-0.2.0.jar",
            parts: [b"cu", b"rre", b"nt"],
        };
        let disabled = mods.join(format!("{}.disabled", build.filename));
        let enabled = mods.join(build.filename);
        place(mods, Some(&build)).unwrap();
        assert!(!old.exists() && !enabled.exists());
        assert_eq!(fs::read(&disabled).unwrap(), b"current");
        fs::rename(&disabled, &enabled).unwrap();
        fs::write(&enabled, b"corrupt").unwrap();
        place(mods, Some(&build)).unwrap();
        assert_eq!(fs::read(&enabled).unwrap(), b"current");
        assert_eq!(fs::read(&custom).unwrap(), b"extra");
    }

    #[test]
    fn bundled_menu_matches_both_jars_and_has_every_scene() {
        let temp = tempfile::tempdir().unwrap();
        for build in BUILDS {
            place(temp.path(), Some(build)).unwrap();
            let installed = temp.path().join(build.filename);
            let original = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("menu-mod")
                .join(build.filename);
            assert!(matches_bundle(&original, build).unwrap());
            assert!(matches_bundle(&installed, build).unwrap());
            let mut jar = zip::ZipArchive::new(fs::File::open(installed).unwrap()).unwrap();
            let assets = "assets/chelauncher_menu";
            let mut data = String::new();
            jar.by_name(&format!("{assets}/animation.json"))
                .unwrap()
                .read_to_string(&mut data)
                .unwrap();
            let config: serde_json::Value = serde_json::from_str(&data).unwrap();
            let scenes = config["scenes"].as_object().unwrap();
            assert_eq!(scenes.len(), 9);
            for name in scenes.keys() {
                let mut magic = [0; 4];
                jar.by_name(&format!("{assets}/models/{name}.mesh"))
                    .unwrap()
                    .read_exact(&mut magic)
                    .unwrap();
                assert_eq!(&magic, b"CM04");
                for folder in ["scenes", "titles"] {
                    assert!(
                        jar.by_name(&format!("{assets}/textures/gui/{folder}/{name}.png"))
                            .unwrap()
                            .size()
                            > 0
                    );
                }
            }
            for name in config["sheets"]
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .chain(["controls"])
            {
                assert!(
                    jar.by_name(&format!("{assets}/textures/gui/motion/{name}.png"))
                        .is_ok()
                );
            }
            for mat in [
                "flow", "stone", "lake", "magma", "plasma", "neptune", "rings",
            ] {
                assert!(
                    jar.by_name(&format!("{assets}/textures/gui/materials/{mat}.png"))
                        .is_ok()
                );
            }
            if build.loaders.contains(&LoaderType::Forge) {
                let mut manifest = String::new();
                jar.by_name("META-INF/MANIFEST.MF")
                    .unwrap()
                    .read_to_string(&mut manifest)
                    .unwrap();
                let manifest = manifest.replace("\r\n ", "");
                assert!(manifest.contains("chelauncher_menu.mixins.json"));
                assert!(manifest.contains("chelauncher_menu.forge.mixins.json"));
            } else {
                assert!(jar.by_name("fabric.mod.json").is_ok());
            }
        }
        assert!(!ART.is_empty());
    }
}
