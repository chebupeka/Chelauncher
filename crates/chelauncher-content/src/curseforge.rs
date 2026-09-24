use std::{collections::HashMap, time::Duration};

use async_trait::async_trait;
use chelauncher_core::ContentProvider;
use chelauncher_domain::{
    DomainError, Result,
    content::{
        ContentDependency, ContentFile, ContentKind, ContentPage, ContentProject,
        ContentSearchQuery, DependencyRelation, ReleaseChannel,
    },
    instance::LoaderType,
};
use reqwest::{Client, Method, RequestBuilder};
use serde::{Deserialize, de::DeserializeOwned};
use tokio_util::sync::CancellationToken;
use url::Url;

const DEFAULT_API_BASE: &str = "https://api.curseforge.com/v1/";
const MINECRAFT_GAME_ID: u32 = 432;
const MOD_CLASS_ID: u32 = 6;
const MODPACK_CLASS_ID: u32 = 4471;
const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone)]
pub struct CurseForgeApiKey(String);

impl CurseForgeApiKey {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into();
        if value.trim().is_empty() || value.contains(['\r', '\n']) {
            return Err(DomainError::InvalidInput {
                field: "curseForgeApiKey",
                reason: "must be a non-empty single-line value".into(),
            });
        }
        Ok(Self(value))
    }

    fn expose(&self) -> &str {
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
    client: Client,
    api_base: Url,
    api_key: CurseForgeApiKey,
}

impl CurseForgeProvider {
    pub fn new(api_key: CurseForgeApiKey) -> Result<Self> {
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(45))
            .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| DomainError::Internal(error.to_string()))?;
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
        Ok(self
            .client
            .request(method, url)
            .header("Accept", "application/json")
            .header("x-api-key", self.api_key.expose()))
    }

    async fn send_json<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
        cancellation: &CancellationToken,
    ) -> Result<T> {
        let response = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("CurseForge request cancelled".into())),
            response = request.send() => response.map_err(|error| map_reqwest_error(&error))?,
        };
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
        let bytes = response
            .bytes()
            .await
            .map_err(|error| map_reqwest_error(&error))?;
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
    ) -> Result<Option<Url>> {
        let request = self.request(
            Method::GET,
            &format!("mods/{project_id}/files/{file_id}/download-url"),
        )?;
        match self
            .send_json::<ApiResponse<Option<Url>>>(request, cancellation)
            .await
        {
            Ok(response) => Ok(response.data),
            Err(DomainError::NotFound { .. }) => Ok(None),
            Err(error) => Err(error),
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
        let download_url = if raw.download_url.is_none() && resolve_missing_url {
            self.download_url(raw.mod_id, raw.id, cancellation).await?
        } else {
            raw.download_url
        };
        if download_url
            .as_ref()
            .is_some_and(|url| url.scheme() != "https")
        {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("CurseForge file {}", raw.id),
                reason: "download URL is not HTTPS".into(),
            });
        }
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
        let class_id = match query.kind {
            ContentKind::Mod => MOD_CLASS_ID,
            ContentKind::Modpack => MODPACK_CLASS_ID,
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
        if let Some(loader) = query.loader {
            if query.minecraft_version.is_none() {
                return Err(DomainError::InvalidInput {
                    field: "loader",
                    reason: "CurseForge loader filtering requires a Minecraft version".into(),
                });
            }
            parameters.push(("modLoaderType", curseforge_loader(loader).to_string()));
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
        let kind = if response.data.class_id == Some(MODPACK_CLASS_ID) {
            ContentKind::Modpack
        } else {
            ContentKind::Mod
        };
        Ok(normalize_project(response.data, kind))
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
            if let Some(loader) = loader {
                parameters.push(("modLoaderType", curseforge_loader(loader).to_string()));
            }
            let request = self
                .request(Method::GET, &format!("mods/{project_id}/files"))?
                .query(&parameters);
            let response: PagedApiResponse<RawFile> =
                self.send_json(request, &cancellation).await?;
            let received = response.data.len();
            for file in response.data {
                if let Ok(file) = self.normalize_file(file, false, &cancellation).await {
                    result.push(file);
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
        if response.data.mod_id != project_id {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("CurseForge file {file_id}"),
                reason: "file belongs to a different project".into(),
            });
        }
        self.normalize_file(response.data, true, &cancellation)
            .await
    }
}

fn parse_id(field: &'static str, value: &str) -> Result<u64> {
    value.parse::<u64>().map_err(|_| DomainError::InvalidInput {
        field,
        reason: "must be a positive integer".into(),
    })
}

fn curseforge_loader(loader: LoaderType) -> u8 {
    match loader {
        LoaderType::Vanilla => 0,
        LoaderType::Forge => 1,
        LoaderType::Fabric => 4,
        LoaderType::NeoForge => 6,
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
    })
}

fn loaders_from_game_versions(values: &[String]) -> Vec<LoaderType> {
    let map: HashMap<&str, LoaderType> = HashMap::from([
        ("forge", LoaderType::Forge),
        ("fabric", LoaderType::Fabric),
        ("neoforge", LoaderType::NeoForge),
    ]);
    values
        .iter()
        .filter_map(|value| map.get(value.to_ascii_lowercase().as_str()).copied())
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLogo {
    #[serde(default)]
    thumbnail_url: Option<Url>,
    #[serde(default)]
    url: Option<Url>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawLinks {
    #[serde(default)]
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
    download_url: Option<Url>,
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
    fn untrusted_filename_is_reduced_to_basename() {
        assert_eq!(safe_label("../../mods/example.jar"), "example.jar");
        assert_eq!(safe_label("C:\\temp\\example.jar"), "example.jar");
    }
}
