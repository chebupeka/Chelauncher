use chrono::{DateTime, Utc};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{DomainError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SkinModel {
    Classic,
    Slim,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub profile_id: Uuid,
    pub nickname: String,
    pub skin_id: Option<Uuid>,
    pub skin_model: SkinModel,
    pub created_at: DateTime<Utc>,
}

impl Profile {
    pub fn offline(nickname: impl Into<String>, created_at: DateTime<Utc>) -> Result<Self> {
        let nickname = nickname.into();
        validate_nickname(&nickname)?;
        Ok(Self {
            profile_id: offline_player_uuid(&nickname),
            nickname,
            skin_id: None,
            skin_model: SkinModel::Classic,
            created_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub profile_id: Uuid,
    pub player_name: String,
    pub access_token: String,
    pub user_type: String,
    pub client_id: Option<String>,
    pub xuid: Option<String>,
}

impl Session {
    pub fn offline(profile: &Profile) -> Self {
        Self {
            profile_id: profile.profile_id,
            player_name: profile.nickname.clone(),
            access_token: "0".into(),
            user_type: "legacy".into(),
            client_id: None,
            xuid: None,
        }
    }
}

pub fn validate_nickname(nickname: &str) -> Result<()> {
    let length = nickname.chars().count();
    if !(3..=16).contains(&length) {
        return Err(DomainError::InvalidInput {
            field: "nickname",
            reason: "must contain 3 to 16 characters".into(),
        });
    }
    if !nickname
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '_')
    {
        return Err(DomainError::InvalidInput {
            field: "nickname",
            reason: "may contain only ASCII letters, digits and underscore".into(),
        });
    }
    Ok(())
}

/// Matches Java's `UUID.nameUUIDFromBytes("OfflinePlayer:<name>")` exactly.
pub fn offline_player_uuid(nickname: &str) -> Uuid {
    let mut hasher = Md5::new();
    hasher.update(format!("OfflinePlayer:{nickname}").as_bytes());
    let mut bytes: [u8; 16] = hasher.finalize().into();
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_uuid_matches_minecraft_algorithm() {
        assert_eq!(
            offline_player_uuid("Notch").to_string(),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }

    #[test]
    fn identity_is_stable_and_case_sensitive() {
        assert_eq!(offline_player_uuid("Player"), offline_player_uuid("Player"));
        assert_ne!(offline_player_uuid("Player"), offline_player_uuid("player"));
    }

    #[test]
    fn nickname_validation_matches_java_profile_constraints() {
        assert!(validate_nickname("Alex_123").is_ok());
        assert!(validate_nickname("a").is_err());
        assert!(validate_nickname("space name").is_err());
    }
}
