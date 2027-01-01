use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

use chelauncher_core::{
    ArchiveExtractor, ContentProvider, DownloadManager, InstanceRepository, LoaderRegistry,
};
use chelauncher_domain::{
    DomainError, Result,
    content::{ContentFile, ContentKind, DependencyRelation},
    instance::{
        INSTANCE_MANIFEST_VERSION, InstalledMod, InstanceChangeSet, InstanceManifest,
        InstanceOrigin, InstanceOverrides, InstanceState, LoaderSpec, LoaderType, ModSource,
    },
};
use chelauncher_platform::safe_path::checked_join;
use chrono::Utc;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    CurseForgeProvider,
    curseforge::ProjectSummary,
    planner::{PlannedMod, candidate_key, project_name_key},
    sources::{ContentSource, ContentSources, FileTarget, fits, take_best},
};
use mod_metadata::{InstalledJar, JarMetadata, JarMetadataCache, NewJar, Unfit};

// Leave room for another install while a big pack is downloading.
const PARALLEL_MOD_DOWNLOADS: usize = 6;
const TOTAL_MOD_DOWNLOADS: usize = 8;
const PARALLEL_PACK_LOOKUPS: usize = 6;

type ManifestLocks = std::sync::Mutex<HashMap<Uuid, Weak<tokio::sync::Mutex<()>>>>;

/// One staged JAR. Existing files are moved aside only for tracked updates.
struct ModWrite<'a> {
    filename: &'a str,
    previous: Option<PathBuf>,
    enabled: bool,
}

impl<'a> ModWrite<'a> {
    fn added(file: &'a ContentFile) -> Self {
        Self {
            filename: &file.filename,
            previous: None,
            enabled: true,
        }
    }
}

#[derive(Clone)]
pub struct CurseForgeInstaller {
    repository: Arc<dyn InstanceRepository>,
    downloads: Arc<dyn DownloadManager>,
    pack_transfers: Arc<chelauncher_platform::transfers::TransferCenter>,
    extractor: Arc<dyn ArchiveExtractor>,
    loaders: Arc<dyn LoaderRegistry>,
    instances_root: PathBuf,
    temp_root: PathBuf,
    download_slots: Arc<tokio::sync::Semaphore>,
    // Only writers to the same instance need to wait for each other.
    manifest_locks: Arc<ManifestLocks>,
    jar_metadata: JarMetadataCache,
    mod_logos: inventory::LogoCache,
    name_lookups: Arc<std::sync::Mutex<NameLookups>>,
}

/// What looking up names of older pack mods learned this session, so a blocked or slow
/// `CurseForge` costs one short wait per instance rather than one on every added mod.
#[derive(Debug, Default)]
struct NameLookups {
    /// When the lookup for an instance last failed.
    failed: HashMap<Uuid, std::time::Instant>,
    /// Projects the site was asked about and did not return.
    unknown: HashSet<u64>,
}

/// How long adding a mod waits for the names; a batch answer travels uncompressed.
#[cfg(not(test))]
const NAME_LOOKUP_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
#[cfg(test)]
const NAME_LOOKUP_WAIT: std::time::Duration = std::time::Duration::from_secs(3);
/// After a failed lookup, adding mods to that instance leaves the names alone for a while.
const NAME_LOOKUP_RETRY: std::time::Duration = std::time::Duration::from_secs(15 * 60);

impl std::fmt::Debug for CurseForgeInstaller {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurseForgeInstaller")
            .finish_non_exhaustive()
    }
}

impl CurseForgeInstaller {
    #[must_use]
    pub fn with_transfer_center(
        mut self,
        center: Arc<chelauncher_platform::transfers::TransferCenter>,
    ) -> Self {
        self.pack_transfers = center;
        self
    }

    /// Keep manifest locks, limits and caches shared with background content jobs.
    #[must_use]
    pub fn with_downloads(&self, downloads: Arc<dyn DownloadManager>) -> Self {
        Self {
            downloads,
            ..self.clone()
        }
    }

    pub fn new(
        repository: Arc<dyn InstanceRepository>,
        downloads: Arc<dyn DownloadManager>,
        extractor: Arc<dyn ArchiveExtractor>,
        loaders: Arc<dyn LoaderRegistry>,
        instances_root: PathBuf,
        temp_root: PathBuf,
    ) -> Self {
        Self {
            repository,
            downloads,
            pack_transfers: Arc::default(),
            extractor,
            loaders,
            instances_root,
            temp_root,
            download_slots: Arc::new(tokio::sync::Semaphore::new(TOTAL_MOD_DOWNLOADS)),
            manifest_locks: Arc::default(),
            jar_metadata: JarMetadataCache::default(),
            mod_logos: inventory::LogoCache::default(),
            name_lookups: Arc::default(),
        }
    }

    async fn lock_manifest(&self, instance_id: Uuid) -> tokio::sync::OwnedMutexGuard<()> {
        let lock = {
            let mut locks = self
                .manifest_locks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            // Only guards and queued writers keep a lock alive. Prune unused
            // entries here so the registry stays bounded by concurrent use.
            locks.retain(|_, entry| entry.strong_count() > 0);
            if let Some(lock) = locks.get(&instance_id).and_then(Weak::upgrade) {
                lock
            } else {
                let lock = Arc::new(tokio::sync::Mutex::new(()));
                locks.insert(instance_id, Arc::downgrade(&lock));
                lock
            }
        };
        lock.lock_owned().await
    }

    fn name_lookups(&self) -> std::sync::MutexGuard<'_, NameLookups> {
        self.name_lookups
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Installs a mod and its required dependencies, taking each file from whichever site has it.
    pub async fn install_mod(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        provider: &str,
        project_id: &str,
        file_id: Option<&str>,
        cancellation: CancellationToken,
    ) -> Result<InstanceManifest> {
        // A second click, a stale search page and a parallel dependency are all idempotent.
        let current = self.managed_instance(instance_id).await?;
        let key = format!("{provider}:{project_id}");
        if current
            .managed_mods
            .iter()
            .any(|item| item.project_key().as_ref() == Some(&key))
        {
            return Ok(current);
        }
        // Names only sharpen duplicate detection here, so they get a short, bounded wait.
        self.backfill_names(sources, instance_id, Some(NAME_LOOKUP_WAIT), &cancellation)
            .await?;
        let installed = self
            .install_mod_guarded(
                sources,
                instance_id,
                ModRequest {
                    provider,
                    project_id,
                    file_id,
                    forbidden_projects: &[],
                },
                cancellation,
            )
            .await;
        match installed {
            Err(DomainError::Conflict(reason)) if reason == ALREADY_INSTALLED => {
                self.managed_instance(instance_id).await
            }
            result => result,
        }
    }

    /// Packs installed before mod names were recorded get them from one batch lookup, so the same
    /// mod coming from Modrinth is recognized. Without `CurseForge` the names stay unknown.
    /// FPS boost needs them to see the render core, so this waits for the lookup.
    pub(crate) async fn backfill_project_names(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        self.backfill_names(sources, instance_id, None, cancellation)
            .await
    }

    /// With a `wait` the lookup is bounded, and an instance whose lookup failed lately is skipped.
    async fn backfill_names(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        wait: Option<std::time::Duration>,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let Some(curseforge) = sources.curseforge() else {
            return Ok(());
        };
        if wait.is_some()
            && self
                .name_lookups()
                .failed
                .get(&instance_id)
                .is_some_and(|failed| failed.elapsed() < NAME_LOOKUP_RETRY)
        {
            return Ok(());
        }
        let instance = self.managed_instance(instance_id).await?;
        let mut unnamed = {
            let lookups = self.name_lookups();
            instance
                .managed_mods
                .iter()
                .filter_map(unnamed_project)
                .filter(|id| !lookups.unknown.contains(id))
                .collect::<Vec<_>>()
        };
        if unnamed.is_empty() {
            return Ok(());
        }
        unnamed.sort_unstable();
        unnamed.dedup();
        // One attempt: a lookup that fails now is not worth a longer wait for optional names.
        let lookup = curseforge.project_summaries(&unnamed, 1, cancellation);
        let result = match wait {
            Some(wait) => tokio::time::timeout(wait, lookup)
                .await
                .unwrap_or_else(|_| {
                    Err(DomainError::ExternalServiceUnavailable(
                        "CurseForge did not answer in time".into(),
                    ))
                }),
            None => lookup.await,
        };
        let projects = match result {
            Ok(projects) => projects,
            Err(error) if cancellation.is_cancelled() => return Err(error),
            // Names only sharpen duplicate detection; the install itself does not need them.
            Err(error) => {
                tracing::warn!(%error, "could not look up names of modpack mods");
                self.name_lookups()
                    .failed
                    .insert(instance_id, std::time::Instant::now());
                return Ok(());
            }
        };
        {
            let mut lookups = self.name_lookups();
            lookups.failed.remove(&instance_id);
            // Deleted projects stay unnamed; asking about them on every install would not help.
            lookups
                .unknown
                .extend(unnamed.iter().filter(|id| !projects.contains_key(id)));
        }
        let _commit = self.lock_manifest(instance_id).await;
        // Re-read the manifest: parallel installs may have committed meanwhile.
        let mut instance = self.managed_instance(instance_id).await?;
        let mut named = false;
        for record in &mut instance.managed_mods {
            if let Some(project) = unnamed_project(record).and_then(|id| projects.get(&id)) {
                record.project_name = Some(project.name.clone());
                named = true;
            }
        }
        if named {
            self.repository.save_manifest(&instance).await?;
        }
        Ok(())
    }

    /// Like `install_mod`, but refuses when the mod or a dependency is one of `forbidden_projects`,
    /// such as a second render core next to the one already chosen.
    pub(crate) async fn install_mod_guarded(
        &self,
        sources: &ContentSources,
        instance_id: Uuid,
        request: ModRequest<'_>,
        cancellation: CancellationToken,
    ) -> Result<InstanceManifest> {
        let ModRequest {
            provider,
            project_id,
            file_id,
            forbidden_projects,
        } = request;
        let instance = self.managed_instance(instance_id).await?;
        let target = FileTarget {
            minecraft_version: &instance.minecraft_version,
            loader: Some(instance.loader.loader_type),
        };
        let source = sources.get(provider)?;
        let project = source.project(project_id, cancellation.clone()).await?;
        if project.kind != ContentKind::Mod {
            return Err(DomainError::InvalidInput {
                field: "projectId",
                reason: "project is not a Minecraft mod".into(),
            });
        }
        ensure_not_installed(
            &instance,
            &format!("{provider}:{}", project.project_id),
            &project.name,
        )?;
        let (mut candidates, project_name) = match file_id {
            Some(file_id) => {
                let file = source
                    .file(project_id, file_id, cancellation.clone())
                    .await?;
                ensure_compatible(
                    &file,
                    &instance.minecraft_version,
                    instance.loader.loader_type,
                )?;
                (vec![file], project.name.clone())
            }
            None => sources
                .candidates_anywhere(&source, &project, target, &cancellation)
                .await?
                .ok_or_else(|| {
                    DomainError::Incompatible(format!(
                        "Для «{}» {NO_BUILD} {} ни на CurseForge, ни на Modrinth.",
                        project.name, instance.minecraft_version
                    ))
                })?,
        };
        let Some(mut root) = take_best(&mut candidates, target) else {
            return Err(DomainError::Incompatible(NO_BUILD.into()));
        };
        // A file whose JAR the loader would refuse gives way to the next older one.
        let mut rejected = HashSet::new();
        let mut first_problem = None;
        for _ in 0..candidate_attempts(project_id) {
            check_cancelled(&cancellation)?;
            let plan = PlannedMod {
                file: root.clone(),
                project_name: project_name.clone(),
                requires: Vec::new(),
            };
            let limits = PlanLimits {
                target,
                forbidden_projects,
                rejected: &rejected,
            };
            let unfit = match self
                .install_plan(sources, &instance, plan, limits, &cancellation)
                .await
            {
                Ok(Ok(instance)) => return Ok(instance),
                Ok(Err(unfit)) => unfit,
                // An older file may find no dependency build at all; the JAR problem says more.
                Err(DomainError::Incompatible(reason)) => {
                    return Err(DomainError::Incompatible(first_problem.unwrap_or(reason)));
                }
                Err(error) => return Err(error),
            };
            let root_key = candidate_key(&root);
            first_problem.get_or_insert(unfit.reason);
            // A planned dependency newer than the file needing it accepts gives way first.
            let replaced = unfit
                .too_new
                .filter(|key| *key != root_key)
                .unwrap_or(unfit.file_key);
            let root_unfit = replaced == root_key;
            // The same file again means nothing older is offered in its place.
            if !rejected.insert(replaced) {
                break;
            }
            if root_unfit {
                // A file the player picked is not swapped for another.
                if file_id.is_some() {
                    break;
                }
                candidates.retain(|file| !rejected.contains(&candidate_key(file)));
                let Some(older) = take_best(&mut candidates, target) else {
                    break;
                };
                root = older;
            }
        }
        Err(DomainError::Incompatible(first_problem.unwrap_or_default()))
    }

    /// Plans, downloads and commits `root` with its dependencies. A downloaded JAR the loader
    /// would refuse in this instance comes back as `Unfit` and nothing is committed.
    async fn install_plan(
        &self,
        sources: &ContentSources,
        snapshot: &InstanceManifest,
        root: PlannedMod,
        limits: PlanLimits<'_>,
        cancellation: &CancellationToken,
    ) -> Result<std::result::Result<InstanceManifest, Unfit>> {
        let mut planned = vec![root];
        // The file may come from the other site, which has its own project key.
        ensure_not_installed(snapshot, &planned[0].key(), &planned[0].project_name)?;
        let root_key = planned[0].key();
        let stage = self.stage()?;
        let prepared_mods = stage.path().join("mods");
        let staged = self
            .stage_plan(
                &mut planned,
                jar_dependencies::Stage {
                    sources,
                    snapshot,
                    limits,
                    directory: &prepared_mods,
                    cancellation,
                    updating: false,
                },
            )
            .await?;

        let _commit = self.lock_manifest(snapshot.id).await;
        // Re-read the manifest: parallel installs may have committed meanwhile.
        let mut instance = self.managed_instance(snapshot.id).await?;
        check_cancelled(cancellation)?;
        if instance.minecraft_version != snapshot.minecraft_version
            || instance.loader != snapshot.loader
        {
            return Err(DomainError::Conflict(
                "Во время загрузки изменилась версия игры или загрузчика. Повторите установку."
                    .into(),
            ));
        }
        ensure_not_installed(&instance, &root_key, &planned[0].project_name)?;
        reject_disabled_dependencies(&instance, &planned)?;
        // A shared dependency installed by a parallel request is reused, not duplicated.
        let mut reused = BTreeMap::new();
        for item in &planned {
            let key = item.key();
            if let Some(record) = installed_record(&instance, &key, &item.project_name) {
                if !record.enabled {
                    return Err(DomainError::Conflict(format!(
                        "Сначала включите «{}».",
                        item.project_name
                    )));
                }
                reused.insert(key, record.id);
            }
        }
        planned.retain(|item| !reused.contains_key(&item.key()));
        let installed = self.installed_jars(&instance).await?;
        reuse_installed(&mut planned, &staged, &instance, &installed, &mut reused)?;
        // A manually supplied library may have disappeared while downloading.
        jar_dependencies::check_current(&instance, &mut planned, &staged, &installed)?;
        // Dependencies were discovered after the mods needing them; record them first.
        planned.reverse();
        let files = planned
            .iter()
            .map(|item| item.file.clone())
            .collect::<Vec<_>>();
        reject_incompatible(&files, &enabled_projects(&instance))?;
        let keys = files.iter().map(candidate_key).collect::<Vec<_>>();
        let new = planned
            .iter()
            .zip(&keys)
            .filter_map(|(item, key)| {
                Some(NewJar {
                    file_key: key,
                    name: &item.project_name,
                    metadata: staged.get(key)?,
                })
            })
            .collect::<Vec<_>>();
        if let Err(unfit) = mod_metadata::check(
            &instance.loader,
            &instance.minecraft_version,
            &new,
            &installed,
        ) {
            return Ok(Err(unfit));
        }
        let records = planned_records(&planned, &instance.managed_mods, &root_key, &reused)?;
        instance
            .changes
            .added_mods
            .extend(records.iter().map(|item| item.id));
        instance.managed_mods.extend(records);
        instance.updated_at = Utc::now();
        let writes = files.iter().map(ModWrite::added).collect::<Vec<_>>();
        self.commit_mod_files(instance, &writes, &prepared_mods, cancellation)
            .await
            .map(Ok)
    }

    /// Mod JARs in the instance folder with their metadata, including ones put there by hand.
    async fn installed_jars(&self, instance: &InstanceManifest) -> Result<Vec<InstalledJar>> {
        let mods = checked_join(&self.instances_root, Path::new(&instance.directory_name))?
            .join("minecraft/mods");
        let loader = instance.loader.loader_type;
        let cache = self.jar_metadata.clone();
        tokio::task::spawn_blocking(move || mod_metadata::scan_mods(&mods, loader, &cache))
            .await
            .map_err(|error| DomainError::Internal(error.to_string()))?
            .map_err(io_error)
    }

    async fn commit_mod_files(
        &self,
        instance: InstanceManifest,
        writes: &[ModWrite<'_>],
        prepared_mods: &Path,
        cancellation: &CancellationToken,
    ) -> Result<InstanceManifest> {
        let target = checked_join(&self.instances_root, Path::new(&instance.directory_name))?
            .join("minecraft/mods");
        tokio::fs::create_dir_all(&target).await.map_err(io_error)?;
        let mut committed = Vec::new();
        let mut parked = Vec::new();
        let backup = target.join(format!(".backup-{}", Uuid::new_v4()));
        let mut created_backup = false;
        let result = async {
            // Keep every previous version until the complete manifest is saved.
            // Parking on this volume also handles installations on another drive.
            for old in writes.iter().filter_map(|write| write.previous.as_ref()) {
                check_cancelled(cancellation)?;
                if !has_old_file(old).await? {
                    continue;
                }
                if !created_backup {
                    tokio::fs::create_dir(&backup).await.map_err(io_error)?;
                    created_backup = true;
                }
                let saved = backup.join(old.file_name().ok_or_else(|| {
                    DomainError::Internal("missing previous mod filename".into())
                })?);
                tokio::fs::rename(old, &saved).await.map_err(io_error)?;
                parked.push((old, saved));
            }
            for write in writes {
                check_cancelled(cancellation)?;
                let filename = write.filename;
                let destination = manage::file_path(&target, filename, write.enabled)?;
                // create_new prevents overwriting a manual mod or colliding filename.
                let mut source = tokio::fs::File::open(prepared_mods.join(filename))
                    .await
                    .map_err(io_error)?;
                let mut output = tokio::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&destination)
                    .await
                    .map_err(|error| {
                        if error.kind() == std::io::ErrorKind::AlreadyExists {
                            DomainError::Conflict(format!("Файл {filename} уже есть в сборке."))
                        } else {
                            io_error(error)
                        }
                    })?;
                committed.push(destination);
                tokio::io::copy(&mut source, &mut output)
                    .await
                    .map_err(io_error)?;
                output.sync_all().await.map_err(io_error)?;
            }
            check_cancelled(cancellation)?;
            self.repository.save_manifest(&instance).await
        }
        .await;
        if let Err(error) = result {
            let mut failed = false;
            for path in committed {
                if let Err(reason) = tokio::fs::remove_file(&path).await
                    && reason.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::error!(%reason, ?path, "failed to remove staged mod");
                    failed = true;
                }
            }
            for (original, saved) in parked {
                if tokio::fs::try_exists(original).await.unwrap_or(true)
                    || tokio::fs::rename(&saved, original).await.is_err()
                {
                    tracing::error!(?original, ?saved, "could not restore previous mod");
                    failed = true;
                }
            }
            if created_backup {
                let _ = tokio::fs::remove_dir(&backup).await;
            }
            if failed {
                return Err(DomainError::Io(format!(
                    "{error}. Не удалось полностью отменить изменения. Проверьте папку {}.",
                    target.display()
                )));
            }
            return Err(error);
        }
        for (_, saved) in parked {
            if let Err(error) = tokio::fs::remove_file(&saved).await {
                tracing::warn!(%error, ?saved, "could not remove previous mod backup");
            }
        }
        if created_backup {
            let _ = tokio::fs::remove_dir(&backup).await;
        }
        Ok(instance)
    }

    pub async fn install_modpack(
        &self,
        provider: Arc<CurseForgeProvider>,
        project_id: &str,
        file_id: &str,
        display_name: String,
        directory_name: String,
        cancellation: CancellationToken,
    ) -> Result<InstanceManifest> {
        let project = provider.project(project_id, cancellation.clone()).await?;
        if project.kind != ContentKind::Modpack {
            return Err(DomainError::InvalidInput {
                field: "projectId",
                reason: "project is not a Minecraft modpack".into(),
            });
        }
        let archive_file = provider
            .file(project_id, file_id, cancellation.clone())
            .await?;
        let stage = self.stage()?;
        let (manifest, loader, unpacked) = self
            .unpack_modpack(&provider, &archive_file, stage.path(), cancellation.clone())
            .await?;
        let now = Utc::now();
        let mut instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: Uuid::new_v4(),
            display_name,
            directory_name,
            created_at: now,
            updated_at: now,
            minecraft_version: manifest.minecraft.version.clone(),
            loader,
            origin: InstanceOrigin::CurseForge {
                project_id: numeric_id(project_id)?,
                file_id: numeric_id(file_id)?,
            },
            icon: project.icon_url.map(|url| url.to_string()),
            state: InstanceState::Ready,
            managed_mods: Vec::new(),
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        instance.validate()?;
        if tokio::fs::try_exists(self.instances_root.join(&instance.directory_name))
            .await
            .map_err(io_error)?
        {
            return Err(DomainError::Conflict(
                "Папка для этой сборки уже существует. Выберите другое имя.".into(),
            ));
        }
        // Exact manifest files preserve the pack author's tested versions.
        let (files, assets, projects) = pack_files(&provider, &manifest, &cancellation).await?;
        reject_incompatible(&files, &[])?;
        let prepared = stage.path().join("prepared");
        let game = prepared.join("minecraft");
        let override_path = checked_join(&unpacked, Path::new(&manifest.overrides))?;
        if tokio::fs::try_exists(&override_path)
            .await
            .map_err(io_error)?
        {
            if !tokio::fs::metadata(&override_path)
                .await
                .map_err(io_error)?
                .is_dir()
            {
                return Err(DomainError::InvalidInput {
                    field: "overrides",
                    reason: "must be a directory".into(),
                });
            }
            tokio::fs::create_dir_all(&prepared)
                .await
                .map_err(io_error)?;
            tokio::fs::rename(override_path, &game)
                .await
                .map_err(io_error)?;
        } else {
            tokio::fs::create_dir_all(&game).await.map_err(io_error)?;
        }
        let curseforge: Arc<dyn ContentSource> = provider.clone();
        self.download_files(
            &[curseforge],
            &files,
            &game.join("mods"),
            cancellation.clone(),
        )
        .await?;
        self.install_pack_assets(
            &provider,
            &assets,
            &game,
            &stage.path().join("assets"),
            &cancellation,
        )
        .await?;
        instance.managed_mods = mod_records(&files, &projects)?;
        check_cancelled(&cancellation)?;
        self.repository
            .create_from_directory_atomic(&instance, &prepared)
            .await?;
        Ok(instance)
    }

    async fn unpack_modpack(
        &self,
        provider: &CurseForgeProvider,
        archive_file: &ContentFile,
        stage: &Path,
        cancellation: CancellationToken,
    ) -> Result<(PackManifest, LoaderSpec, PathBuf)> {
        let archive = stage.join("pack.zip");
        self.downloads
            .download(
                &provider.download_request(archive_file, archive.clone())?,
                cancellation.clone(),
            )
            .await?;
        let unpacked = stage.join("unpacked");
        self.extractor
            .extract_zip(&archive, &unpacked, &[], cancellation.clone())
            .await?;
        let manifest_path = unpacked.join("manifest.json");
        if tokio::fs::metadata(&manifest_path)
            .await
            .map_err(io_error)?
            .len()
            > 4 * 1024 * 1024
        {
            return Err(DomainError::InvalidInput {
                field: "manifest",
                reason: "modpack manifest is too large".into(),
            });
        }
        let manifest: PackManifest =
            serde_json::from_slice(&tokio::fs::read(manifest_path).await.map_err(io_error)?)
                .map_err(|error| DomainError::IntegrityFailure {
                    artifact: "CurseForge manifest.json".into(),
                    reason: error.to_string(),
                })?;
        let loader = manifest.loader()?;
        let loader_provider = self.loaders.provider(loader.loader_type).map_err(|_| {
            DomainError::Incompatible(format!(
                "Сборка использует {:?}. Сейчас лаунчер поддерживает сборки Vanilla и Fabric.",
                loader.loader_type
            ))
        })?;
        if let Some(version) = &loader.version {
            let available = loader_provider
                .versions(&manifest.minecraft.version, cancellation.clone())
                .await?;
            if !available.iter().any(|item| &item.version == version) {
                return Err(DomainError::Incompatible(format!(
                    "Версия загрузчика {version} недоступна для Minecraft {}.",
                    manifest.minecraft.version
                )));
            }
        }
        Ok((manifest, loader, unpacked))
    }

    fn stage(&self) -> Result<tempfile::TempDir> {
        tempfile::Builder::new()
            .prefix("curseforge-")
            .tempdir_in(&self.temp_root)
            .map_err(io_error)
    }

    async fn download_files(
        &self,
        sources: &[Arc<dyn ContentSource>],
        files: &[ContentFile],
        destination: &Path,
        cancellation: CancellationToken,
    ) -> Result<()> {
        // Validate the entire batch before starting any writes. The staging
        // directory is private, but may already contain the pack's overrides.
        check_cancelled(&cancellation)?;
        let has_overrides = tokio::fs::try_exists(destination).await.map_err(io_error)?;
        let mut names = HashSet::with_capacity(files.len());
        let mut requests = Vec::with_capacity(files.len());
        for file in files {
            check_cancelled(&cancellation)?;
            validate_mod_filename(&file.filename)?;
            if !names.insert(file.filename.to_lowercase()) {
                return Err(DomainError::Conflict(format!(
                    "Несколько модов используют имя {}.",
                    file.filename
                )));
            }
            let target = checked_join(destination, Path::new(&file.filename))?;
            if has_overrides && tokio::fs::try_exists(&target).await.map_err(io_error)? {
                return Err(DomainError::Conflict(format!(
                    "Файл {} уже включён в overrides сборки.",
                    file.filename
                )));
            }
            let source = sources
                .iter()
                .find(|source| source.id() == file.provider)
                .ok_or_else(|| DomainError::Internal(format!("no source for {}", file.provider)))?;
            requests.push(source.download_request(file, target)?);
        }
        let batch = cancellation.child_token();
        let mut queued = requests.into_iter();
        let mut active = stream::FuturesUnordered::new();
        let mut failure = None;
        loop {
            while active.len() < PARALLEL_MOD_DOWNLOADS && !batch.is_cancelled() {
                let Some(request) = queued.next() else { break };
                let token = batch.clone();
                active.push(async move {
                    let _slot = tokio::select! {
                        () = token.cancelled() => return check_cancelled(&token),
                        slot = self.download_slots.acquire() => {
                            slot.map_err(|error| DomainError::Internal(error.to_string()))?
                        }
                    };
                    check_cancelled(&token)?;
                    self.downloads.download(&request, token).await.map(|_| ())
                });
            }
            let Some(result) = active.next().await else {
                break;
            };
            if let Err(error) = result
                && failure.is_none()
            {
                // Let active writers flush and close their handles before the
                // caller removes the stage. Do not cancel unrelated installs.
                failure = Some(error);
                batch.cancel();
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        check_cancelled(&cancellation)
    }
}

/// Some releases of Sodium Extra require an exact Sodium build in the JAR.
fn candidate_attempts(project_id: &str) -> usize {
    if project_id == "sodium-extra" {
        8
    } else {
        CANDIDATE_ATTEMPTS
    }
}

/// Only regular files can be parked during an update. A missing file can be restored.
async fn has_old_file(path: &Path) -> Result<bool> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(DomainError::Conflict(format!(
            "Не удалось обновить мод. Путь {} занят.",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(error)),
    }
}

fn enabled_projects(instance: &InstanceManifest) -> Vec<String> {
    instance
        .managed_mods
        .iter()
        .filter(|item| item.enabled)
        .filter_map(|item| item.project_id.map(|id| id.to_string()))
        .collect()
}

/// The `CurseForge` project of a record that was saved without its title.
fn unnamed_project(record: &InstalledMod) -> Option<u64> {
    if record.project_name.is_none() && record.source == ModSource::CurseForge {
        record.project_id
    } else {
        None
    }
}

/// Every site the planned files come from, in the order downloads look them up.
fn sources_for(
    sources: &ContentSources,
    files: &[ContentFile],
) -> Result<Vec<Arc<dyn ContentSource>>> {
    let mut providers = files
        .iter()
        .map(|file| file.provider.as_str())
        .collect::<Vec<_>>();
    providers.sort_unstable();
    providers.dedup();
    providers
        .into_iter()
        .map(|provider| sources.get(provider))
        .collect()
}

pub(crate) const ALREADY_INSTALLED: &str = "Этот мод уже установлен в выбранной сборке.";
pub(crate) const ENGINE_CONFLICT: &str = "Несовместимо с выбранным ядром рендера";
/// Part of the refusal when a project has no file for the instance at all.
pub(crate) const NO_BUILD: &str = "нет версии под Minecraft";

/// A mod to install and the projects that must not end up in the instance with it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ModRequest<'a> {
    pub provider: &'a str,
    pub project_id: &'a str,
    pub file_id: Option<&'a str>,
    pub forbidden_projects: &'a [&'a str],
}

/// Stops a plan that would bring in a project the caller excluded, such as a second render core.
fn reject_forbidden(planned: &[PlannedMod], forbidden_projects: &[&str]) -> Result<()> {
    if forbidden_projects.is_empty() {
        return Ok(());
    }
    let blocked = planned.iter().find(|item| {
        let name_key = project_name_key(&item.project_name);
        (item.file.provider == "modrinth"
            && boost::project_engine(&item.file.project_id)
                .is_some_and(|engine| forbidden_projects.contains(&engine)))
            || forbidden_projects
                .iter()
                .any(|name| project_name_key(name) == name_key)
    });
    match blocked {
        Some(item) => Err(DomainError::Conflict(format!(
            "{ENGINE_CONFLICT}: нужен «{}».",
            item.project_name
        ))),
        None => Ok(()),
    }
}

/// Newest file first; each file the loader would refuse costs a download, so tries are few.
const CANDIDATE_ATTEMPTS: usize = 4;

/// What one installation attempt must respect besides the instance itself.
#[derive(Debug, Clone, Copy)]
struct PlanLimits<'a> {
    target: FileTarget<'a>,
    forbidden_projects: &'a [&'a str],
    /// Files already found unfit, as `candidate_key` names them.
    rejected: &'a HashSet<String>,
}

/// The same project is recognized by key, or by name when it came from the other site.
fn ensure_not_installed(instance: &InstanceManifest, key: &str, name: &str) -> Result<()> {
    match installed_record(instance, key, name) {
        Some(_) => Err(DomainError::Conflict(ALREADY_INSTALLED.into())),
        None => Ok(()),
    }
}

fn installed_record<'a>(
    instance: &'a InstanceManifest,
    key: &str,
    name: &str,
) -> Option<&'a InstalledMod> {
    let name = project_name_key(name);
    instance.managed_mods.iter().find(|item| {
        item.project_key().as_deref() == Some(key)
            || (!name.is_empty()
                && item
                    .project_name
                    .as_deref()
                    .is_some_and(|other| project_name_key(other) == name))
    })
}

/// Metadata of the downloaded files by `candidate_key`; files without any are left out.
async fn read_staged(
    prepared: &Path,
    files: &[ContentFile],
    loader: LoaderType,
) -> Result<HashMap<String, JarMetadata>> {
    let jobs = files
        .iter()
        .map(|file| (candidate_key(file), prepared.join(&file.filename)))
        .collect::<Vec<_>>();
    tokio::task::spawn_blocking(move || {
        jobs.into_iter()
            .filter_map(|(key, path)| Some((key, mod_metadata::read_jar(&path, loader)?)))
            .collect()
    })
    .await
    .map_err(|error| DomainError::Internal(error.to_string()))
}

/// Leaves out planned files whose mod already sits in the mods folder under another file,
/// site or title, recognized by the mod id in the JARs, and notes the records dependents link
/// to instead. The root mod found there means it is already installed.
fn reuse_installed(
    planned: &mut Vec<PlannedMod>,
    staged: &HashMap<String, JarMetadata>,
    instance: &InstanceManifest,
    installed: &[InstalledJar],
    reused: &mut BTreeMap<String, Uuid>,
) -> Result<()> {
    let Some(root_key) = planned.first().map(PlannedMod::key) else {
        return Ok(());
    };
    let mut kept: Vec<(String, &JarMetadata)> = Vec::new();
    let mut aliases = BTreeMap::new();
    let mut dropped = HashSet::new();
    for item in planned.iter() {
        let key = item.key();
        let Some(metadata) = staged.get(&candidate_key(&item.file)) else {
            continue;
        };
        // A switched-off spare copy does not matter while another copy is on.
        let copy = installed
            .iter()
            .find(|jar| jar.enabled && jar.metadata.same_mod(metadata))
            .or_else(|| installed.iter().find(|jar| jar.metadata.same_mod(metadata)));
        if let Some(copy) = copy {
            if key == root_key {
                return Err(DomainError::Conflict(ALREADY_INSTALLED.into()));
            }
            let record = instance
                .managed_mods
                .iter()
                .find(|record| record.filename.eq_ignore_ascii_case(&copy.filename));
            if !copy.enabled {
                let name = record.map_or(copy.filename.as_str(), |record| {
                    record
                        .project_name
                        .as_deref()
                        .unwrap_or(&record.display_name)
                });
                return Err(DomainError::Conflict(format!(
                    "Сначала включите «{name}»: без этого мод не запустится."
                )));
            }
            if let Some(record) = record {
                reused.insert(key.clone(), record.id);
            }
            dropped.insert(key);
        } else if let Some((first, _)) = kept.iter().find(|(_, other)| other.same_mod(metadata)) {
            aliases.insert(key.clone(), first.clone());
            dropped.insert(key);
        } else {
            kept.push((key, metadata));
        }
    }
    planned.retain(|item| !dropped.contains(&item.key()));
    for item in planned.iter_mut() {
        for key in &mut item.requires {
            if let Some(alias) = aliases.get(key) {
                key.clone_from(alias);
            }
        }
    }
    // Dependencies that only a dropped file needed are not needed any more.
    let mut needed = HashSet::from([root_key.clone()]);
    let mut pending = vec![root_key];
    while let Some(key) = pending.pop() {
        for dependency in planned
            .iter()
            .filter(|item| item.key() == key)
            .flat_map(|item| &item.requires)
        {
            if needed.insert(dependency.clone()) {
                pending.push(dependency.clone());
            }
        }
    }
    planned.retain(|item| needed.contains(&item.key()));
    Ok(())
}

/// A switched-off dependency would leave the new mod without what it needs.
fn reject_disabled_dependencies(instance: &InstanceManifest, planned: &[PlannedMod]) -> Result<()> {
    // A dependency reused during planning may have been removed while files
    // were downloading. Never commit a mod with a silently missing link.
    let available = instance
        .managed_mods
        .iter()
        .filter_map(InstalledMod::project_key)
        .chain(planned.iter().map(PlannedMod::key))
        .collect::<HashSet<_>>();
    if planned
        .iter()
        .flat_map(|item| &item.requires)
        .any(|key| !available.contains(key))
    {
        return Err(DomainError::Conflict(
            "Во время загрузки удалён необходимый мод. Повторите установку.".into(),
        ));
    }
    let disabled = instance
        .managed_mods
        .iter()
        .filter(|item| !item.enabled)
        .filter(|item| {
            item.project_key()
                .is_some_and(|key| planned.iter().any(|plan| plan.requires.contains(&key)))
        })
        .map(|item| {
            format!(
                "«{}»",
                item.project_name.as_deref().unwrap_or(&item.display_name)
            )
        })
        .collect::<Vec<_>>();
    if disabled.is_empty() {
        Ok(())
    } else {
        Err(DomainError::Conflict(format!(
            "Сначала включите {}: без этого мод не запустится.",
            disabled.join(", ")
        )))
    }
}

/// Manifest records for planned files, linked to dependencies by their project keys;
/// `reused` sends keys of dependencies left out of the plan to the records already there.
fn planned_records(
    planned: &[PlannedMod],
    existing: &[InstalledMod],
    manual_key: &str,
    reused: &BTreeMap<String, Uuid>,
) -> Result<Vec<InstalledMod>> {
    let mut ids = existing
        .iter()
        .filter_map(|item| item.project_key().map(|key| (key, item.id)))
        .collect::<BTreeMap<_, _>>();
    ids.extend(reused.iter().map(|(key, id)| (key.clone(), *id)));
    for item in planned {
        ids.insert(item.key(), Uuid::new_v4());
    }
    planned
        .iter()
        .map(|item| {
            let mut record = file_record(&item.file, ids[&item.key()])?;
            let mut linked = HashSet::new();
            record.required_dependencies = item
                .requires
                .iter()
                .filter_map(|key| ids.get(key).copied())
                .filter(|id| linked.insert(*id))
                .collect();
            record.project_name = Some(item.project_name.clone());
            record.manually_installed = item.key() == manual_key;
            Ok(record)
        })
        .collect()
}

/// Provider-specific identifiers of a downloaded file in an installed-mod record.
pub(crate) fn file_record(file: &ContentFile, id: Uuid) -> Result<InstalledMod> {
    let modrinth = file.provider == "modrinth";
    Ok(InstalledMod {
        id,
        project_id: if modrinth {
            None
        } else {
            Some(numeric_id(&file.project_id)?)
        },
        file_id: if modrinth {
            None
        } else {
            Some(numeric_id(&file.file_id)?)
        },
        modrinth_project_id: modrinth.then(|| file.project_id.clone()),
        modrinth_version_id: modrinth.then(|| file.file_id.clone()),
        project_name: None,
        display_name: file.display_name.clone(),
        filename: file.filename.clone(),
        version: Some(file.display_name.clone()),
        source: if modrinth {
            ModSource::Modrinth
        } else {
            ModSource::CurseForge
        },
        required_dependencies: Vec::new(),
        manually_installed: false,
        enabled: true,
        sha256: None,
    })
}

fn validate_mod_target(instance: &InstanceManifest) -> Result<()> {
    instance.validate()?;
    if instance.state != InstanceState::Ready || instance.loader.loader_type == LoaderType::Vanilla
    {
        return Err(DomainError::Incompatible(
            "Для модов выберите готовую сборку с загрузчиком Fabric, Forge или NeoForge.".into(),
        ));
    }
    Ok(())
}

fn ensure_compatible(file: &ContentFile, minecraft: &str, loader: LoaderType) -> Result<()> {
    if fits(
        file,
        FileTarget {
            minecraft_version: minecraft,
            loader: Some(loader),
        },
    ) {
        Ok(())
    } else {
        Err(DomainError::Incompatible(format!(
            "«{}» не подходит для Minecraft {minecraft} / {loader:?}.",
            file.display_name
        )))
    }
}

fn reject_incompatible(files: &[ContentFile], installed: &[String]) -> Result<()> {
    let projects: HashSet<&str> = files
        .iter()
        .map(|file| file.project_id.as_str())
        .chain(installed.iter().map(String::as_str))
        .collect();
    for file in files {
        if file.dependencies.iter().any(|dependency| {
            dependency.relation == DependencyRelation::Incompatible
                && projects.contains(dependency.project_id.as_str())
        }) {
            return Err(DomainError::Incompatible(format!(
                "«{}» конфликтует с другим модом сборки.",
                file.display_name
            )));
        }
    }
    Ok(())
}

fn validate_mod_filename(filename: &str) -> Result<()> {
    let stem = filename.split('.').next().unwrap_or_default();
    if !filename.to_ascii_lowercase().ends_with(".jar")
        || filename.contains(['/', '\\', ':', '<', '>', '"', '|', '?', '*'])
        || filename.chars().any(char::is_control)
        || filename.ends_with([' ', '.'])
        || matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
    {
        return Err(DomainError::InvalidInput {
            field: "filename",
            reason: "a mod must have a safe JAR filename".into(),
        });
    }
    Ok(())
}

fn numeric_id(value: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| DomainError::InvalidInput {
            field: "id",
            reason: "must be a positive integer".into(),
        })
}

/// The required files of a pack, split into mods and the resource packs, shaders and maps
/// beside them, with the title and kind of every project.
async fn pack_files(
    provider: &CurseForgeProvider,
    manifest: &PackManifest,
    cancellation: &CancellationToken,
) -> Result<(
    Vec<ContentFile>,
    Vec<PackAsset>,
    HashMap<u64, ProjectSummary>,
)> {
    check_cancelled(cancellation)?;
    let required = manifest
        .files
        .iter()
        .filter(|reference| reference.required)
        .map(|reference| (reference.project_id, reference.file_id))
        .collect::<Vec<_>>();
    // Manifests list resource packs, shaders and maps beside mods; only the project says which.
    let project_ids = required
        .iter()
        .map(|&(project, _)| project)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let lookups = stream::iter(required.into_iter().enumerate())
        .map(|(index, (project, file))| async move {
            check_cancelled(cancellation)?;
            provider
                .file(
                    &project.to_string(),
                    &file.to_string(),
                    cancellation.clone(),
                )
                .await
                .map(|file| (index, file))
        })
        .buffer_unordered(PARALLEL_PACK_LOOKUPS)
        .try_collect::<Vec<_>>();
    let summaries = async {
        match provider
            .project_summaries(
                &project_ids,
                crate::curseforge::BATCH_ATTEMPTS,
                cancellation,
            )
            .await
        {
            Ok(projects) => Ok(projects),
            Err(error) if cancellation.is_cancelled() => Err(error),
            // Without classes, JARs are taken for mods and names can be backfilled later.
            Err(error) => {
                tracing::warn!(%error, "could not look up modpack projects; taking JARs for mods");
                Ok(HashMap::new())
            }
        }
    };
    let (mut indexed, projects) = tokio::try_join!(lookups, summaries)?;
    check_cancelled(cancellation)?;
    // Completion order varies. Keep the pack author's order for installation
    // and for resolving duplicate world names.
    indexed.sort_unstable_by_key(|(index, _)| *index);
    let files = indexed.into_iter().map(|(_, file)| file).collect();
    let (mods, assets) = sort_pack_files(files, &projects)?;
    Ok((mods, assets, projects))
}

/// Splits pack files into mods and the resource packs, shaders and maps that go beside them.
/// Other classes, such as data packs, have no folder the game reads and are left out.
fn sort_pack_files(
    files: Vec<ContentFile>,
    projects: &HashMap<u64, ProjectSummary>,
) -> Result<(Vec<ContentFile>, Vec<PackAsset>)> {
    let mut mods = Vec::new();
    let mut assets = Vec::new();
    for file in files {
        let project = projects.get(&numeric_id(&file.project_id)?);
        // A project the lookup did not return is taken for a mod, as before classes were checked,
        // unless its file cannot be one: a mod is always a JAR.
        let kind = match project {
            Some(project) => project.kind,
            None if file.filename.to_ascii_lowercase().ends_with(".jar") => Some(ContentKind::Mod),
            None => None,
        };
        match kind {
            Some(ContentKind::Mod) => mods.push(file),
            Some(
                kind @ (ContentKind::ResourcePack | ContentKind::ShaderPack | ContentKind::World),
            ) => assets.push(PackAsset {
                project_name: project
                    .map_or_else(|| file.display_name.clone(), |project| project.name.clone()),
                kind,
                file,
            }),
            Some(ContentKind::Modpack) | None => {
                tracing::warn!(
                    project = %file.project_id,
                    file = %file.filename,
                    "skipping a modpack file that is not a known mod, pack, shader or map"
                );
            }
        }
    }
    Ok((mods, assets))
}

/// Records for the mods of a pack. The author chose every one of them, so none is removed later
/// as an unused dependency; project titles let the same mod from Modrinth be recognized.
fn mod_records(
    files: &[ContentFile],
    projects: &HashMap<u64, ProjectSummary>,
) -> Result<Vec<InstalledMod>> {
    let mut ids = BTreeMap::new();
    for file in files {
        if ids
            .insert(file.project_id.clone(), Uuid::new_v4())
            .is_some()
        {
            return Err(DomainError::Conflict(
                "modpack contains duplicate projects".into(),
            ));
        }
    }
    files
        .iter()
        .map(|file| {
            let mut record = file_record(file, ids[&file.project_id])?;
            record.required_dependencies = file
                .dependencies
                .iter()
                .filter(|dep| dep.relation == DependencyRelation::Required)
                .filter_map(|dep| ids.get(&dep.project_id).copied())
                .collect();
            record.project_name = projects
                .get(&numeric_id(&file.project_id)?)
                .map(|project| project.name.clone());
            record.manually_installed = true;
            Ok(record)
        })
        .collect()
}

fn check_cancelled(cancellation: &CancellationToken) -> Result<()> {
    if cancellation.is_cancelled() {
        Err(DomainError::Conflict(
            "CurseForge installation cancelled".into(),
        ))
    } else {
        Ok(())
    }
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackManifest {
    manifest_type: String,
    manifest_version: u32,
    minecraft: PackMinecraft,
    files: Vec<PackFile>,
    overrides: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackMinecraft {
    version: String,
    #[serde(default)]
    mod_loaders: Vec<PackLoader>,
}

#[derive(Debug, Deserialize)]
struct PackLoader {
    id: String,
    primary: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFile {
    #[serde(rename = "projectID")]
    project_id: u64,
    #[serde(rename = "fileID")]
    file_id: u64,
    required: bool,
}

impl PackManifest {
    fn loader(&self) -> Result<LoaderSpec> {
        if self.manifest_type != "minecraftModpack"
            || self.manifest_version != 1
            || self.minecraft.version.trim().is_empty()
            || self.files.len() > 10_000
        {
            return Err(DomainError::InvalidInput {
                field: "manifest",
                reason: "unsupported CurseForge Minecraft modpack manifest".into(),
            });
        }
        // Validate overrides even if the directory is absent.
        checked_join(Path::new("stage"), Path::new(&self.overrides))?;
        if self.minecraft.mod_loaders.is_empty() {
            return Ok(LoaderSpec::vanilla());
        }
        let primary = self
            .minecraft
            .mod_loaders
            .iter()
            .filter(|loader| loader.primary)
            .collect::<Vec<_>>();
        let selected = match primary.as_slice() {
            [loader] => *loader,
            [] if self.minecraft.mod_loaders.len() == 1 => &self.minecraft.mod_loaders[0],
            _ => {
                return Err(DomainError::InvalidInput {
                    field: "modLoaders",
                    reason: "modpack must select one primary loader".into(),
                });
            }
        };
        let (kind, version) = selected
            .id
            .split_once('-')
            .ok_or_else(|| DomainError::Incompatible("Неизвестный загрузчик сборки.".into()))?;
        let loader_type = match kind {
            "fabric" => LoaderType::Fabric,
            "forge" => LoaderType::Forge,
            "neoforge" => LoaderType::NeoForge,
            "quilt" => LoaderType::Quilt,
            _ => {
                return Err(DomainError::Incompatible(format!(
                    "Загрузчик {kind} пока не поддерживается."
                )));
            }
        };
        let loader = LoaderSpec {
            loader_type,
            version: Some(version.to_owned()),
        };
        loader.validate()?;
        Ok(loader)
    }
}

#[path = "assets.rs"]
mod assets;
#[path = "boost.rs"]
mod boost;
pub use assets::AssetRequest;
use assets::PackAsset;
pub use boost::{
    BOOST_EXTRAS, BOOST_MODS, BoostMod, BoostOptions, BoostReport, RenderEngine, render_engines,
};
#[path = "inventory.rs"]
mod inventory;
#[path = "jar_dependencies.rs"]
mod jar_dependencies;
pub use inventory::ModPreview;
#[path = "manage.rs"]
mod manage;
pub use manage::{ModUpdateReport, UpdateChoice, UpdatePreview};
#[path = "local_jars.rs"]
mod local_jars;
#[path = "mrpack.rs"]
mod mrpack;
pub use mrpack::{ExportReport, RoomMod, room_inventory, room_missing, validate_room};
#[path = "menu_mod.rs"]
mod menu_mod;
#[path = "mod_metadata.rs"]
mod mod_metadata;
fn regular(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

#[path = "server_mods.rs"]
mod server_mods;
pub use server_mods::{ServerMod, ServerPlan, server_plan};
#[path = "mod_versions.rs"]
mod mod_versions;
#[path = "skin_mod.rs"]
mod skin_mod;
pub use menu_mod::ensure_menu_mod;

#[cfg(test)]
#[path = "install_tests.rs"]
mod integration_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest() -> PackManifest {
        serde_json::from_value(serde_json::json!({ "manifestType": "minecraftModpack", "manifestVersion": 1, "minecraft": { "version": "1.20.1", "modLoaders": [{ "id": "fabric-0.16.14", "primary": true }] }, "files": [], "overrides": "overrides" })).unwrap()
    }

    #[test]
    fn reads_pinned_loader_version_and_rejects_unsafe_overrides() {
        let mut pack = manifest();
        assert_eq!(
            pack.loader().unwrap(),
            LoaderSpec {
                loader_type: LoaderType::Fabric,
                version: Some("0.16.14".into())
            }
        );
        pack.overrides = "../outside".into();
        assert!(pack.loader().is_err());
        pack.overrides = "C:\\outside".into();
        assert!(pack.loader().is_err());
    }

    #[test]
    fn rejects_ambiguous_loader_and_unknown_manifest() {
        let mut pack = manifest();
        pack.minecraft.mod_loaders.push(PackLoader {
            id: "forge-47.1.0".into(),
            primary: true,
        });
        assert!(pack.loader().is_err());
        pack.minecraft.mod_loaders.clear();
        assert_eq!(pack.loader().unwrap(), LoaderSpec::vanilla());
        pack.manifest_version = 2;
        assert!(pack.loader().is_err());
    }

    #[test]
    fn rejects_mod_path_traversal_and_executables() {
        for filename in [
            "../mod.jar",
            "mod:payload.jar",
            "installer.exe",
            "CON.jar",
            "NUL.jar",
            "mod\\a.jar",
        ] {
            assert!(validate_mod_filename(filename).is_err());
        }
        assert!(validate_mod_filename("fabric-api-0.92.0.jar").is_ok());
    }
}
