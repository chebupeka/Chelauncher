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
use reqwest::{Method, RequestBuilder, header::HeaderValue};
use serde::{Deserialize, de::DeserializeOwned};
use tokio_util::sync::CancellationToken;
use url::Url;

const DEFAULT_API_BASE: &str = "https://api.curseforge.com/v1/";
const MINECRAFT_GAME_ID: u32 = 432;
const MOD_CLASS_ID: u32 = 6;
const MODPACK_CLASS_ID: u32 = 4471;
const RESOURCE_PACK_CLASS_ID: u32 = 12;
const SHADER_CLASS_ID: u32 = 6552;
const WORLD_CLASS_ID: u32 = 17;
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;
/// A project in a batch answer carries its latest files, so a whole big pack at once
/// could outgrow the response limit.
const PROJECTS_PER_BATCH: usize = 50;
/// Attempts for a batch lookup whose answer matters: such a big answer times out or breaks off
/// on a flaky connection more often than a lookup of one file.
pub(crate) const BATCH_ATTEMPTS: u32 = 3;
const BATCH_BACKOFF: Duration = Duration::from_millis(500);

/// The launcher's genres as `CurseForge` categories: modpacks and mods have separate trees.
const CATEGORIES: &[(ContentCategory, Option<u32>, Option<u32>)] = &[
    (ContentCategory::Tech, Some(4472), Some(412)),
    (ContentCategory::Magic, Some(4473), Some(419)),
    (ContentCategory::Adventure, Some(4475), Some(422)),
    (ContentCategory::Exploration, Some(4476), None),
    (ContentCategory::SciFi, Some(4474), None),
    (ContentCategory::Quests, Some(4478), None),
    (ContentCategory::Skyblock, Some(4736), None),
    (ContentCategory::Hardcore, Some(4479), None),
    (ContentCategory::Expert, Some(9243), None),
    (ContentCategory::Horror, Some(7418), Some(10775)),
    (ContentCategory::Combat, Some(4483), None),
    (ContentCategory::Multiplayer, Some(4484), None),
    (ContentCategory::VanillaPlus, Some(5128), None),
    (ContentCategory::Lightweight, Some(4481), None),
    (ContentCategory::KitchenSink, Some(4482), None),
    (ContentCategory::MiniGame, Some(4477), None),
    (ContentCategory::WorldGen, None, Some(406)),
    (ContentCategory::Mobs, None, Some(411)),
    (ContentCategory::Equipment, None, Some(434)),
    (ContentCategory::Storage, None, Some(420)),
    (ContentCategory::Food, None, Some(436)),
    (ContentCategory::Utility, None, Some(5191)),
    (ContentCategory::Optimization, None, Some(6814)),
    (ContentCategory::Decoration, None, Some(424)),
    (ContentCategory::Maps, None, Some(423)),
    (ContentCategory::Transport, None, Some(414)),
    (ContentCategory::Redstone, None, Some(4558)),
    (ContentCategory::Create, None, Some(6484)),
    (ContentCategory::Library, None, Some(421)),
];

#[derive(Clone)]
pub struct CurseForgeApiKey(String);

impl CurseForgeApiKey {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into().trim().to_owned();
        if value.is_empty() || HeaderValue::from_str(&value).is_err() {
            return Err(DomainError::InvalidInput {
                field: "curseForgeApiKey",
                reason: "must be a non-empty single-line value".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for CurseForgeApiKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("CurseForgeApiKey([REDACTED])")
    }
}

#[derive(Debug, Clone)]
pub struct CurseForgeProvider {
    client: SharedClient,
    api_base: Url,
    api_key: CurseForgeApiKey,
}

/// What a batch lookup tells about a project: its title and what kind of content it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProjectSummary {
    pub name: String,
    /// `None` for a class the launcher has no place for, such as data packs.
    pub kind: Option<ContentKind>,
}

impl CurseForgeProvider {
    #[cfg(test)]
    pub(crate) fn with_test_base(base: &str) -> Self {
        Self {
            client: SharedClient::new(|builder| builder.no_proxy().timeout(Duration::from_secs(5)))
                .unwrap(),
            api_base: Url::parse(base).unwrap(),
            api_key: crate::test_support::test_key(),
        }
    }

    pub fn new(api_key: CurseForgeApiKey) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(45))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            client,
            api_base: Url::parse(DEFAULT_API_BASE)
                .map_err(|error| DomainError::Internal(error.to_string()))?,
            api_key,
        })
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let url = self
            .api_base
            .join(path)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        let mut key = HeaderValue::from_str(self.api_key.expose())
            .map_err(|_| DomainError::AuthenticationRequired("CurseForge"))?;
        key.set_sensitive(true);
        Ok(self
            .client
            .current()
            .request(method, url)
            .header("Accept", "application/json")
            .header("x-api-key", key))
    }

    pub fn download_request(
        &self,
        file: &ContentFile,
        destination: std::path::PathBuf,
    ) -> Result<DownloadRequest> {
        let url = file.download_url.clone().ok_or_else(|| DomainError::ManualActionRequired(
            format!("Автор ограничил загрузку «{}» через сторонние лаунчеры. Откройте проект на CurseForge.", file.display_name)
        ))?;
        if !is_download_url(&url) {
            return Err(DomainError::IntegrityFailure {
                artifact: file.display_name.clone(),
                reason: "CurseForge download must use the official HTTPS CDN".into(),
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
            headers: std::collections::BTreeMap::from([(
                "x-api-key".into(),
                self.api_key.expose().into(),
            )]),
            sensitive_header_names: vec!["x-api-key".into()],
        })
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        cancellation: &CancellationToken,
    ) -> Result<T> {
        let response =
            send_with_retry(request, cancellation)
                .await
                .map_err(|error| match error {
                    SendError::Cancelled => {
                        DomainError::Conflict("CurseForge request cancelled".into())
                    }
                    SendError::Failed(error) => map_reqwest_error(&error),
                })?;
        let response = match response.status().as_u16() {
            401 | 403 => return Err(DomainError::AuthenticationRequired("CurseForge")),
            404 => {
                return Err(DomainError::NotFound {
                    entity: "CurseForge resource",
                    id: response.url().path().into(),
                });
            }
            429 => {
                return Err(DomainError::ExternalServiceUnavailable(
                    "CurseForge rate limit reached; retry later".into(),
                ));
            }
            _ => response
                .error_for_status()
                .map_err(|error| map_reqwest_error(&error))?,
        };
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(DomainError::IntegrityFailure {
                artifact: "CurseForge API response".into(),
                reason: "response exceeded safety size limit".into(),
            });
        }
        let mut response = response;
        let mut bytes = Vec::new();
        loop {
            let chunk = tokio::select! {
                () = cancellation.cancelled() => return Err(DomainError::Conflict("CurseForge request cancelled".into())),
                chunk = response.chunk() => chunk.map_err(|error| map_reqwest_error(&error))?,
            };
            let Some(chunk) = chunk else { break };
            if bytes.len().saturating_add(chunk.len()) > MAX_RESPONSE_BYTES {
                return Err(DomainError::IntegrityFailure {
                    artifact: "CurseForge API response".into(),
                    reason: "response exceeded safety size limit".into(),
                });
            }
            bytes.extend_from_slice(&chunk);
        }
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: "CurseForge API response".into(),
                reason: "response exceeded safety size limit".into(),
            });
        }
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: "CurseForge API response".into(),
            reason: error.to_string(),
        })
    }

    async fn download_url(
        &self,
        project_id: u64,
        file_id: u64,
        cancellation: &CancellationToken,
    ) -> Result<Option<String>> {
        let request = self.request(
            Method::GET,
            &format!("mods/{project_id}/files/{file_id}/download-url"),
        )?;
        match self
            .send_json::<ApiResponse<Option<String>>>(request, cancellation)
            .await
        {
            Ok(response) => Ok(response.data),
            Err(DomainError::NotFound { .. }) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Titles and kinds of many projects with a few batch requests instead of one per project.
    /// Projects the site does not return are missing from the map. A batch that fails for a
    /// reason that may pass is sent up to `attempts` times.
    pub(crate) async fn project_summaries(
        &self,
        project_ids: &[u64],
        attempts: u32,
        cancellation: &CancellationToken,
    ) -> Result<HashMap<u64, ProjectSummary>> {
        let mut summaries = HashMap::new();
        for chunk in project_ids.chunks(PROJECTS_PER_BATCH) {
            for raw in self.project_batch(chunk, attempts, cancellation).await? {
                if chunk.contains(&raw.id) {
                    summaries.insert(
                        raw.id,
                        ProjectSummary {
                            name: raw.name,
                            kind: class_kind(raw.class_id),
                        },
                    );
                }
            }
        }
        Ok(summaries)
    }

    /// One batch of `project_summaries`. The lookup only reads, so asking again is harmless.
    async fn project_batch(
        &self,
        chunk: &[u64],
        attempts: u32,
        cancellation: &CancellationToken,
    ) -> Result<Vec<RawProjectSummary>> {
        let mut attempt = 1;
        loop {
            let request = self
                .request(Method::POST, "mods")?
                .json(&serde_json::json!({ "modIds": chunk }));
            match self
                .send_json::<ApiResponse<Vec<RawProjectSummary>>>(request, cancellation)
                .await
            {
                Ok(response) => return Ok(response.data),
                // Timeouts, broken-off answers, 5xx and rate limits all land here.
                Err(DomainError::ExternalServiceUnavailable(reason)) if attempt < attempts => {
                    tracing::debug!(%reason, attempt, "batch project lookup failed; retrying");
                    tokio::select! {
                        () = cancellation.cancelled() => {
                            return Err(DomainError::Conflict("CurseForge request cancelled".into()));
                        }
                        () = tokio::time::sleep(BATCH_BACKOFF * attempt) => {}
                    }
                    attempt += 1;
                }
                Err(error) => return Err(error),
            }
        }
    }

    async fn normalize_file(
        &self,
        raw: RawFile,
        resolve_missing_url: bool,
        cancellation: &CancellationToken,
    ) -> Result<ContentFile> {
        if !raw.is_available {
            return Err(DomainError::NotFound {
                entity: "CurseForge file",
                id: raw.id.to_string(),
            });
        }
        let link = raw.download_url.filter(|value| !value.trim().is_empty());
        let link = if link.is_none() && resolve_missing_url {
            self.download_url(raw.mod_id, raw.id, cancellation).await?
        } else {
            link
        };
        // A broken link must never become a download candidate, or stop the other
        // releases from being listed. A request for this exact file still fails.
        let download_url = match link.as_deref().map(str::trim) {
            None | Some("") => None,
            Some(value) => match Url::parse(value).ok().filter(is_download_url) {
                Some(url) => Some(url),
                None if !resolve_missing_url => None,
                None => {
                    return Err(DomainError::IntegrityFailure {
                        artifact: format!("CurseForge file {}", raw.id),
                        reason: "CurseForge download must use the official HTTPS CDN".into(),
                    });
                }
            },
        };
        let loaders = loaders_from_game_versions(&raw.game_versions);
        let minecraft_versions = raw
            .game_versions
            .into_iter()
            .filter(|value| !is_loader_label(value))
            .collect();
        Ok(ContentFile {
            provider: "curseforge".into(),
            project_id: raw.mod_id.to_string(),
            file_id: raw.id.to_string(),
            display_name: raw.display_name,
            filename: safe_label(&raw.file_name),
            channel: match raw.release_type {
                1 => ReleaseChannel::Release,
                2 => ReleaseChannel::Beta,
                _ => ReleaseChannel::Alpha,
            },
            minecraft_versions,
            loaders,
            dependencies: raw
                .dependencies
                .into_iter()
                .filter_map(normalize_dependency)
                .collect(),
            length: raw.file_length,
            download_url,
            sha1: raw
                .hashes
                .into_iter()
                .find(|hash| hash.algo == 1)
                .map(|hash| hash.value),
        })
    }
}

#[async_trait]
impl ContentProvider for CurseForgeProvider {
    fn id(&self) -> &'static str {
        "curseforge"
    }

    async fn search(
        &self,
        query: &ContentSearchQuery,
        cancellation: CancellationToken,
    ) -> Result<ContentPage<ContentProject>> {
        if query.page_size == 0 || query.page_size > 50 {
            return Err(DomainError::InvalidInput {
                field: "pageSize",
                reason: "CurseForge page size must be between 1 and 50".into(),
            });
        }
        let index = query.page.saturating_mul(u32::from(query.page_size));
        if index.saturating_add(u32::from(query.page_size)) > 10_000 {
            return Err(DomainError::InvalidInput {
                field: "page",
                reason: "CurseForge limits search results to the first 10,000 entries".into(),
            });
        }
        let category = match query.category {
            Some(category) => match curseforge_category(query.kind, category) {
                Some(id) => Some(id),
                // The site has no such genre for this kind: nothing matches, rather than everything.
                None => {
                    return Ok(ContentPage {
                        items: Vec::new(),
                        page: query.page,
                        page_size: query.page_size,
                        total_count: 0,
                    });
                }
            },
            None => None,
        };
        let class_id = match query.kind {
            ContentKind::Mod => MOD_CLASS_ID,
            ContentKind::Modpack => MODPACK_CLASS_ID,
            ContentKind::ResourcePack => RESOURCE_PACK_CLASS_ID,
            ContentKind::ShaderPack => SHADER_CLASS_ID,
            ContentKind::World => WORLD_CLASS_ID,
        };
        let mut parameters = vec![
            ("gameId", MINECRAFT_GAME_ID.to_string()),
            ("classId", class_id.to_string()),
            ("index", index.to_string()),
            ("pageSize", query.page_size.to_string()),
            ("sortField", "2".into()),
            ("sortOrder", "desc".into()),
        ];
        if !query.text.trim().is_empty() {
            parameters.push(("searchFilter", query.text.trim().to_owned()));
        }
        if let Some(version) = &query.minecraft_version {
            parameters.push(("gameVersion", version.clone()));
        }
        // The API filters by loader alone too, despite older docs asking for a game version.
        if let Some(loader) = query.loader {
            parameters.push(search_loader_filter(query.kind, loader));
        }
        if let Some(category) = category {
            parameters.push(("categoryId", category.to_string()));
        }
        let request = self.request(Method::GET, "mods/search")?.query(&parameters);
        let response: PagedApiResponse<RawProject> = self.send_json(request, &cancellation).await?;
        Ok(ContentPage {
            items: response
                .data
                .into_iter()
                .map(|project| normalize_project(project, query.kind))
                .collect(),
            page: query.page,
            page_size: query.page_size,
            total_count: response.pagination.total_count,
        })
    }

    async fn project(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentProject> {
        let project_id = parse_id("projectId", project_id)?;
        let request = self.request(Method::GET, &format!("mods/{project_id}"))?;
        let response: ApiResponse<RawProject> = self.send_json(request, &cancellation).await?;
        let kind = kind_of_class(response.data.class_id);
        Ok(normalize_project(response.data, kind))
    }

    async fn details(
        &self,
        project_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentDetails> {
        let project_id = parse_id("projectId", project_id)?;
        let project = self.request(Method::GET, &format!("mods/{project_id}"))?;
        let description = self.request(Method::GET, &format!("mods/{project_id}/description"))?;
        let (project, description) = tokio::join!(
            self.send_json::<ApiResponse<RawProjectDetails>>(project, &cancellation),
            self.send_json::<ApiResponse<String>>(description, &cancellation),
        );
        let raw = project?.data;
        let authors = raw.authors.into_iter().map(|author| author.name).collect();
        let mut categories = Vec::new();
        for item in raw.categories {
            // Narrow categories such as "Processing" count as their parent genre.
            if let Some(category) = category_from_curseforge(item.id)
                .or_else(|| item.parent_category_id.and_then(category_from_curseforge))
                && !categories.contains(&category)
            {
                categories.push(category);
            }
        }
        let gallery = raw
            .screenshots
            .into_iter()
            .filter_map(|shot| {
                Some(GalleryImage {
                    url: shot.url.or_else(|| shot.thumbnail_url.clone())?,
                    thumbnail_url: shot.thumbnail_url,
                    title: shot.title,
                })
            })
            .collect();
        let mut minecraft_versions = Vec::new();
        let mut loaders = Vec::new();
        for index in raw.latest_files_indexes {
            if !minecraft_versions.contains(&index.game_version) {
                minecraft_versions.push(index.game_version);
            }
            if let Some(loader) = index.mod_loader.and_then(loader_from_curseforge)
                && !loaders.contains(&loader)
            {
                loaders.push(loader);
            }
        }
        let updated_at = raw.date_modified;
        let kind = kind_of_class(raw.project.class_id);
        Ok(ContentDetails {
            project: normalize_project(raw.project, kind),
            // Without the long text the rest of the page is still worth showing.
            description_html: description
                .map(|response| response.data)
                .unwrap_or_default(),
            authors,
            categories,
            gallery,
            minecraft_versions,
            loaders,
            updated_at,
        })
    }

    async fn files(
        &self,
        project_id: &str,
        minecraft_version: Option<&str>,
        loader: Option<LoaderType>,
        cancellation: CancellationToken,
    ) -> Result<Vec<ContentFile>> {
        let project_id = parse_id("projectId", project_id)?;
        let mut result = Vec::new();
        let mut index = 0_u32;
        loop {
            let mut parameters = vec![("index", index.to_string()), ("pageSize", "50".into())];
            if let Some(version) = minecraft_version {
                parameters.push(("gameVersion", version.to_owned()));
            }
            // The endpoint takes one loader, and Quilt also runs Fabric files: the caller picks.
            if let Some(loader) = loader.filter(|loader| *loader != LoaderType::Quilt) {
                parameters.push(("modLoaderType", curseforge_loader(loader).to_string()));
            }
            let request = self
                .request(Method::GET, &format!("mods/{project_id}/files"))?
                .query(&parameters);
            let response: PagedApiResponse<RawFile> =
                self.send_json(request, &cancellation).await?;
            let received = response.data.len();
            for file in response.data {
                if file.mod_id != project_id || file.id == 0 {
                    continue;
                }
                match self.normalize_file(file, false, &cancellation).await {
                    Ok(file) => result.push(file),
                    Err(DomainError::NotFound { .. }) => {}
                    Err(error) => return Err(error),
                }
            }
            index = index.saturating_add(
                u32::try_from(received)
                    .map_err(|error| DomainError::Internal(error.to_string()))?,
            );
            if received == 0
                || u64::from(index) >= response.pagination.total_count
                || index >= 10_000
            {
                break;
            }
        }
        Ok(result)
    }

    async fn file(
        &self,
        project_id: &str,
        file_id: &str,
        cancellation: CancellationToken,
    ) -> Result<ContentFile> {
        let project_id = parse_id("projectId", project_id)?;
        let file_id = parse_id("fileId", file_id)?;
        let request = self.request(Method::GET, &format!("mods/{project_id}/files/{file_id}"))?;
        let response: ApiResponse<RawFile> = self.send_json(request, &cancellation).await?;
        if response.data.mod_id != project_id || response.data.id != file_id {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("CurseForge file {file_id}"),
                reason: "response does not match the requested project and file".into(),
            });
        }
        self.normalize_file(response.data, true, &cancellation)
            .await
    }
}

fn parse_id(field: &'static str, value: &str) -> Result<u64> {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| DomainError::InvalidInput {
            field,
            reason: "must be a positive integer".into(),
        })
}

fn kind_of_class(class_id: Option<u32>) -> ContentKind {
    class_kind(class_id).unwrap_or(ContentKind::Mod)
}

/// The launcher's kind for a project class; `None` for classes such as data packs or addons.
/// Without a class the project is taken for a mod, the bulk of the catalog.
fn class_kind(class_id: Option<u32>) -> Option<ContentKind> {
    match class_id {
        None | Some(MOD_CLASS_ID) => Some(ContentKind::Mod),
        Some(MODPACK_CLASS_ID) => Some(ContentKind::Modpack),
        Some(RESOURCE_PACK_CLASS_ID) => Some(ContentKind::ResourcePack),
        Some(SHADER_CLASS_ID) => Some(ContentKind::ShaderPack),
        Some(WORLD_CLASS_ID) => Some(ContentKind::World),
        Some(_) => None,
    }
}

fn curseforge_category(kind: ContentKind, category: ContentCategory) -> Option<u32> {
    CATEGORIES
        .iter()
        .find(|(genre, ..)| *genre == category)
        .and_then(|(_, modpack, item)| match kind {
            ContentKind::Modpack => *modpack,
            ContentKind::Mod => *item,
            _ => None,
        })
}

fn category_from_curseforge(id: u32) -> Option<ContentCategory> {
    CATEGORIES
        .iter()
        .find(|(_, modpack, item)| *modpack == Some(id) || *item == Some(id))
        .map(|(genre, ..)| *genre)
}

fn loader_from_curseforge(value: u8) -> Option<LoaderType> {
    match value {
        1 => Some(LoaderType::Forge),
        4 => Some(LoaderType::Fabric),
        5 => Some(LoaderType::Quilt),
        6 => Some(LoaderType::NeoForge),
        _ => None,
    }
}

fn curseforge_loader(loader: LoaderType) -> u8 {
    match loader {
        LoaderType::Vanilla => 0,
        LoaderType::Forge => 1,
        LoaderType::Fabric => 4,
        LoaderType::Quilt => 5,
        LoaderType::NeoForge => 6,
    }
}

/// Quilt instances run Fabric mods, and most of them are tagged Fabric only.
/// A Quilt modpack search stays exact: a Fabric pack would make a Fabric instance.
fn search_loader_filter(kind: ContentKind, loader: LoaderType) -> (&'static str, String) {
    if kind == ContentKind::Mod && loader == LoaderType::Quilt {
        let fabric = curseforge_loader(LoaderType::Fabric);
        let quilt = curseforge_loader(LoaderType::Quilt);
        ("modLoaderTypes", format!("[{fabric},{quilt}]"))
    } else {
        ("modLoaderType", curseforge_loader(loader).to_string())
    }
}

fn normalize_project(raw: RawProject, kind: ContentKind) -> ContentProject {
    ContentProject {
        provider: "curseforge".into(),
        project_id: raw.id.to_string(),
        kind,
        name: raw.name,
        summary: raw.summary,
        icon_url: raw.logo.and_then(|logo| logo.thumbnail_url.or(logo.url)),
        project_url: raw.links.and_then(|links| links.website_url),
        download_count: raw.download_count,
        distribution_allowed: raw.allow_mod_distribution,
    }
}

fn is_download_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url
            .host_str()
            .is_some_and(|host| host.ends_with(".forgecdn.net"))
}

// A bad image or website must not discard the entire catalog page. Do not
// resolve relative paths against the API endpoint or use this for downloads.
fn optional_project_url<'de, D>(deserializer: D) -> std::result::Result<Option<Url>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(value
        .as_str()
        .and_then(|text| Url::parse(text.trim()).ok())
        .filter(|url| {
            url.scheme() == "https"
                && url.has_host()
                && url.username().is_empty()
                && url.password().is_none()
        }))
}

fn normalize_dependency(raw: RawDependency) -> Option<ContentDependency> {
    let relation = match raw.relation_type {
        1 => DependencyRelation::Embedded,
        2 => DependencyRelation::Optional,
        3 => DependencyRelation::Required,
        4 => DependencyRelation::Tool,
        5 => DependencyRelation::Incompatible,
        6 => DependencyRelation::Include,
        _ => return None,
    };
    Some(ContentDependency {
        project_id: raw.mod_id.to_string(),
        relation,
        version_id: None,
    })
}

fn loaders_from_game_versions(values: &[String]) -> Vec<LoaderType> {
    values
        .iter()
        .filter_map(|value| match value.to_ascii_lowercase().as_str() {
            "forge" => Some(LoaderType::Forge),
            "fabric" => Some(LoaderType::Fabric),
            "neoforge" => Some(LoaderType::NeoForge),
            "quilt" => Some(LoaderType::Quilt),
            _ => None,
        })
        .collect()
}

fn is_loader_label(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "forge" | "fabric" | "neoforge" | "quilt" | "cauldron" | "liteloader"
    )
}

fn safe_label(value: &str) -> String {
    value
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("download.jar")
        .to_owned()
}

fn map_reqwest_error(error: &reqwest::Error) -> DomainError {
    DomainError::ExternalServiceUnavailable(error.to_string())
}

#[derive(Debug, Deserialize)]
struct ApiResponse<T> {
    data: T,
}

#[derive(Debug, Deserialize)]
struct PagedApiResponse<T> {
    data: Vec<T>,
    pagination: RawPagination,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPagination {
    total_count: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProject {
    id: u64,
    name: String,
    summary: String,
    #[serde(default)]
    class_id: Option<u32>,
    #[serde(default)]
    download_count: u64,
    #[serde(default)]
    allow_mod_distribution: Option<bool>,
    #[serde(default)]
    logo: Option<RawLogo>,
    #[serde(default)]
    links: Option<RawLinks>,
}

// Search pages can contain hundreds of gallery entries and file indexes. Only
// the details view needs them, so search skips them during deserialization.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProjectDetails {
    #[serde(flatten)]
    project: RawProject,
    #[serde(default)]
    authors: Vec<RawAuthor>,
    #[serde(default)]
    categories: Vec<RawCategory>,
    #[serde(default)]
    screenshots: Vec<RawScreenshot>,
    #[serde(default)]
    latest_files_indexes: Vec<RawFileIndex>,
    #[serde(default)]
    date_modified: Option<chrono::DateTime<chrono::Utc>>,
}

/// Only what a batch lookup needs, so one odd field elsewhere cannot fail the whole batch.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProjectSummary {
    id: u64,
    name: String,
    #[serde(default)]
    class_id: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct RawAuthor {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCategory {
    id: u32,
    #[serde(default)]
    parent_category_id: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawScreenshot {
    #[serde(default)]
    title: String,
    #[serde(default, deserialize_with = "optional_project_url")]
    thumbnail_url: Option<Url>,
    #[serde(default, deserialize_with = "optional_project_url")]
    url: Option<Url>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFileIndex {
    game_version: String,
    #[serde(default)]
    mod_loader: Option<u8>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLogo {
    #[serde(default, deserialize_with = "optional_project_url")]
    thumbnail_url: Option<Url>,
    #[serde(default, deserialize_with = "optional_project_url")]
    url: Option<Url>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLinks {
    #[serde(default, deserialize_with = "optional_project_url")]
    website_url: Option<Url>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawFile {
    id: u64,
    mod_id: u64,
    #[serde(default)]
    is_available: bool,
    display_name: String,
    file_name: String,
    release_type: u8,
    #[serde(default)]
    hashes: Vec<RawHash>,
    file_length: u64,
    #[serde(default)]
    download_url: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    dependencies: Vec<RawDependency>,
}

#[derive(Debug, Deserialize)]
struct RawHash {
    value: String,
    algo: u8,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawDependency {
    mod_id: u64,
    relation_type: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_project_urls_do_not_discard_the_catalog_page() {
        let response: PagedApiResponse<RawProject> = serde_json::from_value(serde_json::json!({
            "data": [
                { "id": 1, "name": "Paper", "summary": "A world", "logo": { "thumbnailUrl": "", "url": "https://example.com/cover.png" }, "links": { "websiteUrl": "" } },
                { "id": 2, "name": "Glass", "summary": "Another world", "logo": { "thumbnailUrl": null, "url": " " }, "links": { "websiteUrl": null } },
                { "id": 3, "name": "Collection", "summary": "Without metadata", "logo": {}, "links": {} }
            ],
            "pagination": { "totalCount": 3 }
        })).unwrap();
        let projects: Vec<_> = response
            .data
            .into_iter()
            .map(|raw| normalize_project(raw, ContentKind::Modpack))
            .collect();
        assert_eq!(projects.len(), 3);
        assert_eq!(
            projects[0].icon_url.as_ref().unwrap().as_str(),
            "https://example.com/cover.png"
        );
        assert!(projects[0].project_url.is_none());
        assert!(projects[1].icon_url.is_none());
        assert!(projects[2].icon_url.is_none());
    }

    #[tokio::test]
    #[ignore = "needs network access and a configured CurseForge key"]
    async fn live_curseforge_catalog() {
        let key = std::env::var("CHELAUNCHER_CURSEFORGE_API_KEY")
            .expect("configure CurseForge to run this test");
        let provider = CurseForgeProvider::new(CurseForgeApiKey::new(key).unwrap()).unwrap();
        for kind in [
            ContentKind::Modpack,
            ContentKind::Mod,
            ContentKind::ResourcePack,
            ContentKind::ShaderPack,
            ContentKind::World,
        ] {
            let mods = kind == ContentKind::Mod;
            let response = provider
                .search(
                    &ContentSearchQuery {
                        kind,
                        text: String::new(),
                        minecraft_version: mods.then(|| "1.21.1".to_owned()),
                        loader: mods.then_some(LoaderType::Fabric),
                        category: None,
                        page: 0,
                        page_size: 20,
                    },
                    CancellationToken::new(),
                )
                .await
                .unwrap();
            assert!(!response.items.is_empty());
            assert!(response.items.iter().all(|entry| entry.kind == kind));
        }
    }

    #[test]
    fn invalid_optional_urls_are_dropped_without_guessing_a_base() {
        for value in [
            "relative/path",
            "/path",
            "//example.org/image",
            "https://",
            "https://name:password@example.org/image",
            "javascript:alert(1)",
            "file:///C:/icon.png",
            "data:text/html,test",
        ] {
            let logo: RawLogo = serde_json::from_value(serde_json::json!({
                "thumbnailUrl": value, "url": value
            }))
            .unwrap();
            let links: RawLinks = serde_json::from_value(serde_json::json!({
                "websiteUrl": value
            }))
            .unwrap();
            assert!(
                logo.url.is_none() && logo.thumbnail_url.is_none() && links.website_url.is_none()
            );
        }
    }

    #[tokio::test]
    async fn malformed_optional_metadata_keeps_the_whole_search_page_and_valid_cover() {
        let (_server, provider) = crate::test_support::mock_api(HashMap::from([(
            "/v1/mods/search".into(),
            serde_json::json!({
                "data": [
                    { "id": 1, "name": "First", "summary": "" },
                    { "id": 2, "name": "Second", "summary": "",
                      "logo": { "thumbnailUrl": "img/thumb.png", "url": "https://media.forgecdn.net/icon.png" },
                      "links": { "websiteUrl": "/minecraft/mc-mods/example" },
                      "screenshots": [{ "url": "img/path.jpg" }],
                      "latestFilesIndexes": [null] },
                    { "id": 3, "name": "Third", "summary": "", "logo": { "url": false } }
                ],
                "pagination": { "totalCount": 3 }
            }),
        )]));
        let page = provider
            .search(
                &ContentSearchQuery {
                    kind: ContentKind::Mod,
                    text: String::new(),
                    minecraft_version: None,
                    loader: None,
                    category: None,
                    page: 0,
                    page_size: 20,
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!((page.items.len(), page.total_count), (3, 3));
        assert_eq!(
            page.items[1].icon_url.as_ref().unwrap().as_str(),
            "https://media.forgecdn.net/icon.png"
        );
        assert!(page.items[1].project_url.is_none());
        assert!(page.items[2].icon_url.is_none());
    }

    #[test]
    fn api_key_debug_output_is_redacted() {
        let key = CurseForgeApiKey::new("top-secret").unwrap();
        let output = format!("{key:?}");
        assert!(!output.contains("top-secret"));
    }

    #[test]
    fn curseforge_loader_mapping_matches_official_enum() {
        assert_eq!(curseforge_loader(LoaderType::Forge), 1);
        assert_eq!(curseforge_loader(LoaderType::Fabric), 4);
        assert_eq!(curseforge_loader(LoaderType::NeoForge), 6);
    }

    #[test]
    fn quilt_mod_search_also_finds_fabric_projects() {
        assert_eq!(
            search_loader_filter(ContentKind::Mod, LoaderType::Quilt),
            ("modLoaderTypes", "[4,5]".into())
        );
        assert_eq!(
            search_loader_filter(ContentKind::Modpack, LoaderType::Quilt),
            ("modLoaderType", "5".into())
        );
        assert_eq!(
            search_loader_filter(ContentKind::Mod, LoaderType::Fabric),
            ("modLoaderType", "4".into())
        );
    }

    #[test]
    fn genres_map_to_the_category_tree_of_each_kind() {
        assert_eq!(
            curseforge_category(ContentKind::Modpack, ContentCategory::Magic),
            Some(4473)
        );
        assert_eq!(
            curseforge_category(ContentKind::Mod, ContentCategory::Magic),
            Some(419)
        );
        assert_eq!(
            curseforge_category(ContentKind::Mod, ContentCategory::Skyblock),
            None
        );
        assert_eq!(
            curseforge_category(ContentKind::ResourcePack, ContentCategory::Magic),
            None
        );
        assert_eq!(category_from_curseforge(4472), Some(ContentCategory::Tech));
        assert_eq!(category_from_curseforge(412), Some(ContentCategory::Tech));
    }

    #[tokio::test]
    async fn missing_genre_finds_nothing_and_loader_needs_no_version() {
        let (_server, provider) = crate::test_support::mock_api(HashMap::from([(
            "/v1/mods/search".into(),
            serde_json::json!({
                "data": [{ "id": 1, "name": "Pack", "summary": "" }],
                "pagination": { "totalCount": 1 }
            }),
        )]));
        let mut query = ContentSearchQuery {
            kind: ContentKind::Mod,
            text: String::new(),
            minecraft_version: None,
            loader: Some(LoaderType::Fabric),
            category: Some(ContentCategory::Skyblock),
            page: 0,
            page_size: 20,
        };
        let empty = provider
            .search(&query, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!((empty.items.len(), empty.total_count), (0, 0));
        query.category = Some(ContentCategory::Magic);
        let found = provider
            .search(&query, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(found.items.len(), 1);
    }

    #[tokio::test]
    async fn project_page_gathers_genres_pictures_and_versions() {
        let (_server, provider) = crate::test_support::mock_api(HashMap::from([
            (
                "/v1/mods/7".into(),
                serde_json::json!({ "data": {
                    "id": 7, "name": "Prominence", "summary": "RPG", "classId": 4471, "downloadCount": 5,
                    "authors": [{ "name": "Elocin" }],
                    "categories": [{ "id": 4473 }, { "id": 4473 }, { "id": 413, "parentCategoryId": 412 }, { "id": 1 }],
                    "screenshots": [
                        { "title": "Vaaz", "thumbnailUrl": "https://media.forgecdn.net/t.webp", "url": "https://media.forgecdn.net/a.webp" },
                        { "title": "Thumb", "thumbnailUrl": "https://media.forgecdn.net/b.webp", "url": "relative/path" },
                        { "title": "Relative", "url": "missing.webp" },
                        { "title": "Broken", "url": "" }
                    ],
                    "latestFilesIndexes": [
                        { "gameVersion": "1.20.1", "modLoader": 4 },
                        { "gameVersion": "1.20.1", "modLoader": 4 },
                        { "gameVersion": "1.20", "modLoader": null }
                    ],
                    "dateModified": "2026-10-26T13:12:38.213Z"
                } }),
            ),
            (
                "/v1/mods/7/description".into(),
                serde_json::json!({ "data": "<p>Hello</p>" }),
            ),
        ]));
        let details = provider
            .details("7", CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(details.project.kind, ContentKind::Modpack);
        assert_eq!(details.description_html, "<p>Hello</p>");
        assert_eq!(details.authors, ["Elocin"]);
        assert_eq!(
            details.categories,
            [ContentCategory::Magic, ContentCategory::Tech]
        );
        assert_eq!(details.gallery.len(), 2);
        assert_eq!(
            details.gallery[1].url.as_str(),
            "https://media.forgecdn.net/b.webp"
        );
        assert_eq!(details.minecraft_versions, ["1.20.1", "1.20"]);
        assert_eq!(details.loaders, [LoaderType::Fabric]);
        assert!(details.updated_at.is_some());
    }

    #[tokio::test]
    async fn batch_lookup_names_projects_and_tells_their_kinds() {
        use crate::test_support::{answers, project_summaries};
        let mut first = project_summaries(&[
            (1, "Sodium", MOD_CLASS_ID),
            (2, "Fresh Animations", RESOURCE_PACK_CLASS_ID),
            (3, "Complementary Shaders", SHADER_CLASS_ID),
            (4, "Skyblock", WORLD_CLASS_ID),
            (5, "Terralith Datapack", 6945),
            (9, "Not asked for", MOD_CLASS_ID),
        ]);
        first["data"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "id": 6, "name": "Unclassified", "summary": "" }));
        // The second answer also brings a project of the first batch, under a stale title.
        let second = project_summaries(&[(150, "Late", MOD_CLASS_ID), (3, "Stale copy", 6)]);
        let (server, provider) = crate::test_support::mock_api(HashMap::from([(
            "/v1/mods".into(),
            answers(&[first, second]),
        )]));
        // More ids than one batch holds: the lookup is split, and each answer counts for its ids.
        let ids = (1..=6).chain(100..160).collect::<Vec<u64>>();
        let summaries = provider
            .project_summaries(&ids, 1, &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(
            summaries[&1],
            ProjectSummary {
                name: "Sodium".into(),
                kind: Some(ContentKind::Mod)
            }
        );
        assert_eq!(summaries[&2].kind, Some(ContentKind::ResourcePack));
        assert_eq!(summaries[&3].name, "Complementary Shaders");
        assert_eq!(summaries[&3].kind, Some(ContentKind::ShaderPack));
        assert_eq!(summaries[&4].kind, Some(ContentKind::World));
        assert_eq!(summaries[&5].kind, None);
        assert_eq!(summaries[&6].kind, Some(ContentKind::Mod));
        assert_eq!(summaries[&150].name, "Late");
        assert_eq!(summaries.len(), 7);
        let batches = server
            .requests("/v1/mods")
            .iter()
            .map(|body| {
                body["modIds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|id| id.as_u64().unwrap())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(batches.len(), 2);
        assert!(
            batches
                .iter()
                .all(|batch| batch.len() <= PROJECTS_PER_BATCH)
        );
        assert_eq!(batches.concat(), ids);
    }

    #[tokio::test]
    async fn failed_batch_is_asked_again_before_giving_up() {
        use crate::test_support::{answers, failure, mock_api, project_summaries};
        let (server, provider) = mock_api(HashMap::from([(
            "/v1/mods".into(),
            answers(&[
                failure(502),
                project_summaries(&[(1, "Sodium", MOD_CLASS_ID)]),
            ]),
        )]));
        let summaries = provider
            .project_summaries(&[1], BATCH_ATTEMPTS, &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(summaries[&1].name, "Sodium");
        assert_eq!(server.requests("/v1/mods").len(), 2);

        let (server, provider) = mock_api(HashMap::from([("/v1/mods".into(), failure(503))]));
        assert!(matches!(
            provider
                .project_summaries(&[1], BATCH_ATTEMPTS, &CancellationToken::new())
                .await,
            Err(DomainError::ExternalServiceUnavailable(_))
        ));
        assert_eq!(server.requests("/v1/mods").len(), BATCH_ATTEMPTS as usize);

        // Only failures that may pass are retried, not a refusal such as 404.
        let (server, provider) = mock_api(HashMap::new());
        assert!(
            provider
                .project_summaries(&[1], BATCH_ATTEMPTS, &CancellationToken::new())
                .await
                .is_err()
        );
        assert_eq!(server.requests("/v1/mods").len(), 1);
    }

    #[test]
    fn untrusted_filename_is_reduced_to_basename() {
        assert_eq!(safe_label("../../mods/example.jar"), "example.jar");
        assert_eq!(safe_label("C:\\temp\\example.jar"), "example.jar");
    }

    #[tokio::test]
    async fn bad_file_links_do_not_hide_valid_releases_or_become_downloads() {
        use crate::test_support::{mock_api, raw_file};
        let mut broken = raw_file(1, 10, "bad.jar");
        broken["downloadUrl"] = "files/bad.jar".into();
        let mut absent = raw_file(1, 12, "empty.jar");
        absent["downloadUrl"] = "  ".into();
        let (_server, provider) = mock_api(HashMap::from([
            (
                "/v1/mods/1/files".into(),
                serde_json::json!({
                    "data": [broken, raw_file(1, 11, "ok.jar"), absent, raw_file(2, 13, "wrong.jar")],
                    "pagination": { "totalCount": 4 }
                }),
            ),
            (
                "/v1/mods/1/files/10".into(),
                serde_json::json!({ "data": broken }),
            ),
            (
                "/v1/mods/1/files/12".into(),
                serde_json::json!({ "data": absent }),
            ),
            (
                "/v1/mods/1/files/12/download-url".into(),
                serde_json::json!({ "data": "https://edge.forgecdn.net.evil.example/a.jar" }),
            ),
            (
                "/v1/mods/1/files/14".into(),
                serde_json::json!({ "data": raw_file(1, 15, "other.jar") }),
            ),
        ]));
        let releases = provider
            .files("1", None, None, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(releases.len(), 3);
        assert!(releases[0].download_url.is_none());
        assert!(releases[1].download_url.is_some());
        assert!(releases[2].download_url.is_none());
        for id in ["10", "12", "14"] {
            assert!(matches!(
                provider.file("1", id, CancellationToken::new()).await,
                Err(DomainError::IntegrityFailure { .. })
            ));
        }
    }

    #[tokio::test]
    async fn missing_download_url_is_resolved_without_synthesizing_cdn_paths() {
        let mut raw = crate::test_support::raw_file(1, 10, "root.jar");
        raw["downloadUrl"] = serde_json::Value::Null;
        let (_server, provider) = crate::test_support::mock_api(HashMap::from([
            (
                "/v1/mods/1/files/10".into(),
                serde_json::json!({ "data": raw }),
            ),
            (
                "/v1/mods/1/files/10/download-url".into(),
                serde_json::json!({ "data": "https://edge.forgecdn.net/files/10/0/root.jar" }),
            ),
        ]));
        let file = provider
            .file("1", "10", CancellationToken::new())
            .await
            .unwrap();
        let request = provider
            .download_request(&file, "stage/root.jar".into())
            .unwrap();
        assert_eq!(request.headers.get("x-api-key").unwrap(), "test-key");
        assert_eq!(request.sensitive_header_names, ["x-api-key"]);
        assert_eq!(request.expected_size, Some(3));
    }

    #[tokio::test]
    async fn restricted_download_requires_manual_action_and_ids_must_be_positive() {
        let mut raw = crate::test_support::raw_file(1, 10, "root.jar");
        raw["downloadUrl"] = serde_json::Value::Null;
        let (_server, provider) = crate::test_support::mock_api(HashMap::from([(
            "/v1/mods/1/files/10".into(),
            serde_json::json!({ "data": raw }),
        )]));
        let file = provider
            .file("1", "10", CancellationToken::new())
            .await
            .unwrap();
        assert!(matches!(
            provider.download_request(&file, "stage/root.jar".into()),
            Err(DomainError::ManualActionRequired(_))
        ));
        assert!(
            provider
                .file("0", "10", CancellationToken::new())
                .await
                .is_err()
        );
        let mut unsafe_file = file;
        unsafe_file.download_url = Some(Url::parse("https://attacker.example/root.jar").unwrap());
        assert!(matches!(
            provider.download_request(&unsafe_file, "stage/root.jar".into()),
            Err(DomainError::IntegrityFailure { .. })
        ));
    }

    #[test]
    fn rejects_invalid_header_values() {
        assert!(CurseForgeApiKey::new("a\rb").is_err());
        assert!(CurseForgeApiKey::new(" ").is_err());
        assert!(CurseForgeApiKey::new("a\0b").is_err());
    }
}
