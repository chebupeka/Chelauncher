use crate::{CurseForgeApiKey, CurseForgeProvider};
use chelauncher_domain::{DomainError, Result};
use std::sync::Arc;

pub struct CurseForgeConnection {
    provider: Option<Arc<CurseForgeProvider>>,
}

impl std::fmt::Debug for CurseForgeConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurseForgeConnection")
            .finish_non_exhaustive()
    }
}

impl CurseForgeConnection {
    pub fn bundled(key: Option<&str>) -> Result<Self> {
        let provider = key
            .map(CurseForgeApiKey::new)
            .transpose()?
            .map(CurseForgeProvider::new)
            .transpose()?
            .map(Arc::new);
        Ok(Self { provider })
    }

    pub fn configured(&self) -> bool {
        self.provider.is_some()
    }

    pub fn provider(&self) -> Result<Arc<CurseForgeProvider>> {
        self.provider
            .clone()
            .ok_or(DomainError::AuthenticationRequired("CurseForge"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_key_connects_without_local_settings_and_is_redacted() {
        let connection = CurseForgeConnection::bundled(Some("test-key")).unwrap();
        assert!(connection.configured());
        assert!(connection.provider().is_ok());
        assert!(!format!("{connection:?}").contains("test-key"));
        let missing = CurseForgeConnection::bundled(None).unwrap();
        assert!(!missing.configured());
        assert!(matches!(
            missing.provider(),
            Err(DomainError::AuthenticationRequired(_))
        ));
    }
}
