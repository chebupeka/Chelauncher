use std::path::{Path, PathBuf};

use chelauncher_domain::{DomainError, Result};
use directories::ProjectDirs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub root: PathBuf,
    pub app: PathBuf,
    pub bootstrap: PathBuf,
    pub runtime: PathBuf,
    pub cache: PathBuf,
    pub java: PathBuf,
    pub minecraft: PathBuf,
    pub profiles: PathBuf,
    pub logs: PathBuf,
    pub temp: PathBuf,
    pub instances: PathBuf,
    pub database: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Result<Self> {
        let project = ProjectDirs::from("dev", "Chelauncher", "Chelauncher").ok_or_else(|| {
            DomainError::Internal(
                "operating system did not provide an application data path".into(),
            )
        })?;
        Ok(Self::from_root(project.data_local_dir()))
    }

    pub fn from_root(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        Self {
            app: root.join("app"),
            bootstrap: root.join("bootstrap"),
            runtime: root.join("runtime"),
            cache: root.join("cache"),
            java: root.join("java"),
            minecraft: root.join("minecraft"),
            profiles: root.join("profiles"),
            logs: root.join("logs"),
            temp: root.join("temp"),
            instances: root.join("instances"),
            database: root.join("state.db"),
            root,
        }
    }

    pub async fn ensure_layout(&self) -> Result<()> {
        let directories = [
            &self.root,
            &self.app,
            &self.bootstrap,
            &self.runtime,
            &self.cache,
            &self.java,
            &self.minecraft,
            &self.profiles,
            &self.logs,
            &self.temp,
            &self.instances,
        ];
        for directory in directories {
            tokio::fs::create_dir_all(directory)
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        for shared in ["assets", "libraries", "versions"] {
            tokio::fs::create_dir_all(self.minecraft.join(shared))
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        for cache in ["curseforge", "metadata", "icons", "downloads"] {
            tokio::fs::create_dir_all(self.cache.join(cache))
                .await
                .map_err(|error| DomainError::Io(error.to_string()))?;
        }
        Ok(())
    }
}
