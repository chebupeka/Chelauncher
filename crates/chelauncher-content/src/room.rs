//! Together receives fingerprints, never a path, URL, JVM option or executable
//! from another player. Existing matching files may be re-used locally.
//! Materialise a fresh client only after every requested file passes verification.
use super::super::{regular, server_plan};
use super::{
    CurseForgeInstaller, MAX_TOTAL, download, export, import_records, invalid, io_error,
    mod_metadata, validate_mod_filename,
};
use crate::{
    CurseForgeProvider, ModrinthProvider,
    modrinth::{ExportDownload, ExportLookup},
};
use chelauncher_core::{ContentProvider, DownloadRequest, ExpectedHash, HashAlgorithm};
use chelauncher_domain::{
    DomainError, Result,
    instance::{
        InstanceChangeSet, InstanceManifest, InstanceOrigin, InstanceOverrides, InstanceState,
        LoaderType, ModSource,
    },
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const COUNT: usize = 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RoomMod {
    pub name: String,
    pub size: u64,
    pub sha512: String,
    curse: Option<(u64, u64)>,
}

pub fn validate_room(files: &[RoomMod]) -> Result<()> {
    let mut ids = HashSet::new();
    let mut bytes = 0_u64;
    for file in files {
        bytes = bytes.saturating_add(file.size);
        if files.len() > COUNT
            || bytes > MAX_TOTAL
            || !(1..=512 * 1024 * 1024).contains(&file.size)
            || file.name.is_empty()
            || file.name.chars().count() > 100
            || file.name.chars().any(|c| {
                c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            || file.sha512.len() != 128
            || !file
                .sha512
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || !ids.insert(&file.sha512)
        {
            return Err(invalid("Некорректный список модов комнаты."));
        }
    }
    Ok(())
}

#[path = "room_libraries.rs"]
mod client;

pub fn room_inventory(dir: &Path, library: &Path, pack: &InstanceManifest) -> Result<Vec<RoomMod>> {
    let mut files = Vec::new();
    for item in client::select(dir, library, pack, false)? {
        let record = pack
            .managed_mods
            .iter()
            .find(|row| row.enabled && row.filename == item.jar.filename);
        let info = fs::symlink_metadata(&item.path).map_err(io_error)?;
        if !regular(&info) || !info.is_file() || info.len() > 512 * 1024 * 1024 {
            return Err(invalid("Проверьте размер и расположение мода."));
        }
        files.push(RoomMod {
            name: item.name().chars().take(100).collect(),
            size: info.len(),
            sha512: export::hashes(&item.path)?.sha512,
            curse: record.and_then(|m| m.project_id.zip(m.file_id)),
        });
    }
    validate_room(&files)?;
    Ok(files)
}

fn local(dir: &Path) -> Result<HashMap<String, PathBuf>> {
    let mut paths = HashMap::new();
    if !dir.try_exists().map_err(io_error)? {
        return Ok(paths);
    }
    let meta = fs::symlink_metadata(dir).map_err(io_error)?;
    if !meta.is_dir() || !regular(&meta) {
        return Err(invalid("Проверьте папку модов."));
    }
    for entry in fs::read_dir(dir).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
        {
            continue;
        }
        let info = fs::symlink_metadata(&path).map_err(io_error)?;
        if info.is_file() && regular(&info) && info.len() <= 512 * 1024 * 1024 {
            paths.insert(export::hashes(&path)?.sha512, path);
        }
    }
    Ok(paths)
}

pub fn room_missing(dir: &Path, required: &[RoomMod]) -> Result<Vec<RoomMod>> {
    validate_room(required)?;
    if required.is_empty() {
        return Ok(Vec::new());
    }
    let current = local(dir)?;
    Ok(required
        .iter()
        .filter(|f| !current.contains_key(&f.sha512))
        .cloned()
        .collect())
}

async fn request(
    file: &RoomMod,
    provider: Option<&CurseForgeProvider>,
    link: Option<&ExportDownload>,
    out: PathBuf,
) -> Result<DownloadRequest> {
    if let Some(download) = link {
        if file.size != download.size
            || download::identity(&download.url).is_none()
            || !download.url.path().to_ascii_lowercase().ends_with(".jar")
        {
            return Err(invalid("Сведения о файле Modrinth не совпадают."));
        }
        return Ok(DownloadRequest {
            destination: out,
            url: download.url.clone(),
            expected_size: Some(download.size),
            expected_hash: Some(ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: download.sha1.clone(),
            }),
            headers: std::collections::BTreeMap::new(),
            sensitive_header_names: vec![],
        });
    }
    if let (Some((project, id)), Some(curse)) = (file.curse, provider) {
        let info = curse
            .file(
                &project.to_string(),
                &id.to_string(),
                CancellationToken::new(),
            )
            .await?;
        if info.length != file.size {
            return Err(invalid("Сведения о файле CurseForge не совпадают."));
        }
        return curse.download_request(&info, out);
    }
    Err(DomainError::ManualActionRequired(format!(
        "«{}» нет в доступных каталогах. Попросите друга передать сборку в формате .mrpack.",
        file.name
    )))
}

fn validate_copy(folder: &Path, files: &[RoomMod], pack: &InstanceManifest) -> Result<()> {
    for file in files {
        let path = folder.join(filename(file));
        if export::hashes(&path)?.sha512 != file.sha512 {
            return Err(invalid(format!(
                "Файл «{}» отличается от версии хозяина.",
                file.name
            )));
        }
    }
    client::check(folder, pack, files.len())
}

fn filename(file: &RoomMod) -> String {
    format!("together-{}.jar", &file.sha512[..32])
}

fn empty_copy(source: &InstanceManifest) -> InstanceManifest {
    let mut copy = source.clone();
    let id = Uuid::new_v4();
    copy.id = id;
    copy.directory_name = format!("Together-{id}");
    copy.display_name = format!(
        "Together · {}",
        source
            .display_name
            .trim_start_matches("Together · ")
            .chars()
            .take(40)
            .collect::<String>()
            .trim()
    );
    copy.created_at = Utc::now();
    copy.updated_at = copy.created_at;
    copy.origin = InstanceOrigin::Imported {
        format: "together".into(),
    };
    copy.icon = None;
    copy.managed_mods.clear();
    copy.changes = InstanceChangeSet::default();
    copy.overrides = InstanceOverrides::default();
    copy.state = InstanceState::Ready;
    copy
}

impl CurseForgeInstaller {
    pub async fn install_room_copy(
        &self,
        provider: &ModrinthProvider,
        curse: Option<&CurseForgeProvider>,
        source: &InstanceManifest,
        files: Vec<RoomMod>,
    ) -> Result<InstanceManifest> {
        validate_room(&files)?;
        if files.is_empty() || source.loader.loader_type == LoaderType::Vanilla {
            return Err(invalid("Для этой сборки моды не нужны."));
        }
        let dir = self.mods_directory(source)?;
        let existing = tokio::task::spawn_blocking(move || local(&dir))
            .await
            .map_err(invalid)??;
        let missing: Vec<_> = files
            .iter()
            .filter(|f| !existing.contains_key(&f.sha512))
            .map(|f| f.sha512.clone())
            .collect();
        let links = match provider.export_links(ExportLookup::Hashes, &missing).await {
            Ok(v) => v,
            Err(_)
                if curse.is_some()
                    && files
                        .iter()
                        .filter(|f| missing.contains(&f.sha512))
                        .all(|f| f.curse.is_some()) =>
            {
                HashMap::new()
            }
            Err(e) => return Err(e),
        };
        let stage = self.stage()?;
        let prepared = stage.path().join("prepared");
        let game = prepared.join("minecraft");
        let dest = game.join("mods");
        tokio::fs::create_dir_all(&dest).await.map_err(io_error)?;
        let mut linked = HashMap::new();
        let mut seen = HashSet::new();
        for file in &files {
            let name = filename(file);
            validate_mod_filename(&name)?;
            if !seen.insert(name.clone()) {
                return Err(invalid("В списке есть одинаковые имена."));
            }
            let output = dest.join(&name);
            if let Some(path) = existing.get(&file.sha512) {
                tokio::fs::copy(path, &output).await.map_err(io_error)?;
            } else {
                let link = links.get(&file.sha512);
                let req = request(file, curse, link, output).await?;
                if let Some(identity) = link.and_then(|item| download::identity(&item.url)) {
                    linked.insert(format!("mods/{name}"), identity);
                }
                self.downloads
                    .download(&req, CancellationToken::new())
                    .await?;
            }
        }
        let mut copy = empty_copy(source);
        let check = copy.clone();
        let entries = files.clone();
        tokio::task::spawn_blocking(move || validate_copy(&dest, &entries, &check))
            .await
            .map_err(invalid)??;
        import_records(&game, &mut copy, &linked).await?;
        for entry in &mut copy.managed_mods {
            if let Some(item) = files.iter().find(|f| filename(f) == entry.filename)
                && !existing.contains_key(&item.sha512)
                && !links.contains_key(&item.sha512)
                && let Some((project, version)) = item.curse
            {
                entry.project_id = Some(project);
                entry.file_id = Some(version);
                entry.source = ModSource::CurseForge;
            }
        }
        copy.validate()?;
        self.repository
            .create_from_directory_atomic(&copy, &prepared)
            .await?;
        Ok(copy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_bytes_not_names() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("library.jar");
        fs::write(&file, b"abcd").unwrap();
        let item = RoomMod {
            name: "library".into(),
            size: 4,
            sha512: export::hashes(&file).unwrap().sha512,
            curse: None,
        };
        let files = vec![item.clone()];
        fs::rename(&file, folder.path().join("renamed.jar")).unwrap();
        assert!(room_missing(folder.path(), &files).unwrap().is_empty());
        fs::write(folder.path().join("renamed.jar"), b"abce").unwrap();
        assert_eq!(room_missing(folder.path(), &files).unwrap().len(), 1);
        assert!(validate_room(&[item.clone(), item.clone()]).is_err());
        assert!(
            validate_room(&[RoomMod {
                sha512: "wrong".into(),
                ..item
            }])
            .is_err()
        );
    }
}
