//! Changes to mods that are already installed: switching them off, removing and updating.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
};

use chelauncher_domain::{
    DomainError, Result,
    content::ContentFile,
    instance::{InstalledMod, InstanceManifest, ModSource},
};
use chelauncher_platform::safe_path::checked_join;
use chrono::Utc;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{
    CurseForgeInstaller, ModWrite, PARALLEL_PACK_LOOKUPS, check_cancelled, file_record, io_error,
    jar_dependencies::LocalLinks,
    mod_metadata::{self, InstalledJar, JarMetadata, NewJar},
    numeric_id, validate_mod_filename, validate_mod_target,
};
use crate::{
    planner::{PlannedMod, candidate_key},
    sources::{ContentSources, FileTarget, same_release},
};

pub(super) const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateReport {
    pub instance: InstanceManifest,
    pub updated: usize,
    /// Updates left out because the loader would refuse the result, with the reason;
    /// those mods keep their old files.
    pub skipped: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePreview {
    pub mod_id: Uuid,
    pub current: String,
    pub file: ContentFile,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateChoice {
    pub mod_id: Uuid,
    pub current: String,
    pub file_id: String,
}

impl CurseForgeInstaller {
    pub async fn pin_mod(
        &self,
        instance_id: Uuid,
        mod_id: Uuid,
        pinned: bool,
    ) -> Result<InstanceManifest> {
        let _commit = self.lock_manifest(instance_id).await;
        let mut instance = self.managed_instance(instance_id).await?;
        let i = mod_index(&instance, mod_id)?;
        if file_key(&instance.managed_mods[i]).is_none() {
            return Err(DomainError::Conflict(
                "У локального мода нет обновлений из каталога.".into(),
            ));
        }
        instance.overrides.pinned_mods.retain(|id| *id != mod_id);
        if pinned {
            instance.overrides.pinned_mods.push(mod_id);
        }
        instance.updated_at = Utc::now();
        self.repository.save_manifest(&instance).await?;
        Ok(instance)
    }

    pub async fn preview_updates(
        &self,
        sources: &ContentSources,
        id: Uuid,
        cancellation: CancellationToken,
    ) -> Result<Vec<UpdatePreview>> {
        let instance = self.managed_instance(id).await?;
        let target = FileTarget {
            minecraft_version: &instance.minecraft_version,
            loader: Some(instance.loader.loader_type),
        };
        Ok(newer_files(sources, &instance, target, &cancellation)
            .await?
            .into_iter()
            .map(|u| UpdatePreview {
                mod_id: u.mod_id,
                current: u.old_file,
                file: u.file,
            })
            .collect())
    }

    /// Check the entire selection against the graph *after* disabling it. This also handles cycles.
    pub async fn disable_mods(&self, id: Uuid, ids: &[Uuid]) -> Result<InstanceManifest> {
        let _commit = self.lock_manifest(id).await;
        let mut instance = self.managed_instance(id).await?;
        let links = LocalLinks::read(&instance, &self.installed_jars(&instance).await?);
        let mods = self.mods_directory(&instance)?;
        let mut moves = Vec::new();
        for mod_id in unique_selection(ids)? {
            let item = &instance.managed_mods[mod_index(&instance, mod_id)?];
            if !item.enabled {
                continue;
            }
            if let Some(client) = instance
                .managed_mods
                .iter()
                .find(|m| {
                    m.enabled && !ids.contains(&m.id) && m.required_dependencies.contains(&mod_id)
                })
                .map(|m| m.display_name.as_str())
                .or_else(|| links.required_by(mod_id, false, ids))
            {
                return Err(DomainError::Conflict(format!(
                    "«{}» нужен для «{client}». Добавьте его к выделению.",
                    item.display_name
                )));
            }
            let target = file_path(&mods, &item.filename, false)?;
            if tokio::fs::try_exists(&target).await.map_err(io_error)? {
                return Err(DomainError::Conflict(format!(
                    "Уже существует отключённая копия {}.",
                    item.filename
                )));
            }
            moves.push((file_path(&mods, &item.filename, true)?, target));
        }
        let mut parked = Vec::new();
        for (src, dst) in moves {
            if let Err(e) = tokio::fs::rename(&src, &dst).await {
                restore(&parked).await;
                return Err(io_error(e));
            }
            parked.push((src, dst));
        }
        for item in &mut instance.managed_mods {
            if item.enabled && ids.contains(&item.id) {
                item.enabled = false;
                instance.changes.disabled_mods.push(item.id);
            }
        }
        instance.updated_at = Utc::now();
        if let Err(e) = self.repository.save_manifest(&instance).await {
            restore(&parked).await;
            return Err(e);
        }
        Ok(instance)
    }

    pub async fn set_mod_enabled(
        &self,
        instance_id: Uuid,
        mod_id: Uuid,
        enabled: bool,
    ) -> Result<InstanceManifest> {
        let _commit = self.lock_manifest(instance_id).await;
        let mut instance = self.managed_instance(instance_id).await?;
        let index = mod_index(&instance, mod_id)?;
        if instance.managed_mods[index].enabled == enabled {
            return Ok(instance);
        }
        if enabled {
            let required = &instance.managed_mods[index].required_dependencies;
            let missing = mod_names(&instance, |item| {
                required.contains(&item.id) && !item.enabled
            });
            if !missing.is_empty() {
                return Err(DomainError::Conflict(format!(
                    "Сначала включите: {missing}."
                )));
            }
        } else {
            let dependants = mod_names(&instance, |item| {
                item.enabled && item.required_dependencies.contains(&mod_id)
            });
            if !dependants.is_empty() {
                return Err(DomainError::Conflict(format!(
                    "Этот мод нужен для: {dependants}. Сначала выключите их."
                )));
            }
        }
        LocalLinks::read(&instance, &self.installed_jars(&instance).await?)
            .check_toggle(mod_id, enabled)?;
        let mods = self.mods_directory(&instance)?;
        let record = &instance.managed_mods[index];
        let current = file_path(&mods, &record.filename, record.enabled)?;
        let target = file_path(&mods, &record.filename, enabled)?;
        tokio::fs::rename(&current, &target)
            .await
            .map_err(|error| missing_file(&record.display_name, &error))?;
        instance.managed_mods[index].enabled = enabled;
        instance.changes.disabled_mods.retain(|id| *id != mod_id);
        if !enabled {
            instance.changes.disabled_mods.push(mod_id);
        }
        instance.updated_at = Utc::now();
        if let Err(error) = self.repository.save_manifest(&instance).await {
            let _ = tokio::fs::rename(&target, &current).await;
            return Err(error);
        }
        Ok(instance)
    }

    /// Removes a mod and the automatically added dependencies nothing else needs anymore.
    pub async fn remove_mod(&self, instance_id: Uuid, mod_id: Uuid) -> Result<InstanceManifest> {
        self.remove_mods(instance_id, &[mod_id]).await
    }
    pub async fn remove_mods(&self, instance_id: Uuid, ids: &[Uuid]) -> Result<InstanceManifest> {
        let _commit = self.lock_manifest(instance_id).await;
        let mut instance = self.managed_instance(instance_id).await?;
        let mut removed = unique_selection(ids)?;
        let links = LocalLinks::read(&instance, &self.installed_jars(&instance).await?);
        for &mod_id in &removed {
            mod_index(&instance, mod_id)?;
            let dependants = mod_names(&instance, |item| {
                !removed.contains(&item.id) && item.required_dependencies.contains(&mod_id)
            });
            if !dependants.is_empty() {
                return Err(DomainError::Conflict(format!(
                    "Этот мод нужен для: {dependants}. Сначала удалите их."
                )));
            }
            if let Some(client) = links.required_by(mod_id, true, &removed) {
                return Err(DomainError::Conflict(format!(
                    "Этот мод нужен для «{client}». Сначала удалите его."
                )));
            }
        }
        loop {
            // Only dependencies the launcher added go along; mods a pack author chose stay,
            // including those of packs installed before they were marked as chosen.
            let orphan = instance.managed_mods.iter().find(|item| {
                !item.manually_installed
                    && instance.changes.added_mods.contains(&item.id)
                    && !removed.contains(&item.id)
                    && links.required_by(item.id, true, &removed).is_none()
                    && instance
                        .managed_mods
                        .iter()
                        .filter(|other| !removed.contains(&other.id))
                        .all(|other| !other.required_dependencies.contains(&item.id))
                    && instance
                        .managed_mods
                        .iter()
                        .filter(|other| removed.contains(&other.id))
                        .any(|other| other.required_dependencies.contains(&item.id))
            });
            match orphan {
                Some(item) => removed.push(item.id),
                None => break,
            }
        }

        let mods = self.mods_directory(&instance)?;
        // Files are parked first so a failed manifest save can put everything back.
        let mut parked = Vec::new();
        for item in instance
            .managed_mods
            .iter()
            .filter(|item| removed.contains(&item.id))
        {
            let path = file_path(&mods, &item.filename, item.enabled)?;
            let mut parking = path.clone().into_os_string();
            parking.push(format!(".{}.removing", Uuid::new_v4()));
            match tokio::fs::rename(&path, &parking).await {
                Ok(()) => parked.push((path, PathBuf::from(parking))),
                // A file the player already deleted by hand only needs its record removed.
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => {
                    restore(&parked).await;
                    return Err(io_error(error));
                }
            }
        }
        instance
            .overrides
            .pinned_mods
            .retain(|id| !removed.contains(id));
        instance
            .managed_mods
            .retain(|item| !removed.contains(&item.id));
        instance
            .changes
            .added_mods
            .retain(|id| !removed.contains(id));
        instance
            .changes
            .disabled_mods
            .retain(|id| !removed.contains(id));
        instance.updated_at = Utc::now();
        if let Err(error) = self.repository.save_manifest(&instance).await {
            restore(&parked).await;
            return Err(error);
        }
        for (_, parking) in parked {
            let _ = tokio::fs::remove_file(parking).await;
        }
        Ok(instance)
    }

    /// Moves every tracked mod to its newest compatible file, adding new required dependencies.
    pub async fn update_mods(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        cancellation: CancellationToken,
    ) -> Result<ModUpdateReport> {
        self.update_selected(sources, instance_id, None, cancellation)
            .await
    }

    pub async fn update_selected(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        selection: Option<&[UpdateChoice]>,
        cancellation: CancellationToken,
    ) -> Result<ModUpdateReport> {
        let snapshot = self.managed_instance(instance_id).await?;
        let target = FileTarget {
            minecraft_version: &snapshot.minecraft_version,
            loader: Some(snapshot.loader.loader_type),
        };
        let updates = selected_files(sources, &snapshot, target, selection, &cancellation).await?;
        if updates.is_empty() {
            return Ok(ModUpdateReport {
                instance: snapshot,
                updated: 0,
                skipped: Vec::new(),
            });
        }
        let mut planned = updates
            .iter()
            .map(|update| PlannedMod {
                file: update.file.clone(),
                project_name: update.project_name.clone(),
                requires: Vec::new(),
            })
            .collect::<Vec<_>>();
        let stage = self.stage()?;
        let prepared = stage.path().join("mods");
        let rejected = std::collections::HashSet::new();
        let staged = self
            .stage_plan(
                &mut planned,
                super::jar_dependencies::Stage {
                    sources,
                    snapshot: &snapshot,
                    limits: super::PlanLimits {
                        target,
                        forbidden_projects: &[],
                        rejected: &rejected,
                    },
                    directory: &prepared,
                    cancellation: &cancellation,
                    updating: true,
                },
            )
            .await?;

        let _commit = self.lock_manifest(instance_id).await;
        let mut instance = self.managed_instance(instance_id).await?;
        let mods = self.mods_directory(&instance)?;
        if instance.updated_at != snapshot.updated_at {
            return Err(DomainError::Conflict(
                "Сборка изменилась во время загрузки. Повторите проверку.".into(),
            ));
        }
        // Nothing is on disk yet: updates the loader would refuse are dropped before any change.
        let installed = self.installed_jars(&instance).await?;
        let (updates, mut planned, skipped) =
            fitting_updates(&instance, &installed, &staged, updates, planned);
        if updates.is_empty() {
            return Ok(ModUpdateReport {
                instance,
                updated: 0,
                skipped,
            });
        }
        super::jar_dependencies::check_current(&instance, &mut planned, &staged, &installed)?;
        let mut writes = Vec::with_capacity(planned.len());
        for update in &updates {
            check_cancelled(&cancellation)?;
            let Some(record) = instance.managed_mods.iter_mut().find(|item| {
                item.id == update.mod_id && file_key(item) == Some(update.old_file.clone())
            }) else {
                // Removed or changed while downloading; leave it as the player set it.
                continue;
            };
            writes.push(ModWrite {
                filename: &update.file.filename,
                previous: Some(file_path(&mods, &record.filename, record.enabled)?),
                enabled: record.enabled,
            });
            update_record(record, &update.file)?;
        }
        let replaced = writes.len();

        let additions = planned.split_off(updates.len());
        register_additions(&mut instance, &additions)?;
        relink_dependencies(&mut instance, &updates, &planned, &additions);
        instance.updated_at = Utc::now();
        writes.extend(additions.iter().map(|item| ModWrite::added(&item.file)));
        let instance = self
            .commit_mod_files(instance, &writes, &prepared, &cancellation)
            .await?;
        Ok(ModUpdateReport {
            instance,
            updated: replaced,
            skipped,
        })
    }

    /// Checks every tracked mod file against its site and downloads missing or damaged ones.
    pub async fn restore_mod_files(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        cancellation: CancellationToken,
    ) -> Result<usize> {
        let Some(instance) = self.repository.get(instance_id).await? else {
            return Err(DomainError::NotFound {
                entity: "instance",
                id: instance_id.to_string(),
            });
        };
        let mods = self.mods_directory(&instance)?;
        remove_leftovers(&mods).await?;
        let mut checked = 0;
        for record in &instance.managed_mods {
            check_cancelled(&cancellation)?;
            let (provider, project, file) = match (&record.modrinth_project_id, record.project_id) {
                (Some(project), _) => (
                    "modrinth",
                    project.clone(),
                    record.modrinth_version_id.clone(),
                ),
                (None, Some(project)) => (
                    "curseforge",
                    project.to_string(),
                    record.file_id.map(|id| id.to_string()),
                ),
                _ => continue,
            };
            let (Some(file), Ok(source)) = (file, sources.get(provider)) else {
                continue;
            };
            let file = source.file(&project, &file, cancellation.clone()).await?;
            // The download manager keeps a file whose hash matches and replaces anything else.
            let destination = file_path(&mods, &record.filename, record.enabled)?;
            self.downloads
                .download(
                    &source.download_request(&file, destination)?,
                    cancellation.clone(),
                )
                .await?;
            checked += 1;
        }
        Ok(checked)
    }

    pub(super) async fn managed_instance(&self, instance_id: Uuid) -> Result<InstanceManifest> {
        let instance =
            self.repository
                .get(instance_id)
                .await?
                .ok_or_else(|| DomainError::NotFound {
                    entity: "instance",
                    id: instance_id.to_string(),
                })?;
        validate_mod_target(&instance)?;
        Ok(instance)
    }

    pub(super) fn mods_directory(&self, instance: &InstanceManifest) -> Result<PathBuf> {
        Ok(
            checked_join(&self.instances_root, Path::new(&instance.directory_name))?
                .join("minecraft/mods"),
        )
    }
}

struct ModUpdate {
    mod_id: Uuid,
    old_file: String,
    project_name: String,
    file: ContentFile,
}

/// The file a record points to, as the site names it.
fn file_key(record: &InstalledMod) -> Option<String> {
    record
        .modrinth_version_id
        .clone()
        .or_else(|| record.file_id.map(|id| id.to_string()))
}

/// Resolve a reviewed selection against a snapshot. All checks precede any download.
async fn selected_files(
    sources: &ContentSources,
    snapshot: &InstanceManifest,
    target: FileTarget<'_>,
    selection: Option<&[UpdateChoice]>,
    cancellation: &CancellationToken,
) -> Result<Vec<ModUpdate>> {
    let Some(choices) = selection else {
        return newer_files(sources, snapshot, target, cancellation).await;
    };
    unique_selection(&choices.iter().map(|c| c.mod_id).collect::<Vec<_>>())?;
    let lookups = choices
        .iter()
        .map(|choice| async {
            let item = &snapshot.managed_mods[mod_index(snapshot, choice.mod_id)?];
            if snapshot.overrides.pinned_mods.contains(&item.id)
                || file_key(item).as_ref() != Some(&choice.current)
                || choice.current == choice.file_id
            {
                return Err(DomainError::Conflict(
                    "Версия изменилась или закреплена. Проверьте обновления ещё раз.".into(),
                ));
            }
            let key = item.project_key().ok_or_else(|| {
                DomainError::Conflict("Локальный мод не связан с каталогом.".into())
            })?;
            let (provider, project) = key
                .split_once(':')
                .ok_or_else(|| DomainError::Internal("project key".into()))?;
            if !choice
                .file_id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                || choice.file_id.is_empty()
                || choice.file_id.len() > 128
            {
                return Err(DomainError::Conflict("Некорректная версия мода.".into()));
            }
            let file = sources
                .get(provider)?
                .file(project, &choice.file_id, cancellation.clone())
                .await?;
            if file.provider != provider
                || file.project_id != project
                || file.file_id != choice.file_id
                || !crate::sources::fits(&file, target)
                || file.download_url.is_none()
            {
                return Err(DomainError::Conflict(format!(
                    "Неподходящий файл для «{}».",
                    item.display_name
                )));
            }
            Ok(ModUpdate {
                mod_id: item.id,
                old_file: choice.current.clone(),
                project_name: item
                    .project_name
                    .clone()
                    .unwrap_or_else(|| item.display_name.clone()),
                file,
            })
        })
        .collect::<Vec<_>>();
    stream::iter(lookups)
        .buffered(PARALLEL_PACK_LOOKUPS)
        .try_collect::<Vec<_>>()
        .await
}

/// Newest fitting file per tracked mod, when it is newer than the installed one.
async fn newer_files(
    sources: &ContentSources,
    instance: &InstanceManifest,
    target: FileTarget<'_>,
    cancellation: &CancellationToken,
) -> Result<Vec<ModUpdate>> {
    // Keep manifest order while allowing independent projects to resolve together.
    let lookups = instance
        .managed_mods
        .iter()
        .filter(|record| !instance.overrides.pinned_mods.contains(&record.id))
        .map(|record| async move {
            check_cancelled(cancellation)?;
            let (provider, project) = match (&record.modrinth_project_id, record.project_id) {
                (Some(project), _) => ("modrinth", project.clone()),
                (None, Some(project)) if record.source == ModSource::CurseForge => {
                    ("curseforge", project.to_string())
                }
                _ => return Ok(None),
            };
            let Some(current) = file_key(record) else {
                return Ok(None);
            };
            // A site that is not available right now simply has no updates to offer.
            let Ok(source) = sources.get(provider) else {
                return Ok(None);
            };
            let Some(newest) = sources
                .best_file(&source, &project, target, cancellation)
                .await?
            else {
                return Ok(None);
            };
            let newer = match provider {
                "curseforge" => newest.file_id.parse::<u64>().ok() > current.parse::<u64>().ok(),
                // Modrinth version ids are not ordered, so a different best file is the update.
                _ => newest.file_id != current,
            };
            if newer && !other_build(record, &newest) {
                return Ok(Some(ModUpdate {
                    mod_id: record.id,
                    old_file: current,
                    project_name: record
                        .project_name
                        .clone()
                        .unwrap_or_else(|| record.display_name.clone()),
                    file: newest,
                }));
            }
            Ok::<_, DomainError>(None)
        })
        .collect::<Vec<_>>();
    let updates = stream::iter(lookups)
        .buffered(PARALLEL_PACK_LOOKUPS)
        .try_collect::<Vec<_>>()
        .await?;
    Ok(updates.into_iter().flatten().collect())
}

/// The installed release built for another loader, such as the Quilt build of the Fabric JAR a
/// player chose on Quilt: moving to it is no update. A re-upload under the same names still is.
fn other_build(record: &InstalledMod, file: &ContentFile) -> bool {
    let shown = record.version.as_deref().unwrap_or(&record.display_name);
    (record.filename != file.filename || shown != file.display_name)
        && same_release(&record.filename, shown, file)
}

/// Prepare the record in memory. All JARs and the manifest are committed together.
fn update_record(record: &mut InstalledMod, file: &ContentFile) -> Result<()> {
    if file.provider == "modrinth" {
        record.modrinth_version_id = Some(file.file_id.clone());
    } else {
        record.file_id = Some(numeric_id(&file.file_id)?);
    }
    record.filename.clone_from(&file.filename);
    record.display_name.clone_from(&file.display_name);
    record.version = Some(file.display_name.clone());
    record.sha256 = None;
    Ok(())
}

fn register_additions(instance: &mut InstanceManifest, additions: &[PlannedMod]) -> Result<()> {
    let new_records = additions
        .iter()
        .map(|item| {
            let mut record = file_record(&item.file, Uuid::new_v4())?;
            record.project_name = Some(item.project_name.clone());
            Ok(record)
        })
        .collect::<Result<Vec<_>>>()?;
    instance
        .changes
        .added_mods
        .extend(new_records.iter().map(|item| item.id));
    instance.managed_mods.extend(new_records);
    Ok(())
}

/// Point each updated record at the dependencies of its new version.
fn relink_dependencies(
    instance: &mut InstanceManifest,
    updates: &[ModUpdate],
    roots: &[PlannedMod],
    additions: &[PlannedMod],
) {
    let mut ids = instance
        .managed_mods
        .iter()
        .filter_map(|item| item.project_key().map(|key| (key, item.id)))
        .collect::<BTreeMap<_, _>>();
    for update in updates {
        ids.insert(
            format!("{}:{}", update.file.provider, update.file.project_id),
            update.mod_id,
        );
    }
    for (update, planned) in updates.iter().zip(roots) {
        if let Some(record) = instance
            .managed_mods
            .iter_mut()
            .find(|item| item.id == update.mod_id)
        {
            record.required_dependencies = planned
                .requires
                .iter()
                .filter_map(|key| ids.get(key).copied())
                .collect();
        }
    }
    for addition in additions {
        let Some(id) = ids.get(&addition.key()).copied() else {
            continue;
        };
        let requires = addition
            .requires
            .iter()
            .filter_map(|key| ids.get(key).copied())
            .collect::<Vec<_>>();
        if let Some(record) = instance.managed_mods.iter_mut().find(|item| item.id == id) {
            record.required_dependencies = requires;
        }
    }
}

/// Leaves out updates whose JAR the loader would refuse among the files the instance would
/// have, and updates that would make it refuse a JAR already there, put in by hand included.
/// A skipped mod keeps its old file, and dependencies only skipped updates brought stay out.
/// `planned` holds one root per update, then the dependencies; the result keeps that shape.
fn fitting_updates(
    instance: &InstanceManifest,
    installed: &[InstalledJar],
    staged: &HashMap<String, JarMetadata>,
    updates: Vec<ModUpdate>,
    mut planned: Vec<PlannedMod>,
) -> (Vec<ModUpdate>, Vec<PlannedMod>, Vec<String>) {
    let additions = planned.split_off(updates.len());
    // Records removed or changed while downloading stay as the player set them.
    let mut pending = updates
        .into_iter()
        .zip(planned)
        .filter_map(|(update, root)| {
            let record = instance.managed_mods.iter().find(|item| {
                item.id == update.mod_id && file_key(item).as_ref() == Some(&update.old_file)
            })?;
            Some((update, root, record))
        })
        .collect::<Vec<_>>();
    let mut skipped = Vec::new();
    // A skipped update brings its old file back, which may refuse another update in turn.
    // Every round drops at least one update, so this ends within `updates.len() + 1` rounds.
    while let Some((culprits, reason)) =
        refused_updates(instance, installed, staged, &pending, &additions)
    {
        let mut index = 0;
        pending.retain(|(update, _, _)| {
            // The blamed file is always an update or a dependency of one; should that ever
            // change, nothing unchecked goes in.
            let refused = culprits.is_empty() || culprits.contains(&index);
            index += 1;
            if refused {
                skipped.push(format!(
                    "{} ({})",
                    update.project_name,
                    reason.trim_end_matches('.')
                ));
            }
            !refused
        });
    }
    let needed = pending
        .iter()
        .flat_map(|(_, root, _)| brought(root, &additions))
        .collect::<BTreeSet<_>>();
    let (updates, mut plan): (Vec<_>, Vec<_>) = pending
        .into_iter()
        .map(|(update, root, _)| (update, root))
        .unzip();
    plan.extend(
        additions
            .into_iter()
            .enumerate()
            .filter(|(index, _)| needed.contains(index))
            .map(|(_, item)| item),
    );
    (updates, plan, skipped)
}

/// Checks the instance as it would be with the `pending` updates and the dependencies they
/// bring; when the loader would refuse it, names the updates to blame and why.
fn refused_updates(
    instance: &InstanceManifest,
    installed: &[InstalledJar],
    staged: &HashMap<String, JarMetadata>,
    pending: &[(ModUpdate, PlannedMod, &InstalledMod)],
    additions: &[PlannedMod],
) -> Option<(Vec<usize>, String)> {
    let brings = pending
        .iter()
        .map(|(_, root, _)| brought(root, additions))
        .collect::<Vec<_>>();
    let needed = brings.iter().flatten().copied().collect::<BTreeSet<_>>();
    let remaining = installed
        .iter()
        .filter(|jar| {
            !pending
                .iter()
                .any(|(_, _, record)| record.filename.eq_ignore_ascii_case(&jar.filename))
        })
        .cloned()
        .collect::<Vec<_>>();
    // A switched-off mod does not load, so its new file neither fails nor conflicts.
    let incoming = pending
        .iter()
        .filter(|(_, _, record)| record.enabled)
        .map(|(update, _, _)| (&update.file, &update.project_name))
        .chain(
            needed
                .iter()
                .map(|index| (&additions[*index].file, &additions[*index].project_name)),
        )
        .map(|(file, name)| (candidate_key(file), name))
        .collect::<Vec<_>>();
    let new = incoming
        .iter()
        .filter_map(|(key, name)| {
            Some(NewJar {
                file_key: key,
                name,
                metadata: staged.get(key)?,
            })
        })
        .collect::<Vec<_>>();
    let unfit = mod_metadata::check(
        &instance.loader,
        &instance.minecraft_version,
        &new,
        &remaining,
    )
    .err()?;
    // A refused dependency takes every update that brings it along.
    let blamed = additions
        .iter()
        .position(|item| candidate_key(&item.file) == unfit.file_key);
    let culprits = pending
        .iter()
        .zip(&brings)
        .enumerate()
        .filter(|(_, ((update, _, _), brings))| {
            candidate_key(&update.file) == unfit.file_key
                || blamed.is_some_and(|addition| brings.contains(&addition))
        })
        .map(|(index, _)| index)
        .collect();
    Some((culprits, unfit.reason))
}

/// Indexes of the new dependencies `root` needs, directly or through another new one.
fn brought(root: &PlannedMod, additions: &[PlannedMod]) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    let mut pending = root.requires.iter().collect::<Vec<_>>();
    while let Some(key) = pending.pop() {
        for (index, item) in additions.iter().enumerate() {
            if item.key() == *key && found.insert(index) {
                pending.extend(&item.requires);
            }
        }
    }
    found
}

/// Half-finished downloads, updates and removals left behind by an interrupted launcher.
async fn remove_leftovers(mods: &Path) -> Result<()> {
    let mut entries = match tokio::fs::read_dir(mods).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(error)),
    };
    while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
        let name = entry.file_name().to_string_lossy().into_owned();
        if [".part", ".updating", ".removing"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            tokio::fs::remove_file(entry.path())
                .await
                .map_err(io_error)?;
        }
    }
    Ok(())
}

fn unique_selection(ids: &[Uuid]) -> Result<Vec<Uuid>> {
    if ids.is_empty() || ids.len() > 4096 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
    {
        return Err(DomainError::Conflict(
            "Выберите от 1 до 4096 разных модов.".into(),
        ));
    }
    Ok(ids.to_vec())
}

fn mod_index(instance: &InstanceManifest, mod_id: Uuid) -> Result<usize> {
    instance
        .managed_mods
        .iter()
        .position(|item| item.id == mod_id)
        .ok_or_else(|| DomainError::NotFound {
            entity: "mod",
            id: mod_id.to_string(),
        })
}

fn mod_names(instance: &InstanceManifest, matches: impl Fn(&InstalledMod) -> bool) -> String {
    instance
        .managed_mods
        .iter()
        .filter(|item| matches(item))
        .map(|item| format!("«{}»", item.display_name))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Fabric only loads `*.jar`, so a disabled mod keeps its file under an extra suffix.
pub(super) fn file_path(mods: &Path, filename: &str, enabled: bool) -> Result<PathBuf> {
    validate_mod_filename(filename)?;
    let name = if enabled {
        filename.to_owned()
    } else {
        format!("{filename}{DISABLED_SUFFIX}")
    };
    checked_join(mods, Path::new(&name))
}

fn missing_file(name: &str, error: &std::io::Error) -> DomainError {
    if error.kind() == std::io::ErrorKind::NotFound {
        DomainError::Conflict(format!("Файл мода «{name}» не найден в папке сборки."))
    } else {
        DomainError::Io(error.to_string())
    }
}

async fn restore(parked: &[(PathBuf, PathBuf)]) {
    for (original, parking) in parked {
        let _ = tokio::fs::rename(parking, original).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chelauncher_domain::instance::{
        InstanceChangeSet, InstanceOrigin, InstanceOverrides, InstanceState, LoaderSpec, LoaderType,
    };

    /// A Simple Voice Chat build as Modrinth lists it: the Fabric and the Quilt build of one
    /// release share the title and differ in the file name.
    fn voice_chat(id: &str, loader: &str, release: &str) -> serde_json::Value {
        let filename = format!("voicechat-{loader}-1.20.1-{release}.jar");
        serde_json::json!({ "id": id, "project_id": "voice", "name": format!("Simple Voice Chat 1.20.1-{release}"),
            "version_type": "beta", "game_versions": ["1.20.1"], "loaders": [loader],
            "files": [{ "url": format!("https://cdn.modrinth.com/data/voice/{filename}"), "filename": filename, "primary": true, "size": 1 }] })
    }

    fn installed(project: &str, version_id: &str, loader: &str, release: &str) -> InstalledMod {
        let shown = format!("Simple Voice Chat 1.20.1-{release}");
        InstalledMod {
            id: Uuid::new_v4(),
            project_id: None,
            file_id: None,
            display_name: shown.clone(),
            filename: format!("voicechat-{loader}-1.20.1-{release}.jar"),
            version: Some(shown),
            source: ModSource::Modrinth,
            required_dependencies: Vec::new(),
            manually_installed: true,
            enabled: true,
            sha256: None,
            modrinth_project_id: Some(project.into()),
            modrinth_version_id: Some(version_id.into()),
            project_name: Some("Simple Voice Chat".into()),
        }
    }

    fn quilt_instance(managed_mods: Vec<InstalledMod>) -> InstanceManifest {
        let now = Utc::now();
        InstanceManifest {
            manifest_version: 1,
            id: Uuid::new_v4(),
            display_name: "Quilt".into(),
            directory_name: "Quilt".into(),
            created_at: now,
            updated_at: now,
            minecraft_version: "1.20.1".into(),
            loader: LoaderSpec {
                loader_type: LoaderType::Quilt,
                version: Some("0.26.0".into()),
            },
            origin: InstanceOrigin::Local,
            icon: None,
            state: InstanceState::Ready,
            managed_mods,
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        }
    }

    #[tokio::test]
    async fn switching_loader_builds_of_one_release_is_no_update() {
        let versions = serde_json::json!([
            voice_chat("fab27", "fabric", "2.6.27"),
            voice_chat("qui27", "quilt", "2.6.27"),
            voice_chat("fab26", "fabric", "2.6.26"),
            voice_chat("qui26", "quilt", "2.6.26"),
        ]);
        let mut routes = ["chosen", "fabric", "old", "oldfabric", "reupload"]
            .into_iter()
            .map(|project| (format!("/mr/project/{project}/version"), versions.clone()))
            .collect::<HashMap<_, _>>();
        // CurseForge ids grow with time; here the Quilt build went up after the Fabric one.
        let mut quilt = crate::test_support::raw_file(7, 101, "voicechat-quilt-1.20.1-2.6.27.jar");
        quilt["gameVersions"] = serde_json::json!(["1.20.1", "Quilt"]);
        let fabric = crate::test_support::raw_file(7, 100, "voicechat-fabric-1.20.1-2.6.27.jar");
        routes.insert(
            "/v1/mods/7/files".into(),
            serde_json::json!({ "data": [quilt, fabric], "pagination": { "totalCount": 2 } }),
        );
        let (_api, _, sources) = crate::test_support::mock_sources(routes);
        let curseforge = InstalledMod {
            project_id: Some(7),
            file_id: Some(100),
            display_name: "voicechat-fabric-1.20.1-2.6.27.jar".into(),
            version: Some("voicechat-fabric-1.20.1-2.6.27.jar".into()),
            source: ModSource::CurseForge,
            modrinth_project_id: None,
            modrinth_version_id: None,
            ..installed("", "", "fabric", "2.6.27")
        };
        let instance = quilt_instance(vec![
            // The Quilt build the player chose stays.
            installed("chosen", "qui27", "quilt", "2.6.27"),
            // So does a Fabric build of the newest release, on both sites.
            installed("fabric", "fab27", "fabric", "2.6.27"),
            curseforge,
            // Older releases move to the Quilt build of the newest one.
            installed("old", "qui26", "quilt", "2.6.26"),
            installed("oldfabric", "fab26", "fabric", "2.6.26"),
            // A release uploaded again under the same names is still followed.
            installed("reupload", "gone27", "quilt", "2.6.27"),
        ]);
        let target = FileTarget {
            minecraft_version: "1.20.1",
            loader: Some(LoaderType::Quilt),
        };
        let updates = newer_files(&sources, &instance, target, &CancellationToken::new())
            .await
            .unwrap();
        let moved = updates
            .iter()
            .map(|update| {
                let record = instance
                    .managed_mods
                    .iter()
                    .find(|item| item.id == update.mod_id)
                    .unwrap();
                (record.project_key().unwrap(), update.file.file_id.as_str())
            })
            .collect::<Vec<_>>();
        assert_eq!(
            moved,
            [
                ("modrinth:old".to_owned(), "qui27"),
                ("modrinth:oldfabric".to_owned(), "qui27"),
                ("modrinth:reupload".to_owned(), "qui27"),
            ]
        );
    }
}
