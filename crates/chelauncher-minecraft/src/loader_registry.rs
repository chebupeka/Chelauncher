use std::{collections::HashMap, sync::Arc};

use chelauncher_core::{LoaderProvider, LoaderRegistry};
use chelauncher_domain::{DomainError, Result, instance::LoaderType};

#[derive(Clone)]
pub struct StaticLoaderRegistry {
    providers: HashMap<LoaderType, Arc<dyn LoaderProvider>>,
}

impl std::fmt::Debug for StaticLoaderRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("StaticLoaderRegistry")
            .field("provider_count", &self.providers.len())
            .finish()
    }
}

impl StaticLoaderRegistry {
    pub fn new(providers: Vec<Arc<dyn LoaderProvider>>) -> Result<Self> {
        let mut by_type = HashMap::with_capacity(providers.len());
        for provider in providers {
            let loader_type = provider.loader_type();
            if by_type.insert(loader_type, provider).is_some() {
                return Err(DomainError::Conflict(format!(
                    "multiple providers registered for {loader_type:?}"
                )));
            }
        }
        Ok(Self { providers: by_type })
    }
}

impl LoaderRegistry for StaticLoaderRegistry {
    fn provider(&self, loader_type: LoaderType) -> Result<Arc<dyn LoaderProvider>> {
        self.providers.get(&loader_type).cloned().ok_or_else(|| {
            DomainError::Incompatible(format!("{loader_type:?} loader provider is unavailable"))
        })
    }
}
