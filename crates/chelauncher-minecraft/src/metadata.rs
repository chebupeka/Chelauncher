use std::collections::BTreeMap;

use serde::Deserialize;
use url::Url;

use crate::rules::Rule;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionMetadata {
    pub id: String,
    #[serde(rename = "type", default)]
    pub version_type: String,
    #[serde(default)]
    pub inherits_from: Option<String>,
    pub main_class: String,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(default)]
    pub asset_index: Option<DownloadArtifact>,
    #[serde(default)]
    pub downloads: VersionDownloads,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub arguments: Option<VersionArguments>,
    #[serde(default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub java_version: Option<JavaVersion>,
    #[serde(default)]
    pub logging: Option<LoggingConfiguration>,
}

impl VersionMetadata {
    pub fn required_java_major(&self) -> u16 {
        self.java_version
            .as_ref()
            .map_or(8, |java| java.major_version)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VersionDownloads {
    #[serde(default)]
    pub client: Option<DownloadArtifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DownloadArtifact {
    #[serde(default)]
    pub path: Option<String>,
    pub sha1: String,
    pub size: u64,
    pub url: Url,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JavaVersion {
    #[serde(rename = "majorVersion")]
    pub major_version: u16,
    #[serde(default)]
    pub component: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VersionArguments {
    #[serde(default)]
    pub game: Vec<Argument>,
    #[serde(default)]
    pub jvm: Vec<Argument>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Argument {
    Plain(String),
    Conditional {
        rules: Vec<Rule>,
        value: ArgumentValue,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ArgumentValue {
    One(String),
    Many(Vec<String>),
}

impl ArgumentValue {
    pub fn values(&self) -> Box<dyn Iterator<Item = &str> + '_> {
        match self {
            Self::One(value) => Box::new(std::iter::once(value.as_str())),
            Self::Many(values) => Box::new(values.iter().map(String::as_str)),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    #[serde(default)]
    pub downloads: LibraryDownloads,
    #[serde(default)]
    pub natives: BTreeMap<String, String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    #[serde(default)]
    pub extract: Option<ExtractRules>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<DownloadArtifact>,
    #[serde(default)]
    pub classifiers: BTreeMap<String, DownloadArtifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ExtractRules {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingConfiguration {
    pub client: ClientLoggingConfiguration,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ClientLoggingConfiguration {
    pub argument: String,
    pub file: LoggingFile,
    #[serde(rename = "type")]
    pub logging_type: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingFile {
    pub id: String,
    pub sha1: String,
    pub size: u64,
    pub url: Url,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndex {
    pub objects: BTreeMap<String, AssetObject>,
    #[serde(default)]
    #[serde(rename = "virtual")]
    pub virtual_: bool,
    #[serde(default)]
    #[serde(alias = "mapToResources")]
    pub map_to_resources: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_modern_metadata_shape() {
        let metadata: VersionMetadata = serde_json::from_str(
            r#"{
              "id":"26.3",
              "mainClass":"net.minecraft.client.main.Main",
              "assets":"34",
              "javaVersion":{"component":"java-runtime-gamma","majorVersion":25},
              "downloads":{"client":{"sha1":"abc","size":42,"url":"https://example.test/client.jar"}},
              "arguments":{"game":["--username","${auth_player_name}"],"jvm":["-Xmx2G"]},
              "libraries":[]
            }"#,
        )
        .unwrap();
        assert_eq!(metadata.required_java_major(), 25);
        assert!(metadata.arguments.is_some());
        assert!(metadata.downloads.client.is_some());
    }

    #[test]
    fn old_metadata_defaults_to_java_8() {
        let metadata: VersionMetadata = serde_json::from_str(
            r#"{
              "id":"1.12.2",
              "mainClass":"net.minecraft.client.main.Main",
              "minecraftArguments":"--username ${auth_player_name}",
              "downloads":{},
              "libraries":[]
            }"#,
        )
        .unwrap();
        assert_eq!(metadata.required_java_major(), 8);
        assert!(metadata.minecraft_arguments.is_some());
    }
}
