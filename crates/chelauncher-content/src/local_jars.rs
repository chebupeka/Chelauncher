//! Staged, explicit installation of user-selected JARs. Files already in the mods
//! directory that do not belong to the launcher stay read-only.
use super::{
    CurseForgeInstaller, ModWrite, io_error,
    manage::file_path,
    mod_metadata::{self, JarMetadata, NewJar, Relation},
    validate_mod_filename,
};
use chelauncher_core::HashAlgorithm;
use chelauncher_domain::{
    DomainError, Result,
    instance::{InstalledMod, InstanceManifest, ModSource},
};
use chelauncher_platform::hash::hash_file;
use chrono::Utc;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub(super) fn local_record(
    filename: String,
    metadata: &JarMetadata,
    sha256: String,
    source: ModSource,
) -> InstalledMod {
    let info = metadata.mods.first();
    let name = info
        .and_then(|m| m.name.clone())
        .or_else(|| info.map(|m| m.id.clone()));
    InstalledMod {
        id: Uuid::new_v4(),
        display_name: name.clone().unwrap_or_else(|| filename.clone()),
        filename,
        project_name: name,
        version: info.and_then(|m| m.version.clone()),
        manually_installed: true,
        enabled: true,
        source,
        project_id: None,
        file_id: None,
        modrinth_project_id: None,
        modrinth_version_id: None,
        sha256: Some(sha256),
        required_dependencies: Vec::new(),
    }
}

pub(super) fn link_local(instance: &mut InstanceManifest, metadata: &HashMap<Uuid, JarMetadata>) {
    let mut owners = HashMap::new();
    for (&id, jar) in metadata {
        for info in &jar.bundled {
            owners.entry(&info.id).or_insert(id);
        }
    }
    for (&id, jar) in metadata {
        for info in &jar.mods {
            owners.insert(&info.id, id);
        }
    }
    for record in &mut instance.managed_mods {
        if let Some(jar) = metadata.get(&record.id) {
            for dep in &jar.requirements {
                if dep.relation == Relation::Depends
                    && let Some(&owner) = owners.get(&dep.id)
                    && owner != record.id
                    && !record.required_dependencies.contains(&owner)
                {
                    record.required_dependencies.push(owner);
                }
            }
        }
    }
}

impl CurseForgeInstaller {
    pub async fn install_local_jars(
        &self,
        id: Uuid,
        files: Vec<PathBuf>,
    ) -> Result<InstanceManifest> {
        if files.is_empty() || files.len() > 128 {
            return Err(DomainError::Conflict(
                "За раз можно установить от 1 до 128 файлов JAR.".into(),
            ));
        }
        let _commit = self.lock_manifest(id).await;
        let mut instance = self.managed_instance(id).await?;
        let installed = self.installed_jars(&instance).await?;
        let stage = self.stage()?;
        let incoming = self
            .stage_local_files(&instance, &installed, stage.path(), files)
            .await?;
        let new = incoming
            .iter()
            .map(|(r, j)| NewJar {
                file_key: &r.filename,
                name: &r.display_name,
                metadata: j,
            })
            .collect::<Vec<_>>();
        mod_metadata::check(
            &instance.loader,
            &instance.minecraft_version,
            &new,
            &installed,
        )
        .map_err(|why| DomainError::Incompatible(why.reason))?;
        let builtin = mod_metadata::builtin_ids(&instance.loader, &instance.minecraft_version);
        let available = installed
            .iter()
            .filter(|j| j.enabled)
            .map(|j| j.metadata.as_ref())
            .chain(incoming.iter().map(|(_, j)| j))
            .flat_map(|j| j.mods.iter().chain(&j.bundled))
            .map(|m| m.id.as_str())
            .collect::<HashSet<_>>();
        for (r, jar) in &incoming {
            if let Some(missing) = jar.requirements.iter().find(|d| {
                d.relation == Relation::Depends
                    && !builtin.contains(d.id.as_str())
                    && !available.contains(d.id.as_str())
            }) {
                return Err(DomainError::Conflict(format!(
                    "Для «{}» нужен «{}». Включите или добавьте зависимость.",
                    r.display_name, missing.id
                )));
            }
        }
        let mut metadata = HashMap::new();
        let mut writes = Vec::new();
        for (r, j) in &incoming {
            instance.changes.added_mods.push(r.id);
            instance.managed_mods.push(r.clone());
            metadata.insert(r.id, j.clone());
            writes.push(ModWrite {
                filename: &r.filename,
                previous: None,
                enabled: true,
            });
        }
        link_local(&mut instance, &metadata);
        instance.updated_at = Utc::now();
        self.commit_mod_files(instance, &writes, stage.path(), &CancellationToken::new())
            .await
    }

    async fn stage_local_files(
        &self,
        instance: &InstanceManifest,
        installed: &[mod_metadata::InstalledJar],
        stage: &Path,
        files: Vec<PathBuf>,
    ) -> Result<Vec<(InstalledMod, JarMetadata)>> {
        let mut ids = installed
            .iter()
            .flat_map(|j| j.metadata.mods.iter().map(|m| m.id.clone()))
            .collect::<HashSet<_>>();
        let mut names = instance
            .managed_mods
            .iter()
            .map(|m| m.filename.to_lowercase())
            .collect::<HashSet<_>>();
        let mods = self.mods_directory(instance)?;
        let mut incoming = Vec::new();
        let mut bytes = 0;
        for path in files {
            let name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_owned();
            validate_mod_filename(&name)?;
            let info = tokio::fs::symlink_metadata(&path).await.map_err(io_error)?;
            bytes += info.len();
            if !path.is_absolute()
                || !info.is_file()
                || info.len() > 512 * 1024 * 1024
                || bytes > 2u64 * 1024 * 1024 * 1024
                || name.to_ascii_lowercase().starts_with("chelauncher-")
            {
                return Err(DomainError::Conflict(format!(
                    "Недопустимый файл или слишком большой объём: {name}."
                )));
            }
            if !names.insert(name.to_lowercase())
                || file_path(&mods, &name, false)?.exists()
                || file_path(&mods, &name, true)?.exists()
            {
                return Err(DomainError::Conflict(format!(
                    "Файл {name} уже есть в сборке."
                )));
            }
            let copy = stage.join(&name);
            tokio::fs::copy(&path, &copy).await.map_err(io_error)?;
            let loader = instance.loader.loader_type;
            let file = copy.clone();
            let jar = tokio::task::spawn_blocking(move || mod_metadata::read_jar(&file, loader))
                .await
                .map_err(|e| DomainError::Internal(e.to_string()))?
                .filter(|m| !m.mods.is_empty())
                .ok_or_else(|| {
                    DomainError::Incompatible(format!(
                        "В {name} нет метаданных выбранного загрузчика."
                    ))
                })?;
            for item in &jar.mods {
                if !ids.insert(item.id.clone()) {
                    return Err(DomainError::Conflict(format!(
                        "Мод «{}» уже добавлен. Уберите дубликат.",
                        item.id
                    )));
                }
            }
            let record = local_record(
                name,
                &jar,
                hash_file(&copy, &HashAlgorithm::Sha256).await?,
                ModSource::Manual,
            );
            incoming.push((record, jar));
        }
        Ok(incoming)
    }

    /// Hash only equal-sized files and only on explicit request. Also catches old,
    /// unrecognized JARs and copies saved under another name.
    pub async fn duplicate_jars(&self, id: Uuid) -> Result<Vec<Vec<String>>> {
        let instance = self.managed_instance(id).await?;
        let dir = self.mods_directory(&instance)?;
        duplicate_files(&dir).await
    }
}

async fn duplicate_files(dir: &Path) -> Result<Vec<Vec<String>>> {
    let mut sizes = BTreeMap::<u64, Vec<PathBuf>>::new();
    let mut files = match tokio::fs::read_dir(dir).await {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(io_error(e)),
    };
    while let Some(file) = files.next_entry().await.map_err(io_error)? {
        let name = file.file_name().to_string_lossy().to_ascii_lowercase();
        if (Path::new(&name)
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"))
            || name.ends_with(".jar.disabled"))
            && file.file_type().await.map_err(io_error)?.is_file()
        {
            sizes
                .entry(file.metadata().await.map_err(io_error)?.len())
                .or_default()
                .push(file.path());
        }
    }
    let mut groups = BTreeMap::<String, Vec<String>>::new();
    for paths in sizes.values().filter(|v| v.len() > 1) {
        for path in paths {
            let hash = hash_file(path, &HashAlgorithm::Sha256).await?;
            groups.entry(hash).or_default().push(
                path.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    Ok(groups
        .into_values()
        .filter(|v| v.len() > 1)
        .map(|mut v| {
            v.sort();
            v
        })
        .collect())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn identical_bytes_only() {
        let d = tempfile::tempdir().unwrap();
        for (name, data) in [
            ("mod.jar", "abc"),
            ("copy.jar.disabled", "abc"),
            ("diff.jar", "bbb"),
            ("a.txt", "abc"),
        ] {
            std::fs::write(d.path().join(name), data).unwrap();
        }
        assert_eq!(
            super::duplicate_files(d.path()).await.unwrap(),
            vec![vec!["copy.jar.disabled", "mod.jar"]]
        );
    }
}
