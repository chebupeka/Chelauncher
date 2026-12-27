use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use async_trait::async_trait;
use chelauncher_core::{LaunchPlanner, LaunchRequest, LoaderLaunchMetadata, MinecraftInstallation};
use chelauncher_domain::{
    DomainError, Result, instance::InstanceManifest, launch::LaunchPlan, profile::Session,
};

use crate::{
    arguments::resolve_arguments, java::satisfies_java_major, metadata::VersionMetadata,
    rules::RuleContext,
};

#[derive(Debug, Clone)]
pub struct VanillaLaunchPlanner {
    launcher_name: String,
    launcher_version: String,
}

impl Default for VanillaLaunchPlanner {
    fn default() -> Self {
        Self::new()
    }
}

impl VanillaLaunchPlanner {
    pub fn new() -> Self {
        Self {
            launcher_name: "Chelauncher".into(),
            launcher_version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    async fn read_metadata(path: &Path) -> Result<VersionMetadata> {
        let bytes = tokio::fs::read(path)
            .await
            .map_err(|error| DomainError::Io(error.to_string()))?;
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: path.display().to_string(),
            reason: error.to_string(),
        })
    }

    fn launch_variables(
        &self,
        session: &Session,
        installation: &MinecraftInstallation,
        metadata: &VersionMetadata,
        game_directory: &Path,
        classpath_entries: &[PathBuf],
    ) -> Result<BTreeMap<String, String>> {
        let classpath = std::env::join_paths(classpath_entries)
            .map_err(|error| DomainError::InvalidInput {
                field: "classpath",
                reason: error.to_string(),
            })?
            .to_string_lossy()
            .into_owned();
        Ok(BTreeMap::from([
            ("auth_player_name".into(), session.player_name.clone()),
            (
                "auth_uuid".into(),
                session.profile_id.as_simple().to_string(),
            ),
            ("auth_access_token".into(), session.access_token.clone()),
            (
                "auth_session".into(),
                format!(
                    "token:{}:{}",
                    session.access_token,
                    session.profile_id.as_simple()
                ),
            ),
            ("user_type".into(), session.user_type.clone()),
            ("user_properties".into(), "{}".into()),
            ("version_name".into(), installation.version_id.clone()),
            (
                "version_type".into(),
                if metadata.version_type.is_empty() {
                    "release".into()
                } else {
                    metadata.version_type.clone()
                },
            ),
            (
                "game_directory".into(),
                game_directory.to_string_lossy().into_owned(),
            ),
            (
                "assets_root".into(),
                installation.assets_root.to_string_lossy().into_owned(),
            ),
            (
                "assets_index_name".into(),
                installation.asset_index_name.clone(),
            ),
            (
                "game_assets".into(),
                if installation.map_legacy_assets_to_resources {
                    game_directory.join("resources")
                } else {
                    installation
                        .legacy_assets_directory
                        .clone()
                        .unwrap_or_else(|| installation.assets_root.clone())
                }
                .to_string_lossy()
                .into_owned(),
            ),
            (
                "natives_directory".into(),
                installation
                    .natives_directory
                    .to_string_lossy()
                    .into_owned(),
            ),
            ("classpath".into(), classpath),
            (
                "classpath_separator".into(),
                if cfg!(windows) { ";" } else { ":" }.into(),
            ),
            (
                "library_directory".into(),
                installation.libraries_root.to_string_lossy().into_owned(),
            ),
            ("launcher_name".into(), self.launcher_name.clone()),
            ("launcher_version".into(), self.launcher_version.clone()),
            (
                "clientid".into(),
                session.client_id.clone().unwrap_or_default(),
            ),
            ("auth_xuid".into(), session.xuid.clone().unwrap_or_default()),
            ("resolution_width".into(), "854".into()),
            ("resolution_height".into(), "480".into()),
        ]))
    }

    fn rule_context() -> RuleContext {
        let mut context = RuleContext::current();
        context.features.insert("is_demo_user".into(), false);
        context
            .features
            .insert("has_custom_resolution".into(), false);
        context
            .features
            .insert("has_quick_plays_support".into(), false);
        context
    }

    fn build_jvm_args(
        &self,
        metadata: &VersionMetadata,
        installation: &MinecraftInstallation,
        instance: &InstanceManifest,
        memory_mib: u32,
        resolved: Vec<String>,
        loader: &LoaderLaunchMetadata,
    ) -> Result<Vec<String>> {
        let mut arguments = remove_metadata_classpath(resolved)?;
        if metadata.arguments.is_none() {
            arguments.extend([
                format!(
                    "-Djava.library.path={}",
                    installation.natives_directory.to_string_lossy()
                ),
                format!("-Dminecraft.launcher.brand={}", self.launcher_name),
                format!("-Dminecraft.launcher.version={}", self.launcher_version),
            ]);
        }
        let specified = |short: &str, long: &str| {
            arguments
                .iter()
                .chain(&loader.jvm_args)
                .chain(&instance.overrides.extra_jvm_args)
                .any(|value| value.starts_with(short) || value.starts_with(long))
        };
        let initial = specified("-Xms", "-XX:InitialHeapSize=");
        let maximum = specified("-Xmx", "-XX:MaxHeapSize=");
        if !initial && !maximum {
            arguments.push("-Xms512M".into());
        }
        if !maximum {
            arguments.push(format!("-Xmx{memory_mib}M"));
        }
        if let (Some(logging), Some(path)) = (&metadata.logging, &installation.logging_config) {
            arguments.push(
                logging
                    .client
                    .argument
                    .replace("${path}", &path.to_string_lossy()),
            );
        }
        arguments.extend(loader.jvm_args.clone());
        arguments.extend(instance.overrides.extra_jvm_args.clone());
        Ok(arguments)
    }
}

#[async_trait]
impl LaunchPlanner for VanillaLaunchPlanner {
    async fn create_plan(&self, request: LaunchRequest<'_>) -> Result<LaunchPlan> {
        let LaunchRequest {
            instance,
            session,
            java,
            memory_mib,
            vanilla_mode: _,
            measure_vanilla: _,
            installation,
            loader,
            game_directory,
        } = request;
        if memory_mib < 1024 {
            return Err(DomainError::InvalidInput {
                field: "memoryMib",
                reason: "must be at least 1024 MiB".into(),
            });
        }
        if !satisfies_java_major(installation.required_java_major, java.major_version) {
            return Err(DomainError::Incompatible(format!(
                "Minecraft {} requires Java {}, but Java {} was selected",
                installation.version_id, installation.required_java_major, java.major_version
            )));
        }
        if instance.minecraft_version != installation.version_id {
            return Err(DomainError::Incompatible(
                "installed Minecraft version does not match the instance".into(),
            ));
        }

        let metadata = Self::read_metadata(&installation.metadata_path).await?;
        let classpath = merged_classpath(&installation.libraries, &loader.libraries);
        let variables =
            self.launch_variables(session, installation, &metadata, game_directory, &classpath)?;
        let resolved = resolve_arguments(&metadata, &variables, &Self::rule_context())?;
        let mut jvm_args = self.build_jvm_args(
            &metadata,
            installation,
            instance,
            memory_mib,
            resolved.jvm,
            loader,
        )?;

        let vanilla =
            crate::optimizer::configure(&request, &metadata, &classpath, &mut jvm_args).await;
        let redacted_argument_indexes = access_token_indexes(&resolved.game);
        let mut game_args = resolved.game;
        game_args.extend(loader.game_args.clone());
        game_args.extend(instance.overrides.extra_game_args.clone());
        let plan = LaunchPlan {
            java_executable: java.executable.clone(),
            jvm_args,
            classpath,
            main_class: loader
                .main_class
                .clone()
                .unwrap_or_else(|| installation.main_class.clone()),
            game_args,
            environment: BTreeMap::new(),
            working_directory: game_directory.to_path_buf(),
            redacted_argument_indexes,
            vanilla,
        };
        plan.validate()?;
        Ok(plan)
    }
}

/// Loader libraries win over vanilla ones of the same artifact, as in the official launcher.
fn merged_classpath(vanilla: &[PathBuf], loader: &[PathBuf]) -> Vec<PathBuf> {
    // `<group>/<artifact>/<version>/<file>.jar`: the artifact folder identifies a library.
    let artifact = |path: &PathBuf| path.parent().and_then(Path::parent).map(Path::to_path_buf);
    let replaced: std::collections::HashSet<_> = loader.iter().filter_map(artifact).collect();
    vanilla
        .iter()
        .filter(|path| artifact(path).is_none_or(|folder| !replaced.contains(&folder)))
        .chain(loader)
        .cloned()
        .collect()
}

fn remove_metadata_classpath(arguments: Vec<String>) -> Result<Vec<String>> {
    let mut result = Vec::with_capacity(arguments.len());
    let mut iterator = arguments.into_iter();
    while let Some(argument) = iterator.next() {
        if matches!(argument.as_str(), "-cp" | "-classpath" | "--class-path") {
            iterator
                .next()
                .ok_or_else(|| DomainError::IntegrityFailure {
                    artifact: "Minecraft JVM arguments".into(),
                    reason: "classpath option has no value".into(),
                })?;
        } else {
            result.push(argument);
        }
    }
    Ok(result)
}

fn access_token_indexes(arguments: &[String]) -> Vec<usize> {
    arguments
        .windows(2)
        .enumerate()
        .filter_map(|(index, pair)| (pair[0] == "--accessToken").then_some(index + 1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn loader_libraries_replace_vanilla_copies_of_the_same_artifact() {
        let vanilla = vec![
            PathBuf::from("libraries/org/ow2/asm/asm/9.3/asm-9.3.jar"),
            PathBuf::from("libraries/com/mojang/brigadier/1.0/brigadier-1.0.jar"),
            PathBuf::from("versions/1.20.1/1.20.1.jar"),
        ];
        let loader = vec![PathBuf::from("libraries/org/ow2/asm/asm/9.7/asm-9.7.jar")];
        assert_eq!(
            merged_classpath(&vanilla, &loader),
            [
                PathBuf::from("libraries/com/mojang/brigadier/1.0/brigadier-1.0.jar"),
                PathBuf::from("versions/1.20.1/1.20.1.jar"),
                PathBuf::from("libraries/org/ow2/asm/asm/9.7/asm-9.7.jar"),
            ]
        );
    }

    #[test]
    fn metadata_classpath_is_removed_for_structured_plan() {
        assert_eq!(
            remove_metadata_classpath(vec![
                "-Dfoo=bar".into(),
                "-cp".into(),
                "a;b".into(),
                "-Dbaz=qux".into(),
            ])
            .unwrap(),
            ["-Dfoo=bar", "-Dbaz=qux"]
        );
    }

    #[test]
    fn access_token_value_is_marked_for_redaction() {
        assert_eq!(
            access_token_indexes(&[
                "--username".into(),
                "Alex".into(),
                "--accessToken".into(),
                "secret".into()
            ]),
            [3]
        );
    }

    #[test]
    fn legacy_launch_placeholders_are_populated() {
        let planner = VanillaLaunchPlanner::new();
        let session = Session {
            profile_id: Uuid::parse_str("b50ad385-829d-3141-a216-7e7d7539ba7f").unwrap(),
            player_name: "Notch".into(),
            access_token: "0".into(),
            user_type: "legacy".into(),
            client_id: None,
            xuid: None,
        };
        let metadata: VersionMetadata = serde_json::from_str(
            r#"{
                "id":"1.5.2",
                "mainClass":"net.minecraft.launchwrapper.Launch",
                "minecraftArguments":"${auth_player_name} ${auth_session} --assetsDir ${game_assets}"
            }"#,
        )
        .unwrap();
        let installation = MinecraftInstallation {
            version_id: "1.5.2".into(),
            metadata_path: PathBuf::from("1.5.2.json"),
            client_jar: PathBuf::from("1.5.2.jar"),
            libraries: vec![PathBuf::from("1.5.2.jar")],
            libraries_root: PathBuf::from("libraries"),
            natives_directory: PathBuf::from("natives"),
            assets_root: PathBuf::from("assets"),
            asset_index_name: "pre-1.6".into(),
            legacy_assets_directory: Some(PathBuf::from("assets/virtual/pre-1.6")),
            map_legacy_assets_to_resources: true,
            logging_config: None,
            main_class: metadata.main_class.clone(),
            required_java_major: 8,
        };
        let game_directory = PathBuf::from("instances/test/minecraft");
        let variables = planner
            .launch_variables(
                &session,
                &installation,
                &metadata,
                &game_directory,
                &installation.libraries,
            )
            .unwrap();
        let resolved = resolve_arguments(&metadata, &variables, &RuleContext::current()).unwrap();

        assert_eq!(resolved.game[0], "Notch");
        assert!(resolved.game[1].starts_with("token:0:"));
        assert_eq!(
            PathBuf::from(&resolved.game[3]),
            game_directory.join("resources")
        );
    }
}
