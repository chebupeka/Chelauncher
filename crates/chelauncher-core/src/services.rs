use std::sync::Arc;

use chelauncher_domain::{
    Result,
    instance::{
        INSTANCE_MANIFEST_VERSION, InstanceChangeSet, InstanceManifest, InstanceOrigin,
        InstanceOverrides, InstanceState, LoaderSpec,
    },
    profile::Profile,
};
use chrono::Utc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{InstanceRepository, MinecraftMetadataProvider, ProfileRepository};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreateInstanceRequest {
    pub display_name: String,
    pub directory_name: String,
    pub minecraft_version: String,
    pub loader: LoaderSpec,
    pub origin: InstanceOrigin,
}

#[derive(Clone)]
pub struct ProfileService {
    repository: Arc<dyn ProfileRepository>,
}

impl std::fmt::Debug for ProfileService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProfileService")
            .finish_non_exhaustive()
    }
}

impl ProfileService {
    pub fn new(repository: Arc<dyn ProfileRepository>) -> Self {
        Self { repository }
    }

    pub async fn create_offline(&self, nickname: String) -> Result<Profile> {
        let profile = Profile::offline(nickname, Utc::now())?;
        self.repository.save(&profile).await?;
        Ok(profile)
    }

    pub async fn list(&self) -> Result<Vec<Profile>> {
        self.repository.list().await
    }
}

#[derive(Clone)]
pub struct InstanceService {
    repository: Arc<dyn InstanceRepository>,
    minecraft_metadata: Arc<dyn MinecraftMetadataProvider>,
}

impl std::fmt::Debug for InstanceService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("InstanceService")
            .finish_non_exhaustive()
    }
}

impl InstanceService {
    pub fn new(
        repository: Arc<dyn InstanceRepository>,
        minecraft_metadata: Arc<dyn MinecraftMetadataProvider>,
    ) -> Self {
        Self {
            repository,
            minecraft_metadata,
        }
    }

    pub async fn create(&self, request: CreateInstanceRequest) -> Result<InstanceManifest> {
        let catalog = self
            .minecraft_metadata
            .version_catalog(true, CancellationToken::new())
            .await?;
        if !catalog
            .versions
            .iter()
            .any(|version| version.id == request.minecraft_version)
        {
            return Err(chelauncher_domain::DomainError::InvalidInput {
                field: "minecraftVersion",
                reason: "version is absent from the official Minecraft manifest".into(),
            });
        }
        let now = Utc::now();
        let instance = InstanceManifest {
            manifest_version: INSTANCE_MANIFEST_VERSION,
            id: Uuid::new_v4(),
            display_name: request.display_name,
            directory_name: request.directory_name,
            created_at: now,
            updated_at: now,
            minecraft_version: request.minecraft_version,
            loader: request.loader,
            origin: request.origin,
            icon: None,
            state: InstanceState::Ready,
            managed_mods: Vec::new(),
            changes: InstanceChangeSet::default(),
            overrides: InstanceOverrides::default(),
        };
        instance.validate()?;
        self.repository.create_atomic(&instance).await?;
        Ok(instance)
    }

    pub async fn list(&self) -> Result<Vec<InstanceManifest>> {
        self.repository.list().await
    }
}
