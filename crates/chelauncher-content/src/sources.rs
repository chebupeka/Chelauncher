//! `CurseForge` and Modrinth behind one catalog: merged search and fallback to the other site.

use std::{cmp::Reverse, collections::HashSet, path::PathBuf, sync::Arc};

use chelauncher_core::{ContentProvider, DownloadRequest};
use chelauncher_domain::{
    DomainError, Result,
    content::{
        ContentDetails, ContentFile, ContentKind, ContentPage, ContentProject, ContentSearchQuery,
        ReleaseChannel,
    },
    instance::LoaderType,
};
use tokio_util::sync::CancellationToken;

use crate::{
    CurseForgeProvider, ModrinthProvider,
    planner::{project_name_key, title_without_loaders},
};

/// A catalog the launcher can also download from.
pub trait ContentSource: ContentProvider {
    fn download_request(&self, file: &ContentFile, destination: PathBuf)
    -> Result<DownloadRequest>;
}

impl ContentSource for CurseForgeProvider {
    fn download_request(
        &self,
        file: &ContentFile,
        destination: PathBuf,
    ) -> Result<DownloadRequest> {
        CurseForgeProvider::download_request(self, file, destination)
    }
}

impl ContentSource for ModrinthProvider {
    fn download_request(
        &self,
        file: &ContentFile,
        destination: PathBuf,
    ) -> Result<DownloadRequest> {
        ModrinthProvider::download_request(self, file, destination)
    }
}

/// What a file has to fit: the game version and, for mods, the loader.
#[derive(Debug, Clone, Copy)]
pub struct FileTarget<'a> {
    pub minecraft_version: &'a str,
    /// `None` for resource packs, shaders and maps, which do not depend on a loader.
    pub loader: Option<LoaderType>,
}

#[derive(Clone)]
pub struct ContentSources {
    curseforge: Option<Arc<CurseForgeProvider>>,
    modrinth: Arc<ModrinthProvider>,
}

impl std::fmt::Debug for ContentSources {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ContentSources")
            .field("curseforge", &self.curseforge.is_some())
            .finish_non_exhaustive()
    }
}

impl ContentSources {
    pub fn new(
        curseforge: Option<Arc<CurseForgeProvider>>,
        modrinth: Arc<ModrinthProvider>,
    ) -> Self {
        Self {
            curseforge,
            modrinth,
        }
    }

    pub(crate) async fn linked_version(
        &self,
        id: &str,
        cancellation: &CancellationToken,
    ) -> Result<ContentFile> {
        self.modrinth.version_file(id, cancellation).await
    }

    pub fn get(&self, provider: &str) -> Result<Arc<dyn ContentSource>> {
        match provider {
            "modrinth" => Ok(self.modrinth.clone()),
            "curseforge" => self
                .curseforge
                .clone()
                .map(|source| source as Arc<dyn ContentSource>)
                .ok_or(DomainError::AuthenticationRequired("CurseForge")),
            other => Err(DomainError::InvalidInput {
                field: "provider",
                reason: format!("unknown content provider {other}"),
            }),
        }
    }

    /// The `CurseForge` catalog itself, for lookups only it offers; `None` without an API key.
    pub(crate) fn curseforge(&self) -> Option<&Arc<CurseForgeProvider>> {
        self.curseforge.as_ref()
    }

    /// `CurseForge` first: it has the larger Minecraft catalog; Modrinth fills the gaps.
    fn all(&self) -> Vec<Arc<dyn ContentSource>> {
        let mut sources: Vec<Arc<dyn ContentSource>> = Vec::new();
        if let Some(curseforge) = &self.curseforge {
            sources.push(curseforge.clone());
        }
        sources.push(self.modrinth.clone());
        sources
    }

    /// Results of both sites; a project published on both is shown once.
    pub async fn search(
        &self,
        query: &ContentSearchQuery,
        cancellation: CancellationToken,
    ) -> Result<ContentPage<ContentProject>> {
        let sources = self.all();
        let pages = futures_util::future::join_all(
            sources
                .iter()
                .map(|source| source.search(query, cancellation.clone())),
        )
        .await;
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut total = 0;
        let mut first_error = None;
        let mut succeeded = false;
        for page in pages {
            match page {
                Ok(page) => {
                    succeeded = true;
                    total += page.total_count;
                    for item in page.items {
                        let name = project_name_key(&item.name);
                        if name.is_empty() || seen.insert(name) {
                            items.push(item);
                        }
                    }
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                }
            }
        }
        if !succeeded && let Some(error) = first_error {
            return Err(error);
        }
        Ok(ContentPage {
            items,
            page: query.page,
            page_size: query.page_size,
            total_count: total,
        })
    }

    pub async fn details(
        &self,
        provider: &str,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentDetails> {
        self.get(provider)?.details(project_id, cancellation).await
    }

    /// The same project published on another site, recognized by its name.
    pub async fn counterpart(
        &self,
        provider: &str,
        name: &str,
        kind: ContentKind,
        target: FileTarget<'_>,
        cancellation: &CancellationToken,
    ) -> Option<(Arc<dyn ContentSource>, ContentProject)> {
        let wanted = project_name_key(name);
        if wanted.is_empty() {
            return None;
        }
        let query = counterpart_query(name, kind, target);
        for source in self
            .all()
            .into_iter()
            .filter(|source| source.id() != provider)
        {
            // A failing site only means there is nothing to fall back to there.
            let Ok(page) = source.search(&query, cancellation.clone()).await else {
                continue;
            };
            if let Some(project) = page
                .items
                .into_iter()
                .find(|item| project_name_key(&item.name) == wanted)
            {
                return Some((source, project));
            }
        }
        None
    }

    /// Newest downloadable file that fits; releases are preferred over betas and alphas.
    pub async fn best_file(
        &self,
        source: &Arc<dyn ContentSource>,
        project_id: &str,
        target: FileTarget<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Option<ContentFile>> {
        let files = Self::files_for(source, project_id, target, cancellation).await?;
        Ok(pick_file(files, target))
    }

    async fn files_for(
        source: &Arc<dyn ContentSource>,
        project_id: &str,
        target: FileTarget<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Vec<ContentFile>> {
        // Each site widens Quilt to Fabric itself; without the filter Modrinth also returns
        // plugin and datapack builds.
        let filter = target
            .loader
            .filter(|loader| *loader != LoaderType::Vanilla);
        let files = match source
            .files(
                project_id,
                Some(target.minecraft_version),
                filter,
                cancellation.clone(),
            )
            .await
        {
            Ok(files) => files,
            Err(DomainError::NotFound { .. }) => Vec::new(),
            Err(error) => return Err(error),
        };
        Ok(files)
    }

    /// Picks a fitting file on the given site, or on another site when that one has none.
    pub async fn file_anywhere(
        &self,
        source: &Arc<dyn ContentSource>,
        project: &ContentProject,
        target: FileTarget<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Option<(ContentFile, String)>> {
        Ok(self
            .candidates_anywhere(source, project, target, cancellation)
            .await?
            .and_then(|(mut files, name)| take_best(&mut files, target).map(|file| (file, name))))
    }

    /// Keep a single response for all retries if the loader refuses the first JAR.
    pub(crate) async fn candidates_anywhere(
        &self,
        source: &Arc<dyn ContentSource>,
        project: &ContentProject,
        target: FileTarget<'_>,
        cancellation: &CancellationToken,
    ) -> Result<Option<(Vec<ContentFile>, String)>> {
        let files = candidates(
            Self::files_for(source, &project.project_id, target, cancellation).await?,
            target,
        );
        if !files.is_empty() {
            return Ok(Some((files, project.name.clone())));
        }
        let Some((other, twin)) = self
            .counterpart(
                source.id(),
                &project.name,
                project.kind,
                target,
                cancellation,
            )
            .await
        else {
            return Ok(None);
        };
        let files = candidates(
            Self::files_for(&other, &twin.project_id, target, cancellation).await?,
            target,
        );
        Ok((!files.is_empty()).then_some((files, twin.name)))
    }
}

/// A search for `name` on another site. `CurseForge` titles often end with the loaders, and
/// Modrinth finds nothing for a title with them, so they are left out of the text.
fn counterpart_query(name: &str, kind: ContentKind, target: FileTarget<'_>) -> ContentSearchQuery {
    ContentSearchQuery {
        kind,
        text: title_without_loaders(name).into(),
        minecraft_version: Some(target.minecraft_version.into()),
        loader: target
            .loader
            .filter(|loader| *loader != LoaderType::Vanilla),
        category: None,
        page: 0,
        page_size: 10,
    }
}

pub fn fits(file: &ContentFile, target: FileTarget<'_>) -> bool {
    file.minecraft_versions
        .iter()
        .any(|version| version == target.minecraft_version)
        && match target.loader {
            None | Some(LoaderType::Vanilla) => true,
            Some(loader) => {
                file.loaders.iter().any(|item| loader.accepts(*item))
                    // Old CurseForge files carry no loader tag. Modrinth always names one, so an
                    // empty list there means a plugin, datapack or pack, not a mod.
                    || (file.loaders.is_empty() && file.provider == "curseforge")
            }
        }
}

fn pick_file(files: Vec<ContentFile>, target: FileTarget<'_>) -> Option<ContentFile> {
    take_best(&mut candidates(files, target), target)
}

fn candidates(mut files: Vec<ContentFile>, target: FileTarget<'_>) -> Vec<ContentFile> {
    let rank = |channel: ReleaseChannel| match channel {
        ReleaseChannel::Release => 0,
        ReleaseChannel::Beta => 1,
        ReleaseChannel::Alpha => 2,
    };
    files.retain(|file| file.download_url.is_some() && fits(file, target));
    // Stable sort preserves Modrinth's newest-first order, including all-digit IDs.
    files.sort_by_key(|file| {
        let order = if file.provider == "curseforge" {
            file.file_id.parse::<u64>().unwrap_or(0)
        } else {
            0
        };
        (rank(file.channel), Reverse(order))
    });
    files
}

pub(crate) fn take_best(
    files: &mut Vec<ContentFile>,
    target: FileTarget<'_>,
) -> Option<ContentFile> {
    let best = files.first()?;
    // Quilt runs Fabric builds too, but a Quilt build of the same release is the one its author
    // made for Quilt. An older Quilt build never wins over a newer Fabric one.
    if target.loader == Some(LoaderType::Quilt)
        && !best.loaders.contains(&LoaderType::Quilt)
        && let Some(native) = files.iter().position(|file| {
            file.channel == best.channel
                && file.loaders.contains(&LoaderType::Quilt)
                && same_release(&best.filename, &best.display_name, file)
        })
    {
        return Some(files.remove(native));
    }
    Some(files.remove(0))
}

/// Whether `file` is the release named by `filename` and `display_name`, maybe built for another
/// loader, as "voicechat-quilt-1.20.1-2.6.27.jar" is for "voicechat-fabric-1.20.1-2.6.27.jar".
/// Names without a version number tell nothing about the release.
pub(crate) fn same_release(filename: &str, display_name: &str, file: &ContentFile) -> bool {
    let (name, shown) = (release_words(filename), release_words(display_name));
    name.iter()
        .chain(&shown)
        .any(|word| word.chars().any(|character| character.is_ascii_digit()))
        && name == release_words(&file.filename)
        && shown == release_words(&file.display_name)
}

/// The words of a file name or title, without the loader names in it.
fn release_words(name: &str) -> Vec<String> {
    name.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .filter(|word| !matches!(word.as_str(), "fabric" | "quilt" | "forge" | "neoforge"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(
        id: &str,
        channel: ReleaseChannel,
        versions: &[&str],
        loaders: &[LoaderType],
        url: bool,
    ) -> ContentFile {
        ContentFile {
            provider: "curseforge".into(),
            project_id: "1".into(),
            file_id: id.into(),
            display_name: id.into(),
            filename: format!("{id}.jar"),
            channel,
            minecraft_versions: versions.iter().map(|value| (*value).into()).collect(),
            loaders: loaders.to_vec(),
            dependencies: Vec::new(),
            length: 1,
            download_url: url
                .then(|| url::Url::parse("https://edge.forgecdn.net/files/1/1/a.jar").unwrap()),
            sha1: None,
        }
    }

    #[test]
    fn picks_newest_downloadable_release_for_the_target() {
        let target = FileTarget {
            minecraft_version: "1.20.1",
            loader: Some(LoaderType::Quilt),
        };
        let files = vec![
            file(
                "10",
                ReleaseChannel::Release,
                &["1.20.1"],
                &[LoaderType::Fabric],
                true,
            ),
            file(
                "30",
                ReleaseChannel::Beta,
                &["1.20.1"],
                &[LoaderType::Fabric],
                true,
            ),
            file(
                "20",
                ReleaseChannel::Release,
                &["1.20.1"],
                &[LoaderType::Quilt],
                true,
            ),
            file(
                "40",
                ReleaseChannel::Release,
                &["1.20.1"],
                &[LoaderType::Fabric],
                false,
            ),
            file(
                "50",
                ReleaseChannel::Release,
                &["1.19.4"],
                &[LoaderType::Fabric],
                true,
            ),
            file(
                "60",
                ReleaseChannel::Release,
                &["1.20.1"],
                &[LoaderType::Forge],
                true,
            ),
        ];
        assert_eq!(pick_file(files, target).unwrap().file_id, "20");
    }

    #[test]
    fn only_untagged_curseforge_files_fit_any_loader() {
        let quilt = FileTarget {
            minecraft_version: "1.20.1",
            loader: Some(LoaderType::Quilt),
        };
        let untagged = file("1", ReleaseChannel::Release, &["1.20.1"], &[], true);
        assert!(fits(&untagged, quilt));
        // A Modrinth plugin, datapack or pack has no mod loader left after normalizing.
        let not_a_mod = ContentFile {
            provider: "modrinth".into(),
            ..untagged
        };
        assert!(!fits(&not_a_mod, quilt));
        assert!(fits(
            &not_a_mod,
            FileTarget {
                minecraft_version: "1.20.1",
                loader: None,
            }
        ));
    }

    #[tokio::test]
    async fn quilt_gets_the_mod_build_rather_than_a_plugin_or_datapack() {
        let version = |id: &str, kind: &str, loaders: &[&str], name: &str| {
            serde_json::json!({
                "id": id, "project_id": "voice", "version_type": kind, "game_versions": ["1.20.1"], "loaders": loaders,
                "files": [{ "url": format!("https://cdn.modrinth.com/data/voice/{name}"), "filename": name, "primary": true, "size": 1 }]
            })
        };
        // Modrinth lists newest first; plugin and datapack releases come before the mod release.
        let (_server, _, sources) =
            crate::test_support::mock_sources(std::collections::HashMap::from([(
                "/mr/project/voice/version".into(),
                serde_json::json!([
                    version("a", "beta", &["bukkit", "paper"], "bukkit-2.6.27.jar"),
                    version("b", "beta", &["fabric"], "fabric-2.6.27.jar"),
                    version("c", "release", &["datapack"], "Voice_1.20.zip"),
                    version("d", "release", &["bukkit", "paper"], "bukkit-2.6.25.jar"),
                    version("e", "release", &["fabric", "quilt"], "quilt-2.6.22.jar"),
                ]),
            )]));
        let modrinth = sources.get("modrinth").unwrap();
        let chosen = sources
            .best_file(
                &modrinth,
                "voice",
                FileTarget {
                    minecraft_version: "1.20.1",
                    loader: Some(LoaderType::Quilt),
                },
                &CancellationToken::new(),
            )
            .await
            .unwrap()
            .unwrap();
        assert_eq!(chosen.filename, "quilt-2.6.22.jar");
    }

    /// A Simple Voice Chat build as Modrinth lists it: Fabric and Quilt builds of one release
    /// share the title, and the Fabric one comes first.
    fn voice_chat(id: &str, loader: LoaderType, version: &str) -> ContentFile {
        let tag = if loader == LoaderType::Quilt {
            "quilt"
        } else {
            "fabric"
        };
        ContentFile {
            provider: "modrinth".into(),
            display_name: format!("Simple Voice Chat 1.20.1-{version}"),
            filename: format!("voicechat-{tag}-1.20.1-{version}.jar"),
            ..file(id, ReleaseChannel::Beta, &["1.20.1"], &[loader], true)
        }
    }

    #[test]
    fn quilt_gets_the_quilt_build_of_the_newest_release() {
        let quilt = FileTarget {
            minecraft_version: "1.20.1",
            loader: Some(LoaderType::Quilt),
        };
        let files = vec![
            voice_chat("1K7XoPeL", LoaderType::Fabric, "2.6.27"),
            voice_chat("I1W9l66x", LoaderType::Quilt, "2.6.27"),
            voice_chat("moiHjUsv", LoaderType::Fabric, "2.6.26"),
            voice_chat("opAGxutQ", LoaderType::Quilt, "2.6.26"),
        ];
        assert_eq!(pick_file(files.clone(), quilt).unwrap().file_id, "I1W9l66x");
        // A Quilt build that lags behind loses to the newer Fabric release.
        assert_eq!(
            pick_file(
                files[..1].iter().chain(&files[3..]).cloned().collect(),
                quilt
            )
            .unwrap()
            .file_id,
            "1K7XoPeL"
        );
        // Fabric itself cannot run the Quilt build.
        let fabric = FileTarget {
            loader: Some(LoaderType::Fabric),
            ..quilt
        };
        assert_eq!(pick_file(files, fabric).unwrap().file_id, "1K7XoPeL");
    }

    #[test]
    fn builds_of_one_release_differ_only_by_loader_names() {
        let quilt = voice_chat("I1W9l66x", LoaderType::Quilt, "2.6.27");
        assert!(same_release(
            "voicechat-fabric-1.20.1-2.6.27.jar",
            "Simple Voice Chat 1.20.1-2.6.27",
            &quilt
        ));
        assert!(!same_release(
            "voicechat-fabric-1.20.1-2.6.26.jar",
            "Simple Voice Chat 1.20.1-2.6.26",
            &quilt
        ));
        // Names without a version say nothing about the release.
        let unnamed = ContentFile {
            filename: "mod-quilt.jar".into(),
            display_name: "Quilt".into(),
            ..quilt
        };
        assert!(!same_release("mod-fabric.jar", "Fabric", &unnamed));
    }

    #[test]
    fn the_other_site_is_searched_without_the_loader_list() {
        let query = counterpart_query(
            "Cloth Config API (Fabric/Forge/NeoForge)",
            ContentKind::Mod,
            FileTarget {
                minecraft_version: "1.20.1",
                loader: Some(LoaderType::Fabric),
            },
        );
        assert_eq!(query.text, "Cloth Config API");
        assert_eq!(query.loader, Some(LoaderType::Fabric));
    }

    fn cloth_config_routes() -> std::collections::HashMap<String, serde_json::Value> {
        std::collections::HashMap::from([
            (
                "/v1/mods/search".into(),
                serde_json::json!({
                    "data": [{ "id": 348_521, "name": "Cloth Config API (Fabric/Forge/NeoForge)", "summary": "" }],
                    "pagination": { "totalCount": 1 }
                }),
            ),
            // CurseForge has no file of it for this Minecraft version.
            (
                "/v1/mods/348521/files".into(),
                serde_json::json!({ "data": [], "pagination": { "totalCount": 0 } }),
            ),
            (
                "/mr/search".into(),
                serde_json::json!({
                    "hits": [{ "project_id": "9s6osm5g", "slug": "cloth-config", "title": "Cloth Config API", "description": "", "downloads": 1 }],
                    "total_hits": 1
                }),
            ),
            (
                "/mr/project/9s6osm5g/version".into(),
                serde_json::json!([{ "id": "cloth11", "project_id": "9s6osm5g", "name": "11.1.136", "version_type": "release",
                    "game_versions": ["1.20.1"], "loaders": ["fabric"],
                    "files": [{ "url": "https://cdn.modrinth.com/data/9s6osm5g/cloth-config-11.1.136-fabric.jar", "filename": "cloth-config-11.1.136-fabric.jar", "primary": true, "size": 3 }] }]),
            ),
        ])
    }

    #[tokio::test]
    async fn a_title_with_loaders_finds_its_twin_on_the_other_site() {
        let (_server, _, sources) = crate::test_support::mock_sources(cloth_config_routes());
        let curseforge = sources.get("curseforge").unwrap();
        let project = ContentProject {
            provider: "curseforge".into(),
            project_id: "348521".into(),
            kind: ContentKind::Mod,
            name: "Cloth Config API (Fabric/Forge/NeoForge)".into(),
            summary: String::new(),
            icon_url: None,
            project_url: None,
            download_count: 0,
            distribution_allowed: Some(true),
        };
        let (file, name) = sources
            .file_anywhere(
                &curseforge,
                &project,
                FileTarget {
                    minecraft_version: "1.20.1",
                    loader: Some(LoaderType::Fabric),
                },
                &CancellationToken::new(),
            )
            .await
            .unwrap()
            .expect("the Modrinth twin must be found");
        assert_eq!(
            (file.provider.as_str(), file.file_id.as_str()),
            ("modrinth", "cloth11")
        );
        assert_eq!(name, "Cloth Config API");
    }

    #[tokio::test]
    async fn search_shows_a_project_of_both_sites_once() {
        let (_server, _, sources) = crate::test_support::mock_sources(cloth_config_routes());
        let page = sources
            .search(
                &ContentSearchQuery {
                    kind: ContentKind::Mod,
                    text: "cloth config".into(),
                    minecraft_version: Some("1.20.1".into()),
                    loader: Some(LoaderType::Fabric),
                    category: None,
                    page: 0,
                    page_size: 20,
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].provider, "curseforge");
    }
}
