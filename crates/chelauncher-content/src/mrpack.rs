//! Modrinth pack v1. Only a fresh game directory is populated. No path, token,
//! launcher profile, or JVM arguments from the archive become launcher settings.
use super::{CurseForgeInstaller, io_error, local_jars, mod_metadata, validate_mod_filename};
use crate::ModrinthProvider;
use chelauncher_core::{ContentProvider, HashAlgorithm};
use chelauncher_domain::{
    DomainError, Result,
    instance::{
        INSTANCE_MANIFEST_VERSION, InstanceChangeSet, InstanceManifest, InstanceOrigin,
        InstanceOverrides, InstanceState, LoaderSpec, LoaderType, ModSource,
    },
};
use chelauncher_platform::hash::hash_file;
use chrono::Utc;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zip::ZipArchive;

#[path = "mrpack_export.rs"]
mod export;
pub use export::ExportReport;
#[path = "mrpack_download.rs"]
mod download;
#[path = "room.rs"]
mod room;
pub use room::{RoomMod, room_inventory, room_missing, validate_room};

const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_TOTAL: u64 = 8 * MAX_FILE;
const MAX_INDEX: u64 = 8 * 1024 * 1024;
const MAX_COUNT: usize = 32_768;
const INDEX: &str = "modrinth.index.json";
const LOADERS: [(&str, LoaderType); 4] = [
    ("fabric-loader", LoaderType::Fabric),
    ("quilt-loader", LoaderType::Quilt),
    ("forge", LoaderType::Forge),
    ("neoforge", LoaderType::NeoForge),
];

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    format_version: u32,
    game: String,
    version_id: String,
    name: String,
    files: Vec<Entry>,
    dependencies: BTreeMap<String, String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    path: String,
    hashes: Hashes,
    downloads: Vec<String>,
    file_size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    env: Option<Environment>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Environment {
    client: Side,
    server: Side,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Side {
    Required,
    Optional,
    Unsupported,
}

#[derive(Debug, Serialize, Deserialize)]
struct Hashes {
    sha1: String,
    sha512: String,
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Used directly with map_err on ZIP, path and JSON errors"
)]
fn invalid(reason: impl ToString) -> DomainError {
    DomainError::InvalidInput {
        field: "mrpack",
        reason: reason.to_string(),
    }
}

fn path_ok(value: &str) -> Result<()> {
    if value.is_empty()
        || value.len() > 1024
        || value.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
        || value.chars().any(char::is_control)
        || value.split('/').any(|p| {
            let stem = p
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            p.is_empty()
                || p.len() > 255
                || matches!(p, "." | "..")
                || p.ends_with(['.', ' '])
                || matches!(
                    stem.as_str(),
                    "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
                )
                || (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.chars().count() == 4
                    && stem.ends_with([
                        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³',
                    ])
        })
    {
        return Err(invalid(format!("Недопустимый путь в сборке: {value}")));
    }
    Ok(())
}

fn version_ok(v: &str) -> bool {
    !v.is_empty()
        && v.len() <= 128
        && !v.starts_with(['.', '-'])
        && !v.contains("..")
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+'))
        && path_ok(v).is_ok()
}

impl Index {
    fn validate(&self) -> Result<LoaderSpec> {
        if self.game != "minecraft"
            || self.format_version != 1
            || self.version_id.is_empty()
            || self.name.trim().is_empty()
            || self.name.len() > 512
            || self.files.len() > MAX_COUNT
        {
            return Err(invalid(
                "Поддерживаются сборки Minecraft в формате Modrinth v1.",
            ));
        }
        let mut loader = LoaderSpec::vanilla();
        if !self.dependencies.contains_key("minecraft") {
            return Err(invalid("В архиве отсутствует версия Minecraft."));
        }
        for (dep, version) in &self.dependencies {
            if !version_ok(version) {
                return Err(invalid("Некорректная версия игры или загрузчика."));
            }
            if dep == "minecraft" {
                continue;
            }
            let Some((_, kind)) = LOADERS.iter().find(|(name, _)| name == dep) else {
                return Err(invalid(format!("Неизвестный загрузчик: {dep}.")));
            };
            if loader.version.is_some() {
                return Err(invalid("В сборке указано несколько загрузчиков."));
            }
            loader = LoaderSpec {
                loader_type: *kind,
                version: Some(version.clone()),
            };
        }
        let mut seen = HashSet::new();
        let mut sum = 0u64;
        for f in &self.files {
            path_ok(&f.path)?;
            if !seen.insert(f.path.to_lowercase())
                || f.file_size > MAX_FILE
                || f.downloads.is_empty()
                || f.downloads.len() > 16
                || f.hashes.sha1.len() != 40
                || f.hashes.sha512.len() != 128
                || !f
                    .hashes
                    .sha1
                    .bytes()
                    .chain(f.hashes.sha512.bytes())
                    .all(|b| b.is_ascii_hexdigit())
            {
                return Err(invalid(format!(
                    "Проверьте размер, ссылки, контрольные суммы и уникальность пути «{}».",
                    f.path
                )));
            }
            sum += f.file_size;
            if sum > MAX_TOTAL {
                return Err(invalid("Сборка превышает лимит 8 ГБ."));
            }
        }
        Ok(loader)
    }
}

/// Validate the entire central directory before creating files. Read bounded
/// streams independently of the uncompressed sizes reported in the archive.
fn unpack(path: &Path, game: &Path) -> Result<(Index, LoaderSpec, HashSet<String>)> {
    let file = File::open(path).map_err(io_error)?;
    if file.metadata().map_err(io_error)?.len() > MAX_TOTAL {
        return Err(invalid("Архив слишком большой."));
    }
    let mut zip = ZipArchive::new(std::io::BufReader::new(file)).map_err(invalid)?;
    if zip.len() > MAX_COUNT {
        return Err(invalid("Слишком много файлов в архиве."));
    }
    let mut names = HashSet::new();
    let mut layers = [Vec::new(), Vec::new()];
    let mut total = 0;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(invalid)?;
        let name = f.name().strip_suffix('/').unwrap_or(f.name());
        path_ok(name)?;
        if !names.insert(name.to_lowercase()) || f.is_symlink() || f.size() > MAX_FILE {
            return Err(invalid(format!("Небезопасный элемент архива: {name}.")));
        }
        total += f.size();
        if total > MAX_TOTAL {
            return Err(invalid("Распакованная сборка больше 8 ГБ."));
        }
        if f.is_dir() {
            continue;
        }
        for (layer, prefix) in ["overrides/", "client-overrides/"].iter().enumerate() {
            if let Some(rel) = name.strip_prefix(prefix) {
                layers[layer].push((i, rel.to_owned()));
            }
        }
    }
    let mut json = Vec::new();
    zip.by_name(INDEX)
        .map_err(|_| invalid("В архиве нет modrinth.index.json."))?
        .take(MAX_INDEX + 1)
        .read_to_end(&mut json)
        .map_err(io_error)?;
    if json.len() as u64 > MAX_INDEX {
        return Err(invalid("Слишком большой индекс сборки."));
    }
    let index: Index = serde_json::from_slice(&json).map_err(invalid)?;
    let loader = index.validate()?;
    if total + index.files.iter().map(|f| f.file_size).sum::<u64>() > MAX_TOTAL {
        return Err(invalid("Размер содержимого превышает 8 ГБ."));
    }
    let mut overrides = HashSet::new();
    std::fs::create_dir_all(game).map_err(io_error)?;
    for layer in layers {
        for (i, name) in layer {
            let input = zip.by_index(i).map_err(invalid)?;
            let size = input.size();
            let dest = game.join(&name);
            std::fs::create_dir_all(dest.parent().ok_or_else(|| invalid("Нет каталога"))?)
                .map_err(io_error)?;
            let mut output = File::create(dest).map_err(io_error)?;
            if std::io::copy(&mut input.take(size + 1), &mut output).map_err(io_error)? != size {
                return Err(invalid("Размер файла в архиве изменился."));
            }
            overrides.insert(name.to_lowercase());
        }
    }
    Ok((index, loader, overrides))
}

impl CurseForgeInstaller {
    pub async fn install_modrinth_pack(
        &self,
        provider: &ModrinthProvider,
        project: &str,
        version: &str,
        optional: bool,
    ) -> Result<InstanceManifest> {
        let token = CancellationToken::new();
        let file = provider.file(project, version, token.clone()).await?;
        if !file.filename.to_lowercase().ends_with(".mrpack")
            || file.length > MAX_TOTAL
            || file.sha1.is_none()
        {
            return Err(invalid(
                "Для установки требуется проверенный архив .mrpack.",
            ));
        }
        let stage = self.stage()?;
        let path = stage.path().join("pack.mrpack");
        self.downloads
            .download(&provider.download_request(&file, path.clone())?, token)
            .await?;
        self.import_mrpack(path, optional).await
    }

    pub async fn import_mrpack(&self, path: PathBuf, optional: bool) -> Result<InstanceManifest> {
        let stage = self.stage()?;
        let prepared = stage.path().join("prepared");
        let game = prepared.join("minecraft");
        let root = game.clone();
        let (index, loader, overrides) = tokio::task::spawn_blocking(move || unpack(&path, &root))
            .await
            .map_err(|e| DomainError::Internal(e.to_string()))??;
        let now = Utc::now();
        let id = Uuid::new_v4();
        let mut instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id,
            display_name: index.name.trim().to_owned(),
            directory_name: format!("Modrinth-{id}"),
            created_at: now,
            updated_at: now,
            minecraft_version: index.dependencies["minecraft"].clone(),
            loader,
            origin: InstanceOrigin::Imported {
                format: "mrpack".into(),
            },
            icon: None,
            state: InstanceState::Ready,
            managed_mods: vec![],
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        instance.validate()?;
        let selected = index
            .files
            .iter()
            .filter(|f| {
                !overrides.contains(&f.path.to_lowercase())
                    && f.env.as_ref().is_none_or(|e| match e.client {
                        Side::Required => true,
                        Side::Optional => optional,
                        Side::Unsupported => false,
                    })
            })
            .collect::<Vec<_>>();
        let mut linked = HashMap::new();
        if !selected.is_empty() {
            let client = download::client()?;
            let jobs = selected
                .into_iter()
                .map(|entry| download::get(&client, &self.pack_transfers, entry, &game))
                .collect::<Vec<_>>();
            for (name, link) in stream::iter(jobs)
                .buffer_unordered(5)
                .try_collect::<Vec<_>>()
                .await?
            {
                if let Some(link) = link {
                    linked.insert(name.to_lowercase(), link);
                }
            }
        }
        import_records(&game, &mut instance, &linked).await?;
        self.repository
            .create_from_directory_atomic(&instance, &prepared)
            .await?;
        Ok(instance)
    }
}

async fn import_records(
    game: &Path,
    instance: &mut InstanceManifest,
    linked: &HashMap<String, (String, String)>,
) -> Result<()> {
    let dir = game.join("mods");
    if !dir.is_dir() {
        return Ok(());
    }
    let mut entries = tokio::fs::read_dir(dir).await.map_err(io_error)?;
    let mut metadata = HashMap::new();
    while let Some(file) = entries.next_entry().await.map_err(io_error)? {
        let name = file.file_name().to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().ends_with(".jar")
            || !file.file_type().await.map_err(io_error)?.is_file()
        {
            continue;
        }
        validate_mod_filename(&name)?;
        let path = file.path();
        let hash = hash_file(&path, &HashAlgorithm::Sha256).await?;
        let kind = instance.loader.loader_type;
        let jar = tokio::task::spawn_blocking(move || {
            mod_metadata::read_jar(&path, kind).unwrap_or_default()
        })
        .await
        .map_err(|e| DomainError::Internal(e.to_string()))?;
        let mut record = local_jars::local_record(name.clone(), &jar, hash, ModSource::Imported);
        if let Some((project, version)) = linked.get(&format!("mods/{name}").to_lowercase()) {
            record.modrinth_project_id = Some(project.clone());
            record.modrinth_version_id = Some(version.clone());
            record.source = ModSource::Modrinth;
        }
        metadata.insert(record.id, jar);
        instance.managed_mods.push(record);
    }
    instance
        .managed_mods
        .sort_by_cached_key(|m| m.filename.to_lowercase());
    local_jars::link_local(instance, &metadata);
    Ok(())
}
