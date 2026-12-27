//! Picks the files for a mod and its required dependencies across `CurseForge` and Modrinth.

use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::Arc,
};

use async_trait::async_trait;
use chelauncher_core::{ContentProvider, DownloadRequest};
use chelauncher_domain::{
    DomainError, Result,
    content::{
        ContentDetails, ContentFile, ContentKind, ContentPage, ContentProject, ContentSearchQuery,
        DependencyRelation,
    },
    instance::{InstalledMod, LoaderType, normalized_project_name},
};
use tokio_util::sync::CancellationToken;

use crate::sources::{ContentSource, ContentSources, FileTarget};

/// One file to install, with the projects it needs written as provider-qualified keys.
#[derive(Debug, Clone)]
pub struct PlannedMod {
    pub file: ContentFile,
    pub project_name: String,
    pub requires: Vec<String>,
}

impl PlannedMod {
    pub fn key(&self) -> String {
        format!("{}:{}", self.file.provider, self.file.project_id)
    }
}

/// Already installed mods, findable by key and by project name.
struct Installed {
    keys: BTreeMap<String, String>,
    names: BTreeMap<String, String>,
}

impl Installed {
    fn new(mods: &[InstalledMod]) -> Self {
        let mut keys = BTreeMap::new();
        let mut names = BTreeMap::new();
        for item in mods {
            let Some(key) = item.project_key() else {
                continue;
            };
            keys.insert(key.clone(), key.clone());
            if let Some(name) = item.project_name.as_deref().map(project_name_key)
                && !name.is_empty()
            {
                names.insert(name, key);
            }
        }
        Self { keys, names }
    }
}

/// Adds the required dependencies of every planned file, reusing installed and planned projects.
pub async fn expand_dependencies(
    sources: &ContentSources,
    planned: &mut Vec<PlannedMod>,
    installed: &[InstalledMod],
    target: FileTarget<'_>,
    cancellation: &CancellationToken,
) -> Result<()> {
    expand_dependencies_except(
        sources,
        planned,
        installed,
        target,
        &HashSet::new(),
        cancellation,
    )
    .await
}

/// Like `expand_dependencies`, but never picks the files in `rejected` (see `candidate_key`).
pub(crate) async fn expand_dependencies_except(
    sources: &ContentSources,
    planned: &mut Vec<PlannedMod>,
    installed: &[InstalledMod],
    target: FileTarget<'_>,
    rejected: &HashSet<String>,
    cancellation: &CancellationToken,
) -> Result<()> {
    expand_from(
        sources,
        planned,
        0,
        installed,
        target,
        rejected,
        cancellation,
    )
    .await
}

/// Expand only the newly added files. Earlier rows may already carry additional JAR links.
pub(crate) async fn expand_from(
    sources: &ContentSources,
    planned: &mut Vec<PlannedMod>,
    mut index: usize,
    installed: &[InstalledMod],
    target: FileTarget<'_>,
    rejected: &HashSet<String>,
    cancellation: &CancellationToken,
) -> Result<()> {
    let known = Installed::new(installed);
    // Aliases send a dependency key from one site to the project that satisfies it.
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for item in planned.iter() {
        aliases.insert(item.key(), item.key());
        names.insert(project_name_key(&item.project_name), item.key());
    }
    while index < planned.len() {
        let provider = planned[index].file.provider.clone();
        let dependencies = planned[index]
            .file
            .dependencies
            .iter()
            .filter(|dependency| dependency.relation == DependencyRelation::Required)
            .map(|dependency| (dependency.project_id.clone(), dependency.version_id.clone()))
            .collect::<Vec<_>>();
        let mut requires = Vec::new();
        for (dependency, linked) in dependencies {
            if cancellation.is_cancelled() {
                return Err(DomainError::Conflict(
                    "dependency resolution cancelled".into(),
                ));
            }
            let linked_file = match (provider.as_str(), dependency.as_str(), linked.as_deref()) {
                ("modrinth", "", Some(version)) => {
                    Some(sources.linked_version(version, cancellation).await?)
                }
                _ => None,
            };
            let dependency = linked_file
                .as_ref()
                .map_or(dependency, |file| file.project_id.clone());
            let key = format!("{provider}:{dependency}");
            if let Some(found) = known.keys.get(&key).or_else(|| aliases.get(&key)) {
                requires.push(found.clone());
                continue;
            }
            let source = without_files(sources.get(&provider)?, rejected);
            let project = source.project(&dependency, cancellation.clone()).await?;
            let name = project_name_key(&project.name);
            if let Some(found) = known.names.get(&name).or_else(|| names.get(&name)) {
                aliases.insert(key, found.clone());
                requires.push(found.clone());
                continue;
            }
            let mut project = project;
            project.kind = ContentKind::Mod;
            let pinned = if let Some(file) = linked_file {
                (file.download_url.is_some()
                    && crate::sources::fits(&file, target)
                    && !rejected.contains(&candidate_key(&file)))
                .then_some(file)
            } else {
                pinned_file(
                    &source,
                    &dependency,
                    linked.as_deref(),
                    target,
                    rejected,
                    cancellation,
                )
                .await
            };
            let (file, project_name) = match pinned {
                Some(file) => (file, project.name.clone()),
                None => sources
                    .file_anywhere(&source, &project, target, cancellation)
                    .await?
                    .ok_or_else(|| {
                        DomainError::Incompatible(format!(
                            "Нужен мод «{}», но для Minecraft {} его нет ни на CurseForge, ни на Modrinth.",
                            project.name, target.minecraft_version
                        ))
                    })?,
            };
            let item = PlannedMod {
                file,
                project_name,
                requires: Vec::new(),
            };
            let resolved = item.key();
            aliases.insert(key, resolved.clone());
            aliases.insert(resolved.clone(), resolved.clone());
            names.insert(name, resolved.clone());
            requires.push(resolved.clone());
            if !planned.iter().any(|p| p.key() == resolved) {
                planned.push(item);
            }
        }
        requires.retain(|key| key != &planned[index].key());
        requires.sort_unstable();
        requires.dedup();
        planned[index].requires = requires;
        index += 1;
    }
    Ok(())
}

/// The build of a dependency that Modrinth links for the file needing it, when it fits and was not
/// refused; some mods accept only that build. A failed lookup falls back to the newest file.
async fn pinned_file(
    source: &Arc<dyn ContentSource>,
    project_id: &str,
    version_id: Option<&str>,
    target: FileTarget<'_>,
    rejected: &HashSet<String>,
    cancellation: &CancellationToken,
) -> Option<ContentFile> {
    let version_id = version_id?;
    let file = match source
        .file(project_id, version_id, cancellation.clone())
        .await
    {
        Ok(file) => file,
        Err(error) => {
            tracing::debug!(%error, project_id, version_id, "linked dependency build is unavailable");
            return None;
        }
    };
    (file.download_url.is_some()
        && crate::sources::fits(&file, target)
        && !rejected.contains(&candidate_key(&file)))
    .then_some(file)
}

/// A project title for recognizing the same project on both sites. `CurseForge` titles often end
/// with the loaders, as in "Cloth Config API (Fabric/Forge/NeoForge)", where Modrinth has none.
pub(crate) fn project_name_key(name: &str) -> String {
    normalized_project_name(title_without_loaders(name))
}

/// The title with the trailing loader lists cut off, for looking the project up by name on the
/// other site: Modrinth finds nothing for "Cloth Config API (Fabric/Forge/NeoForge)".
pub(crate) fn title_without_loaders(name: &str) -> &str {
    let mut name = name.trim();
    while let Some(shorter) = without_loader_suffix(name) {
        name = shorter;
    }
    name
}

fn without_loader_suffix(name: &str) -> Option<&str> {
    let open = match name.chars().last()? {
        ')' => '(',
        ']' => '[',
        _ => return None,
    };
    let start = name.rfind(open)?;
    let words = name[start + 1..name.len() - 1]
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect::<Vec<_>>();
    let loader = |word: &str| matches!(word, "fabric" | "forge" | "neoforge" | "quilt");
    let rest = name[..start].trim_end();
    (!rest.is_empty()
        && words.iter().any(|word| loader(word))
        && words
            .iter()
            .all(|word| loader(word) || matches!(word.as_str(), "neo" | "and")))
    .then_some(rest)
}

/// Identifies one file of one site, for leaving it out of the next pick.
pub(crate) fn candidate_key(file: &ContentFile) -> String {
    format!("{}:{}", file.provider, file.file_id)
}

/// `source` with the `rejected` files hidden, so file selection falls back to older ones.
pub(crate) fn without_files(
    source: Arc<dyn ContentSource>,
    rejected: &HashSet<String>,
) -> Arc<dyn ContentSource> {
    let prefix = format!("{}:", source.id());
    let hidden = rejected
        .iter()
        .filter(|key| key.starts_with(&prefix))
        .cloned()
        .collect::<HashSet<_>>();
    if hidden.is_empty() {
        source
    } else {
        Arc::new(WithoutFiles {
            inner: source,
            hidden,
        })
    }
}

struct WithoutFiles {
    inner: Arc<dyn ContentSource>,
    hidden: HashSet<String>,
}

#[async_trait]
impl ContentProvider for WithoutFiles {
    fn id(&self) -> &'static str {
        self.inner.id()
    }

    async fn search(
        &self,
        query: &ContentSearchQuery,
        cancellation: CancellationToken,
    ) -> Result<ContentPage<ContentProject>> {
        self.inner.search(query, cancellation).await
    }

    async fn project(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentProject> {
        self.inner.project(project_id, cancellation).await
    }

    async fn details(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentDetails> {
        self.inner.details(project_id, cancellation).await
    }

    async fn files(
        &self,
        project_id: &str,
        minecraft_version: Option<&str>,
        loader: Option<LoaderType>,
        cancellation: CancellationToken,
    ) -> Result<Vec<ContentFile>> {
        let mut files = self
            .inner
            .files(project_id, minecraft_version, loader, cancellation)
            .await?;
        files.retain(|file| !self.hidden.contains(&candidate_key(file)));
        Ok(files)
    }

    async fn file(
        &self,
        project_id: &str,
        file_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentFile> {
        self.inner.file(project_id, file_id, cancellation).await
    }
}

impl ContentSource for WithoutFiles {
    fn download_request(
        &self,
        file: &ContentFile,
        destination: PathBuf,
    ) -> Result<DownloadRequest> {
        self.inner.download_request(file, destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_lists_in_titles_do_not_hide_the_same_project() {
        assert_eq!(
            project_name_key("Cloth Config API (Fabric/Forge/NeoForge)"),
            project_name_key("Cloth Config API")
        );
        assert_eq!(
            project_name_key("Puzzles Lib [Forge & Fabric]"),
            "puzzleslib"
        );
        assert_eq!(
            project_name_key("Some Mod (Neo Forge and Fabric)"),
            "somemod"
        );
        // Only loader lists go; other parentheses and loader names in titles stay.
        assert_eq!(
            project_name_key("YetAnotherConfigLib (YACL)"),
            "yetanotherconfiglibyacl"
        );
        assert_eq!(project_name_key("Fabric API"), "fabricapi");
        assert_eq!(project_name_key("(Fabric)"), "fabric");
        assert_eq!(project_name_key("Create Fabric"), "createfabric");
    }

    #[test]
    fn titles_lose_only_their_loader_lists() {
        assert_eq!(
            title_without_loaders(" Cloth Config API (Fabric/Forge/NeoForge) "),
            "Cloth Config API"
        );
        assert_eq!(
            title_without_loaders("Puzzles Lib [Forge & Fabric] (Quilt)"),
            "Puzzles Lib"
        );
        assert_eq!(
            title_without_loaders("YetAnotherConfigLib (YACL)"),
            "YetAnotherConfigLib (YACL)"
        );
        assert_eq!(title_without_loaders("(Fabric)"), "(Fabric)");
    }
}
