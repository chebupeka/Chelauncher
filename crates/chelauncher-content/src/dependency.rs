use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::Arc,
};

use async_trait::async_trait;
use chelauncher_core::{ContentProvider, DependencyCandidate, DependencyPlan, DependencyResolver};
use chelauncher_domain::{
    DomainError, Result,
    content::{ContentFile, DependencyRelation},
    instance::LoaderType,
};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct ProviderDependencyResolver {
    provider: Arc<dyn ContentProvider>,
}

impl std::fmt::Debug for ProviderDependencyResolver {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProviderDependencyResolver")
            .field("provider", &self.provider.id())
            .finish()
    }
}

impl ProviderDependencyResolver {
    pub fn new(provider: Arc<dyn ContentProvider>) -> Self {
        Self { provider }
    }
}

#[async_trait]
impl DependencyResolver for ProviderDependencyResolver {
    async fn resolve_required(
        &self,
        roots: &[ContentFile],
        installed_project_ids: &[String],
        minecraft_version: &str,
        loader: LoaderType,
        cancellation: CancellationToken,
    ) -> Result<DependencyPlan> {
        let installed: HashSet<&str> = installed_project_ids.iter().map(String::as_str).collect();
        let mut selected: BTreeMap<String, ContentFile> = roots
            .iter()
            .map(|file| (file.project_id.clone(), file.clone()))
            .collect();
        let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut pending: Vec<String> = selected.keys().cloned().collect();
        let mut already_satisfied = BTreeSet::new();

        while let Some(project_id) = pending.pop() {
            if cancellation.is_cancelled() {
                return Err(DomainError::Conflict(
                    "dependency resolution cancelled".into(),
                ));
            }
            let file = selected.get(&project_id).ok_or_else(|| {
                DomainError::Internal("dependency graph lost a selected file".into())
            })?;
            let required: Vec<String> = file
                .dependencies
                .iter()
                .filter(|dependency| dependency.relation == DependencyRelation::Required)
                .map(|dependency| dependency.project_id.clone())
                .collect();
            graph
                .entry(project_id.clone())
                .or_default()
                .extend(required.iter().cloned());

            for dependency_id in required {
                if installed.contains(dependency_id.as_str()) {
                    already_satisfied.insert(dependency_id);
                    continue;
                }
                if selected.contains_key(&dependency_id) {
                    continue;
                }
                let files = self
                    .provider
                    .files(
                        &dependency_id,
                        Some(minecraft_version),
                        Some(loader),
                        cancellation.clone(),
                    )
                    .await?;
                let candidate = files.into_iter().find(|file| {
                    file.minecraft_versions.iter().any(|version| version == minecraft_version)
                        && (loader == LoaderType::Vanilla || file.loaders.is_empty() || file.loaders.contains(&loader))
                }).ok_or_else(|| DomainError::Incompatible(format!(
                    "required CurseForge project {dependency_id} has no file for Minecraft {minecraft_version} and {loader:?}"
                )))?;
                selected.insert(dependency_id.clone(), candidate);
                pending.push(dependency_id);
            }
        }

        let order = dependency_first_order(&graph)?;
        let ordered = order
            .into_iter()
            .filter(|project_id| !installed.contains(project_id.as_str()))
            .filter_map(|project_id| {
                selected
                    .remove(&project_id)
                    .map(|selected_file| DependencyCandidate {
                        project_id,
                        selected_file,
                    })
            })
            .collect();
        Ok(DependencyPlan {
            ordered,
            already_satisfied: already_satisfied.into_iter().collect(),
        })
    }
}

fn dependency_first_order(graph: &BTreeMap<String, BTreeSet<String>>) -> Result<Vec<String>> {
    fn visit(
        node: &str,
        graph: &BTreeMap<String, BTreeSet<String>>,
        temporary: &mut BTreeSet<String>,
        permanent: &mut BTreeSet<String>,
        output: &mut Vec<String>,
    ) -> Result<()> {
        if permanent.contains(node) {
            return Ok(());
        }
        if !temporary.insert(node.to_owned()) {
            return Err(DomainError::Incompatible(format!(
                "dependency cycle detected at project {node}"
            )));
        }
        if let Some(dependencies) = graph.get(node) {
            for dependency in dependencies {
                visit(dependency, graph, temporary, permanent, output)?;
            }
        }
        temporary.remove(node);
        permanent.insert(node.to_owned());
        output.push(node.to_owned());
        Ok(())
    }

    let mut temporary = BTreeSet::new();
    let mut permanent = BTreeSet::new();
    let mut output = Vec::new();
    for node in graph.keys() {
        visit(node, graph, &mut temporary, &mut permanent, &mut output)?;
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dependencies_are_ordered_before_dependants() {
        let graph = BTreeMap::from([
            ("a".into(), BTreeSet::from(["b".into(), "c".into()])),
            ("b".into(), BTreeSet::from(["c".into()])),
        ]);
        let order = dependency_first_order(&graph).unwrap();
        assert!(order.iter().position(|x| x == "c") < order.iter().position(|x| x == "b"));
        assert!(order.iter().position(|x| x == "b") < order.iter().position(|x| x == "a"));
    }

    #[test]
    fn cycles_are_rejected() {
        let graph = BTreeMap::from([
            ("a".into(), BTreeSet::from(["b".into()])),
            ("b".into(), BTreeSet::from(["a".into()])),
        ]);
        assert!(dependency_first_order(&graph).is_err());
    }
}
