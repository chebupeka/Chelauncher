//! Modrinth catalog: an open API without keys, used next to `CurseForge` and as its fallback.

use std::{collections::HashMap, time::Duration};

use async_trait::async_trait;
use chelauncher_core::{ContentProvider, DownloadRequest, ExpectedHash, HashAlgorithm};
use chelauncher_domain::{
    DomainError, Result,
    content::{
        ContentCategory, ContentDependency, ContentDetails, ContentFile, ContentKind, ContentPage,
        ContentProject, ContentSearchQuery, DependencyRelation, GalleryImage, ReleaseChannel,
    },
    instance::LoaderType,
};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio_util::sync::CancellationToken;
use url::Url;

const DEFAULT_API_BASE: &str = "https://api.modrinth.com/v2/";
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct ModrinthProvider {
    client: SharedClient,
    api_base: Url,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExportLookup {
    Offline,
    Versions,
    Hashes,
}

pub(crate) struct ExportDownload {
    pub sha1: String,
    pub size: u64,
    pub url: Url,
}

/// Project-wide tags can rule out a version, but only a specific file proves a match.
#[derive(Debug, Deserialize, Serialize)]
pub struct ProjectSupport {
    slug: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
}

impl ModrinthProvider {
    /// One metadata request for the entire dialog, independent of the selected loader.
    pub async fn project_support(&self, slugs: &[&str]) -> Result<Vec<ProjectSupport>> {
        let ids = serde_json::to_string(slugs)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        self.get_json(&["projects"], &[("ids", ids)], &CancellationToken::new())
            .await
    }

    pub fn new() -> Result<Self> {
        Self::with_base(DEFAULT_API_BASE)
    }

    pub(crate) fn with_base(base: &str) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(45))
                // Modrinth asks every client to identify itself.
                .user_agent(concat!(
                    "Chelauncher/",
                    env!("CARGO_PKG_VERSION"),
                    " (Minecraft launcher)"
                ))
        })?;
        Ok(Self {
            client,
            api_base: Url::parse(base).map_err(|error| DomainError::Internal(error.to_string()))?,
        })
    }

    pub fn download_request(
        &self,
        file: &ContentFile,
        destination: std::path::PathBuf,
    ) -> Result<DownloadRequest> {
        let url = file.download_url.clone().ok_or_else(|| {
            DomainError::ManualActionRequired(format!(
                "У «{}» нет файла для скачивания на Modrinth.",
                file.display_name
            ))
        })?;
        if url.scheme() != "https" || url.host_str() != Some("cdn.modrinth.com") {
            return Err(DomainError::IntegrityFailure {
                artifact: file.display_name.clone(),
                reason: "Modrinth download must use the official HTTPS CDN".into(),
            });
        }
        Ok(DownloadRequest {
            url,
            destination,
            expected_size: Some(file.length),
            expected_hash: file.sha1.as_ref().map(|value| ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value: value.clone(),
            }),
            headers: std::collections::BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        })
    }

    /// With normal export only version IDs leave the machine. Hash matching
    /// requires the separate, explicit opt-in in the export dialog.
    pub(crate) async fn export_links(
        &self,
        lookup: ExportLookup,
        keys: &[String],
    ) -> Result<HashMap<String, ExportDownload>> {
        let mut files = HashMap::new();
        let token = CancellationToken::new();
        for group in keys.chunks(60) {
            let versions: Vec<RawVersion> = match lookup {
                ExportLookup::Offline => break,
                ExportLookup::Versions => {
                    for id in group {
                        validate_id(id)?;
                    }
                    let query = serde_json::to_string(group)
                        .map_err(|e| DomainError::Internal(e.to_string()))?;
                    self.get_json(&["versions"], &[("ids", query)], &token)
                        .await?
                }
                ExportLookup::Hashes => {
                    if !group
                        .iter()
                        .all(|h| h.len() == 128 && h.bytes().all(|c| c.is_ascii_hexdigit()))
                    {
                        return Err(DomainError::Conflict(
                            "Некорректная контрольная сумма файла.".into(),
                        ));
                    }
                    let matches: HashMap<String, RawVersion> = self
                        .request_json(
                            &["version_files"],
                            &[],
                            Some(serde_json::json!({"algorithm":"sha512", "hashes":group})),
                            &token,
                        )
                        .await?;
                    matches
                        .into_iter()
                        .filter(|(hash, _)| group.contains(hash))
                        .map(|(_, version)| version)
                        .collect()
                }
            };
            for version in versions {
                if lookup == ExportLookup::Versions && !group.contains(&version.id) {
                    continue;
                }
                for file in version.files {
                    let (Some(sha1), Some(sha512)) = (file.hashes.sha1, file.hashes.sha512) else {
                        continue;
                    };
                    let key = sha512.to_ascii_lowercase();
                    if lookup == ExportLookup::Hashes && !group.contains(&key) {
                        continue;
                    }
                    let Ok(url) = Url::parse(&file.url) else {
                        continue;
                    };
                    if url.scheme() == "https"
                        && url.host_str() == Some("cdn.modrinth.com")
                        && url.port().is_none()
                        && url.username().is_empty()
                        && url.password().is_none()
                    {
                        files.insert(
                            key,
                            ExportDownload {
                                sha1,
                                size: file.size,
                                url,
                            },
                        );
                    }
                }
            }
        }
        Ok(files)
    }

    /// A dependency can name only the version. Read its owning project from Modrinth.
    pub(crate) async fn version_file(
        &self,
        file_id: &str,
        cancellation: &CancellationToken,
    ) -> Result<ContentFile> {
        validate_id(file_id)?;
        let version: RawVersion = self
            .get_json(&["version", file_id], &[], cancellation)
            .await?;
        normalize_version(version)
            .filter(|file| file.file_id == file_id)
            .ok_or_else(|| DomainError::NotFound {
                entity: "Modrinth file",
                id: file_id.into(),
            })
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        segments: &[&str],
        query: &[(&str, String)],
        cancellation: &CancellationToken,
    ) -> Result<T> {
        self.request_json(segments, query, None, cancellation).await
    }

    async fn request_json<T: DeserializeOwned>(
        &self,
        segments: &[&str],
        query: &[(&str, String)],
        body: Option<serde_json::Value>,
        cancellation: &CancellationToken,
    ) -> Result<T> {
        let mut url = self.api_base.clone();
        url.path_segments_mut()
            .map_err(|()| DomainError::Internal("Modrinth base URL is invalid".into()))?
            .pop_if_empty()
            .extend(segments);
        let http = self.client.current();
        let request = match body {
            Some(data) => http.post(url).json(&data),
            None => http.get(url).query(query),
        }
        .header("Accept", "application/json");
        let response =
            send_with_retry(request, cancellation)
                .await
                .map_err(|error| match error {
                    SendError::Cancelled => {
                        DomainError::Conflict("Modrinth request cancelled".into())
                    }
                    SendError::Failed(error) => {
                        DomainError::ExternalServiceUnavailable(error.to_string())
                    }
                })?;
        let response = match response.status().as_u16() {
            404 => {
                return Err(DomainError::NotFound {
                    entity: "Modrinth resource",
                    id: segments.join("/"),
                });
            }
            429 => {
                return Err(DomainError::ExternalServiceUnavailable(
                    "Modrinth rate limit reached; retry later".into(),
                ));
            }
            _ => response
                .error_for_status()
                .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?,
        };
        let bytes = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("Modrinth request cancelled".into())),
            bytes = response.bytes() => bytes.map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?,
        };
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: "Modrinth API response".into(),
                reason: "response exceeded safety size limit".into(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: "Modrinth API response".into(),
            reason: error.to_string(),
        })
    }
}

#[async_trait]
impl ContentProvider for ModrinthProvider {
    fn id(&self) -> &'static str {
        "modrinth"
    }

    async fn search(
        &self,
        query: &ContentSearchQuery,
        cancellation: CancellationToken,
    ) -> Result<ContentPage<ContentProject>> {
        let category = match query.category {
            Some(category) => modrinth_category(query.kind, category).map(Some),
            None => Some(None),
        };
        // Modrinth has no maps and lacks some genres; an empty page keeps merged results working.
        let (Some(project_type), Some(category)) = (project_type(query.kind), category) else {
            return Ok(ContentPage {
                items: Vec::new(),
                page: query.page,
                page_size: query.page_size,
                total_count: 0,
            });
        };
        let mut facets = vec![vec![format!("project_type:{project_type}")]];
        if let Some(category) = category {
            facets.push(vec![format!("categories:{category}")]);
        }
        if let Some(version) = &query.minecraft_version {
            facets.push(vec![format!("versions:{version}")]);
        }
        if query.kind == ContentKind::Mod
            && let Some(loader) = query.loader
        {
            facets.push(
                loader_names(loader)
                    .iter()
                    .map(|name| format!("categories:{name}"))
                    .collect(),
            );
        }
        let text = query.text.trim();
        let page_size = query.page_size.clamp(1, 100);
        let parameters = vec![
            ("query", text.to_owned()),
            (
                "facets",
                serde_json::to_string(&facets)
                    .map_err(|error| DomainError::Internal(error.to_string()))?,
            ),
            (
                "index",
                if text.is_empty() {
                    "downloads"
                } else {
                    "relevance"
                }
                .to_owned(),
            ),
            ("offset", (query.page * u32::from(page_size)).to_string()),
            ("limit", page_size.to_string()),
        ];
        let response: RawSearch = self
            .get_json(&["search"], &parameters, &cancellation)
            .await?;
        Ok(ContentPage {
            items: response
                .hits
                .into_iter()
                .map(|hit| {
                    project(
                        hit.project_id,
                        &hit.slug,
                        hit.title,
                        hit.description,
                        hit.icon_url,
                        hit.downloads,
                        query.kind,
                    )
                })
                .collect(),
            page: query.page,
            page_size,
            total_count: response.total_hits,
        })
    }

    async fn project(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentProject> {
        validate_id(project_id)?;
        let raw: RawProject = self
            .get_json(&["project", project_id], &[], &cancellation)
            .await?;
        let kind = kind_of_type(&raw.project_type);
        Ok(project(
            raw.id,
            &raw.slug,
            raw.title,
            raw.description,
            raw.icon_url,
            raw.downloads,
            kind,
        ))
    }

    async fn details(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentDetails> {
        validate_id(project_id)?;
        let project_path = ["project", project_id];
        let members_path = ["project", project_id, "members"];
        let (raw, members) = tokio::join!(
            self.get_json::<RawProject>(&project_path, &[], &cancellation),
            self.get_json::<Vec<RawMember>>(&members_path, &[], &cancellation),
        );
        let raw = raw?;
        let mut categories = Vec::new();
        for slug in raw.categories.iter().chain(&raw.additional_categories) {
            if let Some(category) = category_from_modrinth(slug)
                && !categories.contains(&category)
            {
                categories.push(category);
            }
        }
        let mut gallery = raw.gallery;
        // The featured picture leads, as on the site.
        gallery.sort_by_key(|image| (!image.featured, image.ordering));
        let kind = kind_of_type(&raw.project_type);
        Ok(ContentDetails {
            description_html: markdown_html(&raw.body),
            // The author list is a nicety; the page still opens without it.
            authors: members
                .unwrap_or_default()
                .into_iter()
                .map(|member| member.user.username)
                .collect(),
            categories,
            gallery: gallery
                .into_iter()
                .filter_map(|image| {
                    let url = Url::parse(&image.url)
                        .ok()
                        .filter(|url| url.scheme() == "https")?;
                    Some(GalleryImage {
                        thumbnail_url: Some(url.clone()),
                        url,
                        title: image.title.unwrap_or_default(),
                    })
                })
                .collect(),
            minecraft_versions: raw.game_versions,
            loaders: raw
                .loaders
                .iter()
                .filter_map(|loader| loader_type(loader))
                .collect(),
            updated_at: raw.updated,
            project: project(
                raw.id,
                &raw.slug,
                raw.title,
                raw.description,
                raw.icon_url,
                raw.downloads,
                kind,
            ),
        })
    }

    async fn files(
        &self,
        project_id: &str,
        minecraft_version: Option<&str>,
        loader: Option<LoaderType>,
        cancellation: CancellationToken,
    ) -> Result<Vec<ContentFile>> {
        validate_id(project_id)?;
        let mut parameters = Vec::new();
        if let Some(version) = minecraft_version {
            parameters.push((
                "game_versions",
                serde_json::to_string(&[version]).unwrap_or_default(),
            ));
        }
        if let Some(loader) = loader.filter(|loader| *loader != LoaderType::Vanilla) {
            parameters.push((
                "loaders",
                serde_json::to_string(loader_names(loader)).unwrap_or_default(),
            ));
        }
        let versions: Vec<RawVersion> = self
            .get_json(
                &["project", project_id, "version"],
                &parameters,
                &cancellation,
            )
            .await?;
        Ok(versions.into_iter().filter_map(normalize_version).collect())
    }

    async fn file(
        &self,
        project_id: &str,
        file_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentFile> {
        let file = self.version_file(file_id, &cancellation).await?;
        if file.project_id != project_id {
            return Err(DomainError::InvalidInput {
                field: "fileId",
                reason: "version belongs to another project".into(),
            });
        }
        Ok(file)
    }
}

fn project_type(kind: ContentKind) -> Option<&'static str> {
    match kind {
        ContentKind::Mod => Some("mod"),
        ContentKind::Modpack => Some("modpack"),
        ContentKind::ResourcePack => Some("resourcepack"),
        ContentKind::ShaderPack => Some("shader"),
        ContentKind::World => None,
    }
}

fn kind_of_type(project_type: &str) -> ContentKind {
    match project_type {
        "modpack" => ContentKind::Modpack,
        "resourcepack" => ContentKind::ResourcePack,
        "shader" => ContentKind::ShaderPack,
        _ => ContentKind::Mod,
    }
}

/// The launcher's genres as Modrinth category tags, which differ between mods and modpacks.
fn modrinth_category(kind: ContentKind, category: ContentCategory) -> Option<&'static str> {
    use ContentCategory as Genre;
    match (kind, category) {
        (ContentKind::Mod | ContentKind::Modpack, Genre::Tech) => Some("technology"),
        (ContentKind::Mod | ContentKind::Modpack, Genre::Magic) => Some("magic"),
        (ContentKind::Mod | ContentKind::Modpack, Genre::Adventure) => Some("adventure"),
        (ContentKind::Mod | ContentKind::Modpack, Genre::Optimization) => Some("optimization"),
        (ContentKind::Mod, Genre::WorldGen) => Some("worldgen"),
        (ContentKind::Mod, Genre::Mobs) => Some("mobs"),
        (ContentKind::Mod, Genre::Equipment) => Some("equipment"),
        (ContentKind::Mod, Genre::Storage) => Some("storage"),
        (ContentKind::Mod, Genre::Food) => Some("food"),
        (ContentKind::Mod, Genre::Utility) => Some("utility"),
        (ContentKind::Mod, Genre::Decoration) => Some("decoration"),
        (ContentKind::Mod, Genre::Transport) => Some("transportation"),
        (ContentKind::Mod, Genre::Library) => Some("library"),
        (ContentKind::Mod, Genre::MiniGame) => Some("minigame"),
        (ContentKind::Modpack, Genre::Quests) => Some("quests"),
        (ContentKind::Modpack, Genre::Hardcore) => Some("challenging"),
        (ContentKind::Modpack, Genre::Combat) => Some("combat"),
        (ContentKind::Modpack, Genre::Multiplayer) => Some("multiplayer"),
        (ContentKind::Modpack, Genre::Lightweight) => Some("lightweight"),
        (ContentKind::Modpack, Genre::KitchenSink) => Some("kitchen-sink"),
        _ => None,
    }
}

fn category_from_modrinth(tag: &str) -> Option<ContentCategory> {
    use ContentCategory as Genre;
    Some(match tag {
        "technology" => Genre::Tech,
        "magic" => Genre::Magic,
        "adventure" => Genre::Adventure,
        "optimization" => Genre::Optimization,
        "worldgen" => Genre::WorldGen,
        "mobs" => Genre::Mobs,
        "equipment" => Genre::Equipment,
        "storage" => Genre::Storage,
        "food" => Genre::Food,
        "utility" => Genre::Utility,
        "decoration" => Genre::Decoration,
        "transportation" => Genre::Transport,
        "library" => Genre::Library,
        "minigame" => Genre::MiniGame,
        "quests" => Genre::Quests,
        "challenging" => Genre::Hardcore,
        "combat" => Genre::Combat,
        "multiplayer" => Genre::Multiplayer,
        "lightweight" => Genre::Lightweight,
        "kitchen-sink" => Genre::KitchenSink,
        _ => return None,
    })
}

/// Modrinth pages are Markdown with inline HTML; the interface filters the result like `CurseForge` HTML.
fn markdown_html(markdown: &str) -> String {
    let options =
        pulldown_cmark::Options::ENABLE_TABLES | pulldown_cmark::Options::ENABLE_STRIKETHROUGH;
    let mut html = String::new();
    pulldown_cmark::html::push_html(
        &mut html,
        pulldown_cmark::Parser::new_ext(markdown, options),
    );
    html
}

/// Only loaders the launcher installs. Plugin platforms, datapacks, pack and shader loaders and
/// legacy mod loaders are dropped, so such a file is left without loaders and `fits` keeps it
/// off mod instances.
fn loader_type(name: &str) -> Option<LoaderType> {
    match name {
        "fabric" => Some(LoaderType::Fabric),
        "quilt" => Some(LoaderType::Quilt),
        "forge" => Some(LoaderType::Forge),
        "neoforge" => Some(LoaderType::NeoForge),
        _ => None,
    }
}

/// Quilt instances also run Fabric mods, so both tags are acceptable there.
fn loader_names(loader: LoaderType) -> &'static [&'static str] {
    match loader {
        LoaderType::Vanilla => &["minecraft"],
        LoaderType::Fabric => &["fabric"],
        LoaderType::Quilt => &["quilt", "fabric"],
        LoaderType::Forge => &["forge"],
        LoaderType::NeoForge => &["neoforge"],
    }
}

fn project(
    id: String,
    slug: &str,
    title: String,
    description: String,
    icon_url: Option<String>,
    downloads: u64,
    kind: ContentKind,
) -> ContentProject {
    let path = project_type(kind).unwrap_or("mod");
    ContentProject {
        provider: "modrinth".into(),
        project_id: id,
        kind,
        name: title,
        summary: description,
        icon_url: icon_url
            .and_then(|url| Url::parse(&url).ok())
            .filter(|url| url.scheme() == "https"),
        project_url: Url::parse(&format!("https://modrinth.com/{path}/{slug}")).ok(),
        download_count: downloads,
        distribution_allowed: Some(true),
    }
}

fn normalize_version(raw: RawVersion) -> Option<ContentFile> {
    let file = raw
        .files
        .iter()
        .find(|file| file.primary)
        .or_else(|| raw.files.first())?;
    let filename = file
        .filename
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned();
    Some(ContentFile {
        provider: "modrinth".into(),
        project_id: raw.project_id,
        file_id: raw.id,
        display_name: if raw.name.trim().is_empty() {
            raw.version_number
        } else {
            raw.name
        },
        filename,
        channel: match raw.version_type.as_str() {
            "release" => ReleaseChannel::Release,
            "beta" => ReleaseChannel::Beta,
            _ => ReleaseChannel::Alpha,
        },
        minecraft_versions: raw.game_versions,
        loaders: raw
            .loaders
            .iter()
            .filter_map(|loader| loader_type(loader))
            .collect(),
        dependencies: raw
            .dependencies
            .into_iter()
            .filter_map(|dependency| {
                Some(ContentDependency {
                    project_id: match dependency.project_id {
                        Some(project) => project,
                        None if dependency.dependency_type == "required"
                            && dependency.version_id.is_some() =>
                        {
                            String::new()
                        }
                        None => return None,
                    },
                    relation: match dependency.dependency_type.as_str() {
                        "required" => DependencyRelation::Required,
                        "incompatible" => DependencyRelation::Incompatible,
                        "embedded" => DependencyRelation::Embedded,
                        _ => DependencyRelation::Optional,
                    },
                    version_id: dependency.version_id,
                })
            })
            .collect(),
        length: file.size,
        download_url: Url::parse(&file.url).ok(),
        sha1: file.hashes.sha1.clone(),
    })
}

/// Modrinth ids and slugs are short base62 words; anything else must not reach a URL path.
fn validate_id(value: &str) -> Result<()> {
    if !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        Ok(())
    } else {
        Err(DomainError::InvalidInput {
            field: "projectId",
            reason: "invalid Modrinth identifier".into(),
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawSearch {
    hits: Vec<RawHit>,
    total_hits: u64,
}

#[derive(Debug, Deserialize)]
struct RawHit {
    project_id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
}

#[derive(Debug, Deserialize)]
struct RawProject {
    id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    project_type: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    additional_categories: Vec<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    gallery: Vec<RawGalleryImage>,
    #[serde(default)]
    updated: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Deserialize)]
struct RawGalleryImage {
    url: String,
    #[serde(default)]
    featured: bool,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    ordering: i64,
}

#[derive(Debug, Deserialize)]
struct RawMember {
    user: RawUser,
}

#[derive(Debug, Deserialize)]
struct RawUser {
    username: String,
}

#[derive(Debug, Deserialize)]
struct RawVersion {
    id: String,
    project_id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_number: String,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    files: Vec<RawFile>,
    #[serde(default)]
    dependencies: Vec<RawDependency>,
}

#[derive(Debug, Deserialize)]
struct RawFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    hashes: RawHashes,
}

#[derive(Debug, Default, Deserialize)]
struct RawHashes {
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    sha512: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawDependency {
    #[serde(default)]
    project_id: Option<String>,
    #[serde(default)]
    version_id: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_becomes_content_file_with_primary_download() {
        let raw: RawVersion = serde_json::from_str(
            r#"{"id":"ver1","project_id":"AANobbMI","name":"Sodium 0.6","version_number":"0.6","version_type":"release",
                "game_versions":["1.21.1"],"loaders":["fabric","quilt"],
                "files":[{"url":"https://cdn.modrinth.com/data/a/extra.jar","filename":"extra.jar","primary":false,"size":1,"hashes":{}},
                         {"url":"https://cdn.modrinth.com/data/a/sodium.jar","filename":"sodium.jar","primary":true,"size":5,"hashes":{"sha1":"abc"}}],
                "dependencies":[{"project_id":"P7dR8mSH","version_id":"fapi1","dependency_type":"required"},{"version_id":"x","project_id":null,"dependency_type":"optional"}]}"#,
        )
        .unwrap();
        let file = normalize_version(raw).unwrap();
        assert_eq!(file.filename, "sodium.jar");
        assert_eq!(file.loaders, [LoaderType::Fabric, LoaderType::Quilt]);
        assert_eq!(file.dependencies.len(), 1);
        assert_eq!(file.dependencies[0].relation, DependencyRelation::Required);
        assert_eq!(file.dependencies[0].version_id.as_deref(), Some("fapi1"));
        let provider = ModrinthProvider::new().unwrap();
        assert!(
            provider
                .download_request(&file, "sodium.jar".into())
                .is_ok()
        );
    }

    #[test]
    fn plugin_and_datapack_builds_are_not_mods_while_packs_still_fit() {
        use crate::sources::{FileTarget, fits};
        let file = |loaders: &[&str]| {
            normalize_version(
                serde_json::from_value(serde_json::json!({
                    "id": "v", "project_id": "p", "game_versions": ["1.20.1"], "loaders": loaders,
                    "files": [{ "url": "https://cdn.modrinth.com/data/p/x.jar", "filename": "x.jar", "primary": true, "size": 1 }]
                }))
                .unwrap(),
            )
            .unwrap()
        };
        let quilt = FileTarget {
            minecraft_version: "1.20.1",
            loader: Some(LoaderType::Quilt),
        };
        let pack = FileTarget {
            minecraft_version: "1.20.1",
            loader: None,
        };
        for loaders in [
            &["bukkit", "folia", "paper", "purpur", "spigot"][..],
            &["velocity"],
            &["datapack"],
            &["minecraft"],
        ] {
            assert!(!fits(&file(loaders), quilt), "{loaders:?}");
        }
        assert!(fits(
            &file(&["fabric", "forge", "neoforge", "quilt"]),
            quilt
        ));
        assert!(fits(&file(&["minecraft"]), pack));
        assert!(fits(&file(&["iris", "optifine"]), pack));
    }

    #[test]
    fn downloads_only_from_the_official_cdn() {
        let provider = ModrinthProvider::new().unwrap();
        let mut file = normalize_version(serde_json::from_str(
            r#"{"id":"v","project_id":"p","files":[{"url":"https://evil.example/x.jar","filename":"x.jar","primary":true,"size":1}]}"#,
        ).unwrap()).unwrap();
        assert!(provider.download_request(&file, "x.jar".into()).is_err());
        file.download_url = None;
        assert!(provider.download_request(&file, "x.jar".into()).is_err());
    }

    #[test]
    fn genres_use_the_tags_of_each_kind() {
        assert_eq!(
            modrinth_category(ContentKind::Modpack, ContentCategory::Hardcore),
            Some("challenging")
        );
        assert_eq!(
            modrinth_category(ContentKind::Mod, ContentCategory::Hardcore),
            None
        );
        assert_eq!(
            category_from_modrinth("kitchen-sink"),
            Some(ContentCategory::KitchenSink)
        );
        assert_eq!(category_from_modrinth("fabric"), None);
    }

    #[tokio::test]
    async fn project_page_reads_markdown_gallery_and_members() {
        let (_server, _, sources) = crate::test_support::mock_sources(
            std::collections::HashMap::from([
                (
                    "/mr/project/abc".into(),
                    serde_json::json!({
                        "id": "abc", "slug": "abc", "title": "Pack", "description": "Short", "project_type": "mod", "downloads": 3,
                        "body": "## Hi\n\n**Bold** <img src=\"https://cdn.modrinth.com/x.png\">",
                        "categories": ["magic", "fabric"], "additional_categories": ["storage", "magic"],
                        "game_versions": ["1.20.1", "1.21.1"], "loaders": ["fabric", "quilt"],
                        "gallery": [
                            { "url": "https://cdn.modrinth.com/b.png", "featured": false, "ordering": 0 },
                            { "url": "https://cdn.modrinth.com/a.png", "featured": true, "title": "Main", "ordering": 5 },
                            { "url": "http://insecure.example/c.png", "featured": false, "ordering": 1 }
                        ],
                        "updated": "2026-10-01T00:00:00Z"
                    }),
                ),
                (
                    "/mr/project/abc/members".into(),
                    serde_json::json!([{ "user": { "username": "author" }, "role": "Owner" }]),
                ),
            ]),
        );
        let details = sources
            .details("modrinth", "abc", CancellationToken::new())
            .await
            .unwrap();
        assert!(details.description_html.contains("<h2>Hi</h2>"));
        assert!(details.description_html.contains("<strong>Bold</strong>"));
        assert_eq!(
            details.categories,
            [ContentCategory::Magic, ContentCategory::Storage]
        );
        assert_eq!(
            details
                .gallery
                .iter()
                .map(|image| image.url.as_str())
                .collect::<Vec<_>>(),
            [
                "https://cdn.modrinth.com/a.png",
                "https://cdn.modrinth.com/b.png"
            ]
        );
        assert_eq!(details.authors, ["author"]);
        assert_eq!(details.loaders, [LoaderType::Fabric, LoaderType::Quilt]);
        assert!(details.updated_at.is_some());
    }

    #[tokio::test]
    async fn preview_metadata_does_not_depend_on_project_page_fields() {
        let (server, _) = crate::test_support::mock_api(std::collections::HashMap::from([(
            "/mr/projects".into(),
            serde_json::json!([
                {"slug":"sample","game_versions":["1.21.1"],"loaders":["fabric"],"icon_url":"broken"},
                {"slug":"missing-tags"}
            ]),
        )]));
        let result = server
            .modrinth()
            .project_support(&["sample", "missing-tags"])
            .await
            .unwrap();
        assert_eq!(server.requests("/mr/projects").len(), 1);
        assert_eq!(result[0].slug, "sample");
        assert_eq!(result[0].game_versions, ["1.21.1"]);
        assert_eq!(result[0].loaders, ["fabric"]);
        assert!(result[1].game_versions.is_empty());
    }

    #[tokio::test]
    #[ignore = "needs network access to api.modrinth.com"]
    async fn live_boost_support() {
        let provider = ModrinthProvider::new().unwrap();
        let data = provider
            .project_support(&["sodium", "voxy", "memoryleakfix"])
            .await
            .unwrap();
        assert!(data.iter().any(
            |entry| entry.slug == "sodium" && entry.game_versions.iter().any(|v| v == "1.21.1")
        ));
    }

    #[test]
    fn identifiers_cannot_inject_paths() {
        assert!(validate_id("AANobbMI").is_ok());
        assert!(validate_id("fabric-api").is_ok());
        assert!(validate_id("../search").is_err());
        assert!(validate_id("").is_err());
    }

    #[tokio::test]
    #[ignore = "needs network access to api.modrinth.com"]
    async fn live_search_and_versions() {
        let provider = ModrinthProvider::new().unwrap();
        let page = provider
            .search(
                &ContentSearchQuery {
                    kind: ContentKind::Mod,
                    text: "sodium".into(),
                    minecraft_version: Some("1.21.1".into()),
                    loader: Some(LoaderType::Fabric),
                    category: None,
                    page: 0,
                    page_size: 5,
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        let sodium = page
            .items
            .iter()
            .find(|item| item.name == "Sodium")
            .unwrap();
        let files = provider
            .files(
                &sodium.project_id,
                Some("1.21.1"),
                Some(LoaderType::Fabric),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert!(
            files
                .iter()
                .any(|file| file.download_url.is_some()
                    && file.loaders.contains(&LoaderType::Fabric))
        );
    }
}
