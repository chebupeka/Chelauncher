use semver::Version;
use serde::{Deserialize, Serialize};
use url::Url;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateArtifact {
    pub url: Url,
    pub sha256: String,
    pub size: u64,
    pub signature: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateManifest {
    pub version: Version,
    pub windows_x86_64: UpdateArtifact,
}

pub fn should_update(current: &Version, offered: &Version) -> bool {
    offered > current
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_version_comparison_does_not_use_string_order() {
        assert!(should_update(
            &Version::parse("1.9.0").unwrap(),
            &Version::parse("1.10.0").unwrap()
        ));
        assert!(!should_update(
            &Version::parse("2.0.0").unwrap(),
            &Version::parse("2.0.0-beta.1").unwrap()
        ));
    }
}
