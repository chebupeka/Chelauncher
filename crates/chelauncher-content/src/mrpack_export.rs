use super::super::{CurseForgeInstaller, io_error, regular, validate_mod_filename};
use super::{
    Entry, Hashes, INDEX, Index, LOADERS, MAX_COUNT, MAX_FILE, MAX_INDEX, MAX_TOTAL, invalid,
    path_ok,
};
use crate::ModrinthProvider;
use crate::modrinth::{ExportDownload, ExportLookup};
use chelauncher_domain::{DomainError, Result, instance::InstanceManifest};
use serde::Serialize;
use sha1::{Digest as _, Sha1};
use sha2::{Digest, Sha512};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zip::{ZipWriter, write::SimpleFileOptions};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportReport {
    pub path: PathBuf,
    pub linked: usize,
    pub included: usize,
    pub settings: usize,
}

impl CurseForgeInstaller {
    pub async fn export_mrpack(
        &self,
        provider: &ModrinthProvider,
        id: Uuid,
        path: PathBuf,
        include_local: bool,
        settings: bool,
        lookup: ExportLookup,
    ) -> Result<ExportReport> {
        let instance = self
            .repository
            .get(id)
            .await?
            .ok_or_else(|| DomainError::NotFound {
                entity: "instance",
                id: id.to_string(),
            })?;
        instance.validate()?;
        let root = self
            .mods_directory(&instance)?
            .parent()
            .ok_or_else(|| invalid("Не найдена папка игры."))?
            .to_path_buf();
        let mut keys: Vec<String> = match lookup {
            ExportLookup::Offline => vec![],
            ExportLookup::Versions => instance
                .managed_mods
                .iter()
                .filter(|m| m.enabled)
                .filter_map(|m| m.modrinth_version_id.clone())
                .collect(),
            ExportLookup::Hashes => {
                let mods = root.join("mods");
                tokio::task::spawn_blocking(move || {
                    export_jars(&mods)?
                        .into_iter()
                        .map(|(path, _, _)| hashes(&path).map(|h| h.sha512))
                        .collect::<Result<Vec<_>>>()
                })
                .await
                .map_err(|e| DomainError::Internal(e.to_string()))??
            }
        };
        keys.sort();
        keys.dedup();
        let links = match provider.export_links(lookup, &keys).await {
            Ok(links) => links,
            Err(_) if include_local => HashMap::new(),
            Err(e) => return Err(e),
        };
        tokio::task::spawn_blocking(move || {
            write_pack(&instance, &root, &path, &links, include_local, settings)
        })
        .await
        .map_err(|e| DomainError::Internal(e.to_string()))?
    }
}

fn export_jars(mods: &Path) -> Result<Vec<(PathBuf, String, u64)>> {
    if !mods.try_exists().map_err(io_error)? {
        return Ok(vec![]);
    }
    real_directory(mods)?;
    let (mut count, mut size) = (1, 0);
    let mut list = vec![];
    for entry in std::fs::read_dir(mods).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("Некорректное имя JAR."))?;
        let lower = name.to_ascii_lowercase();
        if !Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            || lower.starts_with("chelauncher-menu-")
            || lower.starts_with("chelauncher-customskinloader")
        {
            continue;
        }
        let info = std::fs::symlink_metadata(entry.path()).map_err(io_error)?;
        if !info.is_file() || !regular(&info) {
            return Err(invalid("Ссылки на JAR не поддерживаются."));
        }
        validate_mod_filename(&name)?;
        path_ok(&format!("mods/{name}"))?;
        let len = info.len();
        reserve(&mut count, &mut size, len)?;
        list.push((entry.path(), name, len));
    }
    list.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(list)
}

fn pack_index(instance: &InstanceManifest) -> Result<Index> {
    let mut dependencies =
        BTreeMap::from([("minecraft".to_owned(), instance.minecraft_version.clone())]);
    if let Some(version) = &instance.loader.version {
        let (key, _) = LOADERS
            .iter()
            .find(|(_, kind)| *kind == instance.loader.loader_type)
            .ok_or_else(|| invalid("Неизвестный загрузчик."))?;
        dependencies.insert((*key).to_owned(), version.clone());
    }
    Ok(Index {
        format_version: 1,
        game: "minecraft".into(),
        version_id: Uuid::new_v4().to_string(),
        name: instance.display_name.clone(),
        dependencies,
        files: Vec::new(),
    })
}

fn write_pack(
    instance: &InstanceManifest,
    root: &Path,
    path: &Path,
    links: &HashMap<String, ExportDownload>,
    include_local: bool,
    settings: bool,
) -> Result<ExportReport> {
    if !path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case("mrpack"))
    {
        return Err(invalid("Сохраните файл с расширением .mrpack."));
    }
    let mut index = pack_index(instance)?;
    let mut report = ExportReport {
        path: path.to_path_buf(),
        linked: 0,
        included: 0,
        settings: 0,
    };
    let temp = tempfile::NamedTempFile::new_in(
        path.parent().ok_or_else(|| invalid("Некорректный путь."))?,
    )
    .map_err(io_error)?;
    let mut writer = ZipWriter::new(temp);
    let mut size = 0;
    let mut count = 1;
    let mods = root.join("mods");
    let mut unresolved = Vec::new();
    for (path, name, len) in export_jars(&mods)? {
        let relative = format!("mods/{name}");
        reserve(&mut count, &mut size, len)?;
        if !links.is_empty() {
            // Check the bytes being exported against both provider digests, including
            // when a local file has changed since the optional hash lookup.
            let hashes = hashes(&path)?;
            if let Some(file) = links.get(&hashes.sha512)
                && file.size == len
                && file.sha1.eq_ignore_ascii_case(&hashes.sha1)
            {
                index.files.push(Entry {
                    path: relative,
                    hashes,
                    downloads: vec![file.url.to_string()],
                    file_size: len,
                    env: None,
                });
                report.linked += 1;
                continue;
            }
        }
        if !include_local {
            unresolved.push(name);
            continue;
        }
        embed(&mut writer, &path, &relative, len)?;
        report.included += 1;
    }
    for m in instance.managed_mods.iter().filter(|m| m.enabled) {
        validate_mod_filename(&m.filename)?;
        if !mods.join(&m.filename).is_file() {
            return Err(invalid(format!(
                "Не найден файл {}. Сначала почините сборку.",
                m.filename
            )));
        }
    }
    if !unresolved.is_empty() {
        return Err(DomainError::ManualActionRequired(format!(
            "Без ссылок Modrinth: {}. Проверьте право на передачу и включите добавление локальных JAR.",
            unresolved.join(", ")
        )));
    }
    if settings {
        report.settings = export_settings(root, &mut writer, &mut count, &mut size)?;
    }
    index.validate()?;
    let json = serde_json::to_vec_pretty(&index).map_err(invalid)?;
    if json.len() as u64 > MAX_INDEX {
        return Err(invalid("Слишком большой индекс."));
    }
    writer
        .start_file(INDEX, SimpleFileOptions::default())
        .map_err(invalid)?;
    writer.write_all(&json).map_err(io_error)?;
    let temp = writer.finish().map_err(invalid)?;
    temp.as_file().sync_all().map_err(io_error)?;
    temp.persist(path).map_err(|e| io_error(e.error))?;
    Ok(report)
}

fn export_settings(
    root: &Path,
    writer: &mut ZipWriter<tempfile::NamedTempFile>,
    count: &mut usize,
    size: &mut u64,
) -> Result<usize> {
    let mut exported = 0;
    for folder in ["config", "defaultconfigs", "resourcepacks", "shaderpacks"] {
        let start = root.join(folder);
        if !start.exists() {
            continue;
        }
        real_directory(&start)?;
        let mut queue = vec![start];
        while let Some(dir) = queue.pop() {
            for entry in std::fs::read_dir(dir).map_err(io_error)? {
                let entry = entry.map_err(io_error)?;
                let kind = std::fs::symlink_metadata(entry.path()).map_err(io_error)?;
                if !regular(&kind) {
                    return Err(invalid("Ссылки на настройки не экспортируются."));
                }
                let full = entry.path();
                let rel = full
                    .strip_prefix(root)
                    .map_err(invalid)?
                    .to_string_lossy()
                    .replace('\\', "/");
                if rel.split('/').any(|p| p.starts_with('.'))
                    || [
                        "secret",
                        "token",
                        "account",
                        "password",
                        "authlib",
                        "credentials",
                        "session",
                        "customskinloader",
                    ]
                    .iter()
                    .any(|s| rel.to_ascii_lowercase().contains(s))
                {
                    continue;
                }
                if kind.is_dir() {
                    real_directory(&full)?;
                    queue.push(full);
                } else if kind.is_file() {
                    path_ok(&rel)?;
                    let len = kind.len();
                    reserve(count, size, len)?;
                    embed(writer, &full, &rel, len)?;
                    exported += 1;
                }
            }
        }
    }
    Ok(exported)
}

fn real_directory(path: &Path) -> Result<()> {
    let meta = std::fs::symlink_metadata(path).map_err(io_error)?;
    if regular(&meta) && meta.is_dir() {
        Ok(())
    } else {
        Err(invalid("Нужна обычная папка."))
    }
}
fn reserve(count: &mut usize, total: &mut u64, len: u64) -> Result<()> {
    *count += 1;
    *total = total.saturating_add(len);
    if *count > MAX_COUNT || *total > MAX_TOTAL - MAX_INDEX || len > MAX_FILE {
        return Err(invalid("Сборка превышает лимит экспорта."));
    }
    Ok(())
}
fn embed(
    writer: &mut ZipWriter<tempfile::NamedTempFile>,
    path: &Path,
    name: &str,
    len: u64,
) -> Result<()> {
    writer
        .start_file(
            format!("overrides/{name}"),
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
        )
        .map_err(invalid)?;
    if std::io::copy(
        &mut File::open(path).map_err(io_error)?.take(len + 1),
        writer,
    )
    .map_err(io_error)?
        != len
    {
        return Err(invalid("Файл изменился во время экспорта."));
    }
    Ok(())
}
pub(super) fn hashes(path: &Path) -> Result<Hashes> {
    let mut file = File::open(path).map_err(io_error)?;
    let (mut a, mut b) = (Sha1::new(), Sha512::new());
    let mut buf = vec![0u8; 65536];
    loop {
        let n = file.read(&mut buf).map_err(io_error)?;
        if n == 0 {
            break;
        }
        a.update(&buf[..n]);
        b.update(&buf[..n]);
    }
    Ok(Hashes {
        sha1: hex::encode(a.finalize()),
        sha512: hex::encode(b.finalize()),
    })
}

#[cfg(test)]
mod tests {
    use super::super::unpack;
    use super::*;
    use chelauncher_domain::instance::{
        InstanceChangeSet, InstanceOrigin, InstanceOverrides, InstanceState, LoaderSpec, LoaderType,
    };
    use chrono::Utc;
    #[test]
    fn private_files_stay_out_and_jar_requires_consent() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for (folder, file) in [
            ("mods", "custom.jar"),
            ("mods", "chelauncher-menu-v.jar"),
            ("saves", "world"),
            ("config", "token.json"),
            ("config", "game.toml"),
        ] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join(file), b"data").unwrap();
        }
        let now = Utc::now();
        let instance = InstanceManifest {
            manifest_version: 1,
            id: Uuid::new_v4(),
            display_name: "Test".into(),
            directory_name: "test".into(),
            created_at: now,
            updated_at: now,
            minecraft_version: "1.21".into(),
            loader: LoaderSpec {
                loader_type: LoaderType::Fabric,
                version: Some("0.16.0".into()),
            },
            origin: InstanceOrigin::Local,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: vec![],
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        let path = root.join("test.mrpack");
        assert!(write_pack(&instance, root, &path, &HashMap::new(), false, true).is_err());
        assert!(!path.exists());
        let report = write_pack(&instance, root, &path, &HashMap::new(), true, true).unwrap();
        assert_eq!((report.included, report.settings), (1, 1));
        let game = root.join("out");
        let (index, loader, files) = unpack(&path, &game).unwrap();
        assert_eq!(loader, instance.loader);
        assert_eq!(index.name, "Test");
        assert_eq!(files.len(), 2);
        assert_eq!(
            std::fs::read(game.join("mods/custom.jar")).unwrap(),
            b"data"
        );
        assert!(game.join("config/game.toml").exists());
    }
}
