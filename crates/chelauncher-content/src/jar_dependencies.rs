//! Resolve client requirements from loader metadata as well as file listings.
//! All work stays in the installer's private stage until the entire graph is valid.
use super::{
    CurseForgeInstaller, PlanLimits, check_cancelled, enabled_projects, installed_record,
    mod_metadata::{self, InstalledJar, JarMetadata, Relation},
    read_staged, reject_disabled_dependencies, reject_forbidden, reject_incompatible, sources_for,
};
use crate::{
    planner::{PlannedMod, candidate_key, expand_from, without_files},
    sources::ContentSources,
};
use chelauncher_domain::{
    DomainError, Result,
    content::ContentKind,
    instance::{InstanceManifest, LoaderType},
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

type Staged = HashMap<String, JarMetadata>;

pub(super) struct Stage<'a> {
    pub sources: &'a ContentSources,
    pub snapshot: &'a InstanceManifest,
    pub limits: PlanLimits<'a>,
    pub directory: &'a Path,
    pub cancellation: &'a CancellationToken,
    pub updating: bool,
}

impl CurseForgeInstaller {
    /// Each pass downloads only new projects. Catalog dependencies can themselves
    /// contain JAR-only requirements, and conversely.
    pub(super) async fn stage_plan(
        &self,
        planned: &mut Vec<PlannedMod>,
        stage: Stage<'_>,
    ) -> Result<Staged> {
        let Stage {
            sources,
            snapshot,
            limits,
            directory,
            cancellation,
            updating,
        } = stage;
        let mut staged = Staged::new();
        let mut first = 0;
        let mut expected = Vec::<(String, String, String)>::new();
        let mut installed = None;
        loop {
            check_cancelled(cancellation)?;
            expand_from(
                sources,
                planned,
                first,
                &snapshot.managed_mods,
                limits.target,
                limits.rejected,
                cancellation,
            )
            .await?;
            reject_forbidden(planned, limits.forbidden_projects)?;
            reject_disabled_dependencies(snapshot, planned)?;
            let files = planned.iter().map(|m| m.file.clone()).collect::<Vec<_>>();
            reject_incompatible(&files, &enabled_projects(snapshot))?;
            let batch = &files[first..];
            self.download_files(
                &sources_for(sources, batch)?,
                batch,
                directory,
                cancellation.clone(),
            )
            .await?;
            staged.extend(read_staged(directory, batch, snapshot.loader.loader_type).await?);
            verify_candidates(&staged, &mut expected, limits.target.minecraft_version)?;
            if staged.is_empty() {
                return Ok(staged);
            }
            if installed.is_none() {
                let current = self.installed_jars(snapshot).await?;
                if !updating
                    && let Some(root) = staged.get(&candidate_key(&planned[0].file))
                    && current.iter().any(|jar| jar.metadata.same_mod(root))
                {
                    return Err(DomainError::Conflict(super::ALREADY_INSTALLED.into()));
                }
                installed = Some(current);
            }
            let missing = link_requirements(
                snapshot,
                planned,
                &staged,
                installed.as_deref().unwrap_or_default(),
            )?;
            if missing.is_empty() {
                return Ok(staged);
            }
            first = planned.len();
            let mut candidates: HashMap<String, usize> = HashMap::new();
            for (id, parents) in missing {
                check_cancelled(cancellation)?;
                let parent = planned[parents[0]].project_name.clone();
                let (slug, title) = dependency_project(&id, snapshot.loader.loader_type);
                let found = if let Some(position) = candidates.get(&slug) {
                    *position
                } else {
                    let item = resolve(sources, &slug, &title, limits, cancellation)
                        .await?
                        .ok_or_else(|| {
                            missing_error(&parent, &id, limits.target.minecraft_version)
                        })?;
                    let key = item.key();
                    // A previously inspected file with this project key did not
                    // supply the requested id. Never loop or commit a wrong guess.
                    if installed_record(snapshot, &key, &item.project_name).is_some()
                        || planned[..first].iter().any(|other| other.key() == key)
                    {
                        return Err(missing_error(&parent, &id, limits.target.minecraft_version));
                    }
                    let position =
                        if let Some(pos) = planned.iter().position(|other| other.key() == key) {
                            pos
                        } else {
                            planned.push(item);
                            planned.len() - 1
                        };
                    candidates.insert(slug, position);
                    position
                };
                let record = &planned[found];
                expected.push((candidate_key(&record.file), id, parent));
                let key = record.key();
                for index in parents {
                    add_link(&mut planned[index], &key);
                }
            }
        }
    }
}

/// A title only helps find candidates. The actual JAR must supply the exact id.
fn verify_candidates(
    staged: &Staged,
    expected: &mut Vec<(String, String, String)>,
    minecraft: &str,
) -> Result<()> {
    for (file, id, parent) in expected.drain(..) {
        if !staged
            .get(&file)
            .is_some_and(|metadata| supplies(metadata, &id))
        {
            return Err(missing_error(&parent, &id, minecraft));
        }
    }
    Ok(())
}

fn missing_error(parent: &str, id: &str, minecraft: &str) -> DomainError {
    DomainError::Incompatible(format!(
        "Для «{parent}» требуется «{id}». Совместимый файл для Minecraft {minecraft} не найден."
    ))
}

fn supplies(metadata: &JarMetadata, id: &str) -> bool {
    metadata
        .mods
        .iter()
        .chain(&metadata.bundled)
        .any(|m| m.id == id)
}

fn add_link(item: &mut PlannedMod, key: &str) {
    if !item.requires.iter().any(|s| s == key) && key != item.key() {
        item.requires.push(key.to_owned());
    }
}

/// A manually copied JAR can satisfy a dependency but has no manifest key.
#[derive(Default)]
struct Providers<T> {
    active: HashMap<String, Option<T>>,
    disabled: HashSet<String>,
}

impl<T: Clone> Providers<T> {
    fn add(&mut self, jar: &JarMetadata, key: Option<&T>, enabled: bool) {
        for entry in &jar.mods {
            if enabled {
                self.active.insert(entry.id.clone(), key.cloned());
            } else {
                self.disabled.insert(entry.id.clone());
            }
        }
        for entry in &jar.bundled {
            if enabled {
                self.active
                    .entry(entry.id.clone())
                    .or_insert_with(|| key.cloned());
            } else {
                self.disabled.insert(entry.id.clone());
            }
        }
    }
}

/// Validate the final set under the manifest lock, after any parallel installations.
pub(super) fn check_current(
    instance: &InstanceManifest,
    planned: &mut [PlannedMod],
    staged: &Staged,
    installed: &[InstalledJar],
) -> Result<()> {
    let missing = link_requirements(instance, planned, staged, installed)?;
    if let Some((id, parents)) = missing.first_key_value() {
        return Err(missing_error(
            &planned[parents[0]].project_name,
            id,
            &instance.minecraft_version,
        ));
    }
    Ok(())
}

/// Build manifest edges for requirements that the catalogs did not record.
/// Return missing ids grouped by their dependants to download a shared library once.
fn link_requirements(
    instance: &InstanceManifest,
    planned: &mut [PlannedMod],
    staged: &Staged,
    installed: &[InstalledJar],
) -> Result<BTreeMap<String, Vec<usize>>> {
    let builtin = mod_metadata::builtin_ids(&instance.loader, &instance.minecraft_version);
    let mut available = Providers::default();
    let replacing = planned.iter().map(PlannedMod::key).collect::<HashSet<_>>();
    for file in installed {
        let key = instance
            .managed_mods
            .iter()
            .find(|m| m.filename.eq_ignore_ascii_case(&file.filename))
            .and_then(chelauncher_domain::instance::InstalledMod::project_key);
        if key.as_ref().is_some_and(|id| replacing.contains(id)) {
            continue;
        }
        available.add(&file.metadata, key.as_ref(), file.enabled);
    }
    for item in planned.iter() {
        if let Some(jar) = staged.get(&candidate_key(&item.file)) {
            available.add(jar, Some(&item.key()), true);
        }
    }
    let mut missing = BTreeMap::<String, Vec<usize>>::new();
    for (index, item) in planned.iter_mut().enumerate() {
        let Some(jar) = staged.get(&candidate_key(&item.file)) else {
            continue;
        };
        for requirement in &jar.requirements {
            let id = &requirement.id;
            if requirement.relation != Relation::Depends
                || builtin.contains(id.as_str())
                || supplies(jar, id)
            {
                continue;
            }
            if let Some(found) = available.active.get(id) {
                if let Some(key) = found {
                    add_link(item, key);
                }
            } else if available.disabled.contains(id) {
                return Err(DomainError::Conflict(format!(
                    "Для «{}» нужен выключенный мод «{id}». Сначала включите его в сборке.",
                    item.project_name
                )));
            } else {
                missing.entry(id.clone()).or_default().push(index);
            }
        }
    }
    Ok(missing)
}

/// Names that differ between the loader and the official catalog entry.
/// Fabric API provides its individual module ids in the same distribution.
fn dependency_project(id: &str, loader: LoaderType) -> (String, String) {
    let slug = id.replace('_', "-");
    let known = match slug.as_str() {
        "fabric" | "fabric-api" | "fabric-api-base" => ("fabric-api", "Fabric API"),
        "cloth-config" | "cloth-config2" => ("cloth-config", "Cloth Config API"),
        "architectury" => ("architectury-api", "Architectury API"),
        "fabric-language-kotlin" => ("fabric-language-kotlin", "Fabric Language Kotlin"),
        "forgeconfigapiport" => ("forge-config-api-port", "Forge Config API Port"),
        "yet-another-config-lib-v3" | "yet-another-config-lib" => ("yacl", "YetAnotherConfigLib"),
        "kotlinforforge" => ("kotlin-for-forge", "Kotlin for Forge"),
        "geckolib" => ("geckolib", "GeckoLib"),
        "cardinal-components-base" => ("cardinal-components-api", "Cardinal Components API"),
        "qsl" | "quilted-fabric-api" => ("qsl", "Quilted Fabric API"),
        _ if slug.starts_with("fabric-")
            && matches!(loader, LoaderType::Fabric | LoaderType::Quilt)
            && (slug.contains("-v") || slug.ends_with("-api") || slug.contains("-api-")) =>
        {
            ("fabric-api", "Fabric API")
        }
        _ if slug.starts_with("cardinal-components-") => {
            ("cardinal-components-api", "Cardinal Components API")
        }
        _ => return (slug.clone(), slug.replace('-', " ")),
    };
    (known.0.into(), known.1.into())
}

async fn resolve(
    sources: &ContentSources,
    slug: &str,
    title: &str,
    limits: PlanLimits<'_>,
    cancellation: &CancellationToken,
) -> Result<Option<PlannedMod>> {
    if slug.is_empty()
        || slug.len() > 64
        || !slug.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return Ok(None);
    }
    let mr = sources.get("modrinth")?;
    let (source, project) = match mr.project(slug, cancellation.clone()).await {
        Ok(project) if project.kind == ContentKind::Mod => (mr, project),
        _ => {
            check_cancelled(cancellation)?;
            let Some(found) = sources
                .counterpart("", title, ContentKind::Mod, limits.target, cancellation)
                .await
            else {
                check_cancelled(cancellation)?;
                return Ok(None);
            };
            found
        }
    };
    let source = without_files(source, limits.rejected);
    let file = sources
        .file_anywhere(&source, &project, limits.target, cancellation)
        .await?;
    Ok(file.map(|(file, project_name)| PlannedMod {
        file,
        project_name,
        requires: Vec::new(),
    }))
}

/// Older manifests only store the site's dependency list. A client on disk
/// may also be a manual JAR, which has no manifest id. Reconstruct the extra
/// edges for this operation without adopting or rewriting any user files.
#[derive(Default)]
pub(super) struct LocalLinks {
    clients: HashMap<Uuid, Vec<Client>>,
    disabled: HashMap<Uuid, String>,
}

struct Client {
    id: Option<Uuid>,
    enabled: bool,
    name: String,
}

impl LocalLinks {
    pub(super) fn read(instance: &InstanceManifest, installed: &[InstalledJar]) -> Self {
        let records = instance
            .managed_mods
            .iter()
            .map(|record| (record.filename.to_lowercase(), record.id))
            .collect::<HashMap<_, _>>();
        let mut providers = Providers::<Uuid>::default();
        for jar in installed {
            providers.add(
                &jar.metadata,
                records.get(&jar.filename.to_lowercase()),
                jar.enabled,
            );
        }
        let builtin = mod_metadata::builtin_ids(&instance.loader, &instance.minecraft_version);
        let mut links = Self::default();
        for jar in installed {
            let client = records.get(&jar.filename.to_lowercase()).copied();
            let mut seen = HashSet::new();
            for rule in &jar.metadata.requirements {
                if rule.relation != Relation::Depends
                    || builtin.contains(rule.id.as_str())
                    || supplies(&jar.metadata, &rule.id)
                {
                    continue;
                }
                if let Some(owner) = providers.active.get(&rule.id) {
                    if let Some(id) = *owner
                        && client != Some(id)
                        && seen.insert(id)
                    {
                        let name = jar
                            .metadata
                            .mods
                            .first()
                            .and_then(|item| item.name.as_deref())
                            .unwrap_or(&jar.filename);
                        links.clients.entry(id).or_default().push(Client {
                            id: client,
                            enabled: jar.enabled,
                            name: name.into(),
                        });
                    }
                } else if let Some(id) = client
                    && providers.disabled.contains(&rule.id)
                {
                    links.disabled.entry(id).or_insert_with(|| rule.id.clone());
                }
            }
        }
        links
    }

    pub(super) fn required_by(&self, id: Uuid, removing: bool, removed: &[Uuid]) -> Option<&str> {
        self.clients
            .get(&id)?
            .iter()
            .find(|client| {
                (removing || client.enabled) && client.id.is_none_or(|id| !removed.contains(&id))
            })
            .map(|client| client.name.as_str())
    }

    pub(super) fn check_toggle(&self, id: Uuid, enabled: bool) -> Result<()> {
        if enabled {
            if let Some(needed) = self.disabled.get(&id) {
                return Err(DomainError::Conflict(format!(
                    "Сначала включите «{needed}»."
                )));
            }
        } else if let Some(client) = self.required_by(id, false, &[]) {
            return Err(DomainError::Conflict(format!(
                "Этот мод нужен для «{client}». Сначала выключите его."
            )));
        }
        Ok(())
    }
}
