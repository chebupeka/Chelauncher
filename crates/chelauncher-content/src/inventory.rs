//! Local display information for the mod library. No network or pack mutations.
use std::{
    collections::HashMap,
    io::{BufReader, Read, Seek},
    path::Path,
    sync::{Arc, Mutex},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use chelauncher_domain::{DomainError, Result, instance::LoaderType};
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;
use zip::ZipArchive;

use super::{
    CurseForgeInstaller, io_error,
    manage::DISABLED_SUFFIX,
    mod_metadata::{self, JarMetadataCache, MAX_METADATA_BYTES, Relation, read_entry, read_json},
};

const MAX_LOGO_BYTES: u64 = 512 * 1024;
const MAX_INVENTORY_BYTES: usize = 16 * 1024 * 1024;

// Keep logos for only the most recently viewed pack. The metadata cache
// returns the same Arc while the file path, loader, size and mtime match.
#[derive(Clone, Default)]
pub(super) struct LogoCache(Arc<Mutex<HashMap<String, CachedLogo>>>);

struct CachedLogo {
    metadata: Arc<mod_metadata::JarMetadata>,
    bytes: usize,
    url: Option<String>,
}

/// Kept out of the persistent manifest. In particular it never contains a filesystem URL.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModPreview {
    pub size_bytes: Option<u64>,
    pub filename: String,
    pub enabled: bool,
    pub name: Option<String>,
    pub version: Option<String>,
    pub mod_ids: Vec<String>,
    pub provides: Vec<String>,
    pub requires: Vec<String>,
    pub icon_url: Option<String>,
}

impl CurseForgeInstaller {
    pub async fn mod_inventory(&self, instance_id: Uuid) -> Result<Vec<ModPreview>> {
        let instance = self.managed_instance(instance_id).await?;
        let directory = self.mods_directory(&instance)?;
        let cache = self.jar_metadata.clone();
        let loader = instance.loader.loader_type;
        let logos = self.mod_logos.clone();
        tokio::task::spawn_blocking(move || previews(&directory, loader, &cache, &logos))
            .await
            .map_err(|error| DomainError::Internal(error.to_string()))?
            .map_err(io_error)
    }
}

fn previews(
    directory: &Path,
    loader: LoaderType,
    cache: &JarMetadataCache,
    logos: &LogoCache,
) -> std::io::Result<Vec<ModPreview>> {
    let jars = mod_metadata::scan_mods(directory, loader, cache)?;
    let mut previous = std::mem::take(
        &mut *logos
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
    let mut current = HashMap::with_capacity(jars.len());
    let mut budget = MAX_INVENTORY_BYTES;
    let mut entries = Vec::with_capacity(jars.len());
    for jar in jars {
        let lower = jar.filename.to_ascii_lowercase();
        if lower.starts_with("chelauncher-menu-")
            || lower.starts_with("chelauncher-customskinloader")
        {
            continue;
        }
        let metadata = &jar.metadata;
        let head = metadata.mods.first();
        let file = if jar.enabled {
            directory.join(&jar.filename)
        } else {
            directory.join(format!("{}{DISABLED_SUFFIX}", jar.filename))
        };
        let icon_url = if let Some(cached) = previous.remove(&lower)
            && Arc::ptr_eq(&cached.metadata, metadata)
            && cached.bytes <= budget
        {
            budget -= cached.bytes;
            let url = cached.url.clone();
            current.insert(lower, cached);
            url
        } else if budget > 0 {
            let before = budget;
            let url = logo(
                &file,
                loader,
                head.map(|item| item.id.as_str()),
                &mut budget,
            );
            // A missing image near the limit might have been skipped for lack of space.
            if url.is_some() || u64::try_from(budget).is_ok_and(|n| n >= MAX_LOGO_BYTES) {
                current.insert(
                    lower,
                    CachedLogo {
                        metadata: metadata.clone(),
                        bytes: before - budget,
                        url: url.clone(),
                    },
                );
            }
            url
        } else {
            None
        };
        entries.push(ModPreview {
            size_bytes: std::fs::metadata(&file).ok().map(|m| m.len()),
            filename: jar.filename,
            enabled: jar.enabled,
            name: head.and_then(|m| m.name.clone()),
            version: head.and_then(|m| m.version.clone()),
            mod_ids: metadata.mods.iter().map(|m| m.id.clone()).collect(),
            provides: metadata.bundled.iter().map(|m| m.id.clone()).collect(),
            requires: metadata
                .requirements
                .iter()
                .filter(|r| r.relation == Relation::Depends)
                .map(|r| r.id.clone())
                .collect(),
            icon_url,
        });
    }
    *logos
        .0
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = current;
    entries.sort_by(|a, b| a.filename.cmp(&b.filename));
    Ok(entries)
}

fn logo(file: &Path, loader: LoaderType, id: Option<&str>, budget: &mut usize) -> Option<String> {
    if !file.symlink_metadata().ok()?.is_file() {
        return None;
    }
    let mut archive = ZipArchive::new(BufReader::new(std::fs::File::open(file).ok()?)).ok()?;
    let mut paths = Vec::new();
    if let Some(declared) = declared_logo(&mut archive, loader) {
        paths.push(declared);
    }
    if let Some(id) = id {
        paths.push(format!("assets/{id}/icon.png"));
        paths.push(format!("assets/{id}/logo.png"));
    }
    paths.push("icon.png".into());
    paths.push("logo.png".into());
    for path in paths {
        // Look up an entry only in this archive. Never interpret a mod's path as a URL.
        let name = path.trim_start_matches('/');
        if name.contains(['\\', ':']) || name.split('/').any(|part| part == "..") {
            continue;
        }
        let Some(bytes) = read_entry(&mut archive, name, MAX_LOGO_BYTES) else {
            continue;
        };
        if bytes.len() > *budget || !valid_png(&bytes) {
            continue;
        }
        *budget -= bytes.len();
        return Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
    }
    None
}

fn valid_png(bytes: &[u8]) -> bool {
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") || bytes.len() < 33 {
        return false;
    }
    bytes[16..24].chunks_exact(4).all(|n| {
        let side = u32::from_be_bytes([n[0], n[1], n[2], n[3]]);
        (1..=2048).contains(&side)
    })
}

fn declared_logo<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    loader: LoaderType,
) -> Option<String> {
    if loader == LoaderType::Quilt
        && let Some(icon) = read_json(archive, "quilt.mod.json")
            .and_then(|v| icon_path(v.pointer("/quilt_loader/metadata/icon")?))
    {
        return Some(icon);
    }
    if matches!(loader, LoaderType::Quilt | LoaderType::Fabric) {
        return icon_path(read_json(archive, "fabric.mod.json")?.get("icon")?);
    }
    let mut entries = vec!["META-INF/mods.toml"];
    if loader == LoaderType::NeoForge {
        entries.insert(0, "META-INF/neoforge.mods.toml");
    }
    entries.into_iter().find_map(|path| {
        let raw = read_entry(archive, path, MAX_METADATA_BYTES)?;
        let table = std::str::from_utf8(&raw)
            .ok()?
            .trim_start_matches('\u{feff}')
            .parse::<toml::Table>()
            .ok()?;
        let logo = table
            .get("mods")?
            .as_array()?
            .iter()
            .find_map(|entry| entry.get("logoFile")?.as_str())?;
        Some(logo.to_owned())
    })
}

fn icon_path(value: &Value) -> Option<String> {
    if let Some(path) = value.as_str() {
        return Some(path.to_owned());
    }
    // Prefer a small source that is sharp at 2x scaling, or the largest available.
    value
        .as_object()?
        .iter()
        .filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
        .min_by_key(|(size, _)| (*size < 96, size.abs_diff(96)))
        .map(|(_, path)| path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::Write};
    use zip::write::SimpleFileOptions;

    #[test]
    fn reads_local_icons_and_versions_even_when_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.jar.disabled");
        let mut jar = zip::ZipWriter::new(File::create(&file).unwrap());
        jar.start_file("fabric.mod.json", SimpleFileOptions::default())
            .unwrap();
        jar.write_all(br#"{"schemaVersion":1,"id":"example","name":"Example","version":"2.1","icon":{"16":"a.png","128":"b.png"},"depends":{"lib":"*"},"provides":["alias"]}"#).unwrap();
        jar.start_file("b.png", SimpleFileOptions::default())
            .unwrap();
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap();
        jar.write_all(&png).unwrap();
        jar.finish().unwrap();
        let metadata = JarMetadataCache::default();
        let logos = LogoCache::default();
        let items = previews(dir.path(), LoaderType::Fabric, &metadata, &logos).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].filename, "test.jar");
        assert!(!items[0].enabled);
        assert_eq!(items[0].version.as_deref(), Some("2.1"));
        assert_eq!(items[0].mod_ids, ["example"]);
        assert_eq!(items[0].provides, ["alias"]);
        assert_eq!(items[0].requires, ["lib"]);
        assert_eq!(
            items[0].icon_url,
            Some(format!("data:image/png;base64,{}", STANDARD.encode(png)))
        );
        assert!(logo(&file, LoaderType::Fabric, None, &mut 1).is_none());
        let again = previews(dir.path(), LoaderType::Fabric, &metadata, &logos).unwrap();
        assert_eq!(again[0].icon_url, items[0].icon_url);
        // Replacing a file in place invalidates its old version and image together.
        let mut jar = zip::ZipWriter::new(File::create(&file).unwrap());
        jar.start_file("fabric.mod.json", SimpleFileOptions::default())
            .unwrap();
        jar.write_all(br#"{"schemaVersion":1,"id":"example","version":"2.2"}"#)
            .unwrap();
        drop(jar.finish().unwrap());
        let changed = previews(dir.path(), LoaderType::Fabric, &metadata, &logos).unwrap();
        assert_eq!(changed[0].version.as_deref(), Some("2.2"));
        assert!(changed[0].icon_url.is_none());
    }

    #[test]
    fn rejects_non_images_and_unbounded_dimensions() {
        assert!(!valid_png(b"<svg/>"));
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        header.extend_from_slice(&u32::MAX.to_be_bytes());
        header.extend_from_slice(&[0; 20]);
        assert!(!valid_png(&header));
    }

    #[test]
    #[ignore = "set CHELAUNCHER_TEST_MODS to an installed Fabric mods directory for a read-only check"]
    fn inspect_local_fabric_library() {
        let path = std::env::var_os("CHELAUNCHER_TEST_MODS").unwrap();
        let metadata = JarMetadataCache::default();
        let logos = LogoCache::default();
        let scan = || previews(Path::new(&path), LoaderType::Fabric, &metadata, &logos).unwrap();
        let start = std::time::Instant::now();
        let entries = scan();
        let first = start.elapsed();
        let start = std::time::Instant::now();
        let repeat = scan();
        println!(
            "Initial read {first:?}, repeated read {:?}",
            start.elapsed()
        );
        assert_eq!(
            serde_json::to_value(&entries).unwrap(),
            serde_json::to_value(&repeat).unwrap()
        );
        assert!(!entries.is_empty());
        println!(
            "{} mods, {} local icons",
            entries.len(),
            entries.iter().filter(|v| v.icon_url.is_some()).count()
        );
        if let Some(output) = std::env::var_os("CHELAUNCHER_TEST_PREVIEWS") {
            let file = File::create_new(output).unwrap();
            serde_json::to_writer(file, &entries).unwrap();
        }
    }
}
