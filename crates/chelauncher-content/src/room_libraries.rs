//! A server can require a mod whose client entry point has extra dependencies.
//! Follow mandatory client edges from the shared jars only. A host's unrelated
//! HUD, local menu, resource packs, disabled jars and server-only files stay out.
use super::{invalid, io_error, mod_metadata, regular, server_plan};
use chelauncher_domain::{DomainError, Result, instance::InstanceManifest};
use mod_metadata::{InstalledJar, JarMetadataCache, NewJar, Relation};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) struct ClientJar {
    pub path: PathBuf,
    pub jar: InstalledJar,
}
impl ClientJar {
    pub fn name(&self) -> &str {
        self.jar
            .metadata
            .mods
            .first()
            .and_then(|m| m.name.as_deref())
            .unwrap_or(&self.jar.filename)
    }
}

fn provided(jar: &InstalledJar) -> impl Iterator<Item = &str> {
    jar.metadata
        .mods
        .iter()
        .chain(&jar.metadata.bundled)
        .map(|m| m.id.as_str())
}

pub(super) fn select(
    server: &Path,
    client: &Path,
    pack: &InstanceManifest,
    require_complete: bool,
) -> Result<Vec<ClientJar>> {
    let loader = pack.loader.loader_type;
    let report = server_plan(server, &pack.loader, &pack.minecraft_version, &[])?;
    let mut supplied: HashSet<String> =
        mod_metadata::builtin_ids(&pack.loader, &pack.minecraft_version)
            .into_iter()
            .map(str::to_owned)
            .collect();
    let mut selected = Vec::new();
    for row in report.files.into_iter().filter(|row| row.included) {
        let path = server.join(&row.filename);
        let Some(metadata) = mod_metadata::read_jar(&path, loader) else {
            continue;
        };
        let jar = InstalledJar {
            filename: row.filename,
            enabled: true,
            metadata: Arc::new(metadata),
        };
        supplied.extend(provided(&jar).map(str::to_owned));
        selected.push(ClientJar { path, jar });
    }
    let mut pool = None;
    let mut i = 0;
    while i < selected.len() {
        let ids = selected[i]
            .jar
            .metadata
            .requirements
            .iter()
            .filter(|d| d.relation == Relation::Depends)
            .map(|d| d.id.clone())
            .collect::<Vec<_>>();
        for id in ids {
            if supplied.contains(&id) {
                continue;
            }
            if pool.is_none() {
                pool = Some(libraries(client, loader)?);
            }
            if let Some(jar) = pool.as_ref().and_then(|lookup| lookup.get(&id)) {
                let path = client.join(&jar.filename);
                supplied.extend(provided(jar).map(str::to_owned));
                selected.push(ClientJar {
                    path,
                    jar: jar.clone(),
                });
            } else if require_complete {
                return Err(DomainError::Incompatible(format!(
                    "Для «{}» нужен мод «{id}». Попросите друга проверить сборку.",
                    selected[i].name()
                )));
            }
        }
        i += 1;
    }
    Ok(selected)
}

fn libraries(client: &Path, loader: super::LoaderType) -> Result<HashMap<String, InstalledJar>> {
    if !client.try_exists().map_err(io_error)? {
        return Ok(HashMap::new());
    }
    if !fs::symlink_metadata(client).is_ok_and(|m| regular(&m) && m.is_dir()) {
        return Err(invalid("Проверьте папку модов."));
    }
    let mut files =
        mod_metadata::scan_mods(client, loader, &JarMetadataCache::default()).map_err(io_error)?;
    files.sort_by(|a, b| a.filename.cmp(&b.filename));
    let mut lookup = HashMap::new();
    for file in files.iter().filter(|f| f.enabled) {
        if !fs::symlink_metadata(client.join(&file.filename))
            .is_ok_and(|m| regular(&m) && m.is_file())
        {
            continue;
        }
        for id in provided(file) {
            lookup.entry(id.to_owned()).or_insert_with(|| file.clone());
        }
    }
    Ok(lookup)
}

pub(super) fn check(folder: &Path, pack: &InstanceManifest, count: usize) -> Result<()> {
    let selected = select(folder, folder, pack, true)?;
    if selected.len() != count {
        return Err(invalid("Найден посторонний или неподходящий мод."));
    }
    let mut mods = HashSet::new();
    let mut jars = Vec::new();
    for item in &selected {
        if item.jar.metadata.mods.is_empty()
            || item.jar.metadata.mods.iter().any(|m| !mods.insert(&m.id))
        {
            return Err(invalid(format!(
                "Проверьте версию и дубликаты «{}».",
                item.name()
            )));
        }
        jars.push(NewJar {
            file_key: &item.jar.filename,
            name: item.name(),
            metadata: &item.jar.metadata,
        });
    }
    mod_metadata::check(&pack.loader, &pack.minecraft_version, &jars, &[])
        .map_err(|why| DomainError::Incompatible(why.reason))
}
