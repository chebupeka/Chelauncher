use serde::{Deserialize, Serialize};
use url::Url;

use crate::instance::LoaderType;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentKind {
    Mod,
    Modpack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReleaseChannel {
    Release,
    Beta,
    Alpha,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContentSearchQuery {
    pub kind: ContentKind,
    pub text: String,
    pub minecraft_version: Option<String>,
    pub loader: Option<LoaderType>,
    pub page: u32,
    pub page_size: u16,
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
