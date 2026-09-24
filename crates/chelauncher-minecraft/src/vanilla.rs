use async_trait::async_trait;
use chelauncher_core::{LoaderInstallRequest, LoaderLaunchMetadata, LoaderProvider, LoaderVersion};
use chelauncher_domain::{Result, instance::LoaderType};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Default, Clone, Copy)]
pub struct VanillaLoaderProvider;

#[async_trait]
impl LoaderProvider for VanillaLoaderProvider {
    fn loader_type(&self) -> LoaderType {
        LoaderType::Vanilla
    }

    async fn versions(
        &self,
        _minecraft_version: &str,
        _cancellation: CancellationToken,
    ) -> Result<Vec<LoaderVersion>> {
        Ok(Vec::new())
    }

    async fn install(
        &self,
        _request: &LoaderInstallRequest,
        _cancellation: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        Ok(LoaderLaunchMetadata {
            main_class: None,
            libraries: Vec::new(),
            jvm_args: Vec::new(),
            game_args: Vec::new(),
        })
    }
}
