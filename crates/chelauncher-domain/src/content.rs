use serde::{Deserialize, Serialize};
use url::Url;

use crate::instance::LoaderType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentKind {
    Mod,
    Modpack,
    ResourcePack,
    ShaderPack,
    World,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReleaseChannel {
    Release,
    Beta,
    Alpha,
}

/// The launcher's own genres; each site maps them to its categories for mods and modpacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentCategory {
    Tech,
    Magic,
    Adventure,
    Exploration,
    SciFi,
    Quests,
    Skyblock,
    Hardcore,
    Expert,
    Horror,
    Combat,
    Multiplayer,
    VanillaPlus,
    Lightweight,
    KitchenSink,
    MiniGame,
    WorldGen,
    Mobs,
    Equipment,
    Storage,
    Food,
    Utility,
    Optimization,
    Decoration,
    Maps,
    Transport,
    Redstone,
    Create,
    Library,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentSearchQuery {
    pub kind: ContentKind,
    pub text: String,
    pub minecraft_version: Option<String>,
    pub loader: Option<LoaderType>,
    #[serde(default)]
    pub category: Option<ContentCategory>,
    pub page: u32,
    pub page_size: u16,
}

/// What a project's page shows beyond its catalog card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentDetails {
    pub project: ContentProject,
    /// HTML as the site publishes it; the interface keeps only safe tags when showing it.
    pub description_html: String,
    pub authors: Vec<String>,
    pub categories: Vec<ContentCategory>,
    pub gallery: Vec<GalleryImage>,
    pub minecraft_versions: Vec<String>,
    pub loaders: Vec<LoaderType>,
    pub updated_at: Option<chrono::DateTime<chrono::Utc>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GalleryImage {
    pub url: Url,
    pub thumbnail_url: Option<Url>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentProject {
    pub provider: String,
    pub project_id: String,
    pub kind: ContentKind,
    pub name: String,
    pub summary: String,
    pub icon_url: Option<Url>,
    pub project_url: Option<Url>,
    pub download_count: u64,
    pub distribution_allowed: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentPage<T> {
    pub items: Vec<T>,
    pub page: u32,
    pub page_size: u16,
    pub total_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DependencyRelation {
    Required,
    Optional,
    Incompatible,
    Embedded,
    Tool,
    Include,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentDependency {
    pub project_id: String,
    pub relation: DependencyRelation,
    /// The exact version linked on Modrinth; some mods accept only the build they name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentFile {
    pub provider: String,
    pub project_id: String,
    pub file_id: String,
    pub display_name: String,
    pub filename: String,
    pub channel: ReleaseChannel,
    pub minecraft_versions: Vec<String>,
    pub loaders: Vec<LoaderType>,
    pub dependencies: Vec<ContentDependency>,
    pub length: u64,
    pub download_url: Option<Url>,
    pub sha1: Option<String>,
}
