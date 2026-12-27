//! Evaluate the enabled JARs for a dedicated server independently from client checks.
use super::io_error;
use super::mod_metadata::{self, JarMetadata, NewJar, Relation};
use chelauncher_domain::{
    DomainError, Result,
    instance::{LoaderSpec, LoaderType},
};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ServerMod {
    pub filename: String,
    pub name: String,
    /// An absent reason means this file can be selected for the server.
    pub excluded: Option<String>,
    pub included: bool,
    pub size: u64,
    pub modified: u128,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerPlan {
    pub files: Vec<ServerMod>,
    pub issues: Vec<String>,
}

fn known_client(metadata: &JarMetadata) -> bool {
    !metadata.mods.is_empty()
        && metadata.mods.iter().all(|m| {
            matches!(
                m.id.as_str(),
                "iris"
                    | "sodium"
                    | "indium"
                    | "sodium_extra"
                    | "reeses_sodium_options"
                    | "rubidium"
                    | "embeddium"
                    | "oculus"
                    | "modmenu"
                    | "entityculling"
                    | "dynamic_fps"
                    | "lambdynlights"
                    | "betterf3"
                    | "customskinloader"
                    | "chelauncher_menu"
            )
        })
}

fn classify(
    path: &Path,
    name: &str,
    loader: LoaderType,
) -> std::result::Result<JarMetadata, String> {
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("chelauncher-menu-") || lower.starts_with("chelauncher-customskinloader") {
        return Err("Интерфейс лаунчера".into());
    }
    if loader == LoaderType::Vanilla {
        return Err("Сервер Vanilla не загружает моды".into());
    }
    if let Some(data) = mod_metadata::server_jar(path, loader) {
        if known_client(&data) {
            return Err("Клиентский мод".into());
        }
        return Ok(data);
    }
    if matches!(loader, LoaderType::Fabric | LoaderType::Quilt)
        && mod_metadata::read_jar(path, loader).is_some()
    {
        return Err("Только для клиента по данным мода".into());
    }
    Err("Нет подходящих метаданных загрузчика".into())
}
/// Re-scanned on start under the instance lock. The exclusion list may remove
/// candidates but cannot add a file outside the active instance.
pub fn server_plan(
    folder: &Path,
    loader: &LoaderSpec,
    version: &str,
    omitted: &[String],
) -> Result<ServerPlan> {
    let mut plan = ServerPlan::default();
    match std::fs::symlink_metadata(folder) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(plan),
        Ok(m) if m.is_dir() && super::regular(&m) => {}
        _ => {
            return Err(DomainError::Conflict(
                "Папка модов недоступна или является ссылкой.".into(),
            ));
        }
    }
    let mut selected = Vec::new();
    for entry in std::fs::read_dir(folder).map_err(io_error)? {
        let entry = entry.map_err(io_error)?;
        let Ok(filename) = entry.file_name().into_string() else {
            continue;
        };
        if !filename.to_ascii_lowercase().ends_with(".jar") {
            continue;
        }
        let meta = std::fs::symlink_metadata(entry.path()).map_err(io_error)?;
        if !meta.is_file() || !super::regular(&meta) {
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |t| t.as_millis());
        let mut row = ServerMod {
            name: filename.clone(),
            filename,
            excluded: None,
            included: false,
            size: meta.len(),
            modified,
        };
        match classify(&entry.path(), &row.filename, loader.loader_type) {
            Ok(data) => {
                if let Some(name) = data.mods.first().and_then(|m| m.name.clone()) {
                    row.name = name;
                }
                if !omitted.contains(&row.filename) {
                    row.included = true;
                    selected.push((row.filename.clone(), row.name.clone(), data));
                }
            }
            Err(reason) => row.excluded = Some(reason),
        }
        plan.files.push(row);
    }
    plan.files.sort_by(|a, b| a.filename.cmp(&b.filename));
    selected.sort_by(|a, b| a.0.cmp(&b.0));
    let mut provided = mod_metadata::builtin_ids(loader, version)
        .into_iter()
        .collect::<HashSet<_>>();
    let mut sources = HashMap::new();
    let mut jars = Vec::new();
    for (filename, name, metadata) in &selected {
        for m in &metadata.mods {
            if let Some(other) = sources.insert(&m.id, filename) {
                plan.issues
                    .push(format!("Две копии {} в {other} и {filename}", m.id));
            }
            provided.insert(&m.id);
        }
        for m in &metadata.bundled {
            provided.insert(&m.id);
        }
        jars.push(NewJar {
            file_key: filename,
            name,
            metadata,
        });
    }
    for jar in &jars {
        for dep in &jar.metadata.requirements {
            if dep.relation == Relation::Depends && !provided.contains(dep.id.as_str()) {
                plan.issues.push(format!(
                    "Для «{}» нужен мод {} на сервере.",
                    jar.name, dep.id
                ));
            }
        }
    }
    if let Err(issue) = mod_metadata::check(loader, version, &jars, &[]) {
        plan.issues.push(issue.reason);
    }
    plan.issues.sort();
    plan.issues.dedup();
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    fn jar(root: &Path, name: &str, desc: &str, code: &str) {
        let mut writer = zip::ZipWriter::new(std::fs::File::create(root.join(name)).unwrap());
        writer
            .start_file(desc, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(code.as_bytes()).unwrap();
        writer.finish().unwrap();
    }
    #[test]
    fn separates_client_server_and_required_mods() {
        let dir = tempfile::tempdir().unwrap();
        let add = |file: &str, meta: &str| jar(dir.path(), file, "fabric.mod.json", meta);
        add(
            "client.jar",
            r#"{"schemaVersion":1,"id":"hud","version":"1","environment":"client"}"#,
        );
        add(
            "lib.jar",
            r#"{"schemaVersion":1,"id":"base","version":"1","environment":"server"}"#,
        );
        add(
            "both.jar",
            r#"{"schemaVersion":1,"id":"both","version":"1","depends":{"base":"*","minecraft":">=1.20"}}"#,
        );
        add("other.jar.disabled", r#"{"schemaVersion":1,"id":"other"}"#);
        let loader = LoaderSpec {
            loader_type: LoaderType::Fabric,
            version: Some("0.16.0".into()),
        };
        let plan = server_plan(dir.path(), &loader, "1.21", &[]).unwrap();
        assert_eq!(plan.files.len(), 3);
        assert!(plan.issues.is_empty(), "{:?}", plan.issues);
        assert_eq!(plan.files.iter().filter(|r| r.included).count(), 2);
        let plan = server_plan(dir.path(), &loader, "1.21", &["lib.jar".into()]).unwrap();
        assert!(plan.issues.iter().any(|e| e.contains("base")));
    }
    #[test]
    fn fml_server_checks_only_relevant_dependencies() {
        let dir = tempfile::tempdir().unwrap();
        jar(
            dir.path(),
            "forge.jar",
            "META-INF/mods.toml",
            r#"
            [[mods]]
            modId="sample"
            version="1.0"
            [[dependencies.sample]]
            modId="clientlib"
            mandatory=true
            side="CLIENT"
            [[dependencies.sample]]
            modId="serverlib"
            mandatory=true
            side="SERVER"
        "#,
        );
        let loader = LoaderSpec {
            loader_type: LoaderType::Forge,
            version: Some("47.4.0".into()),
        };
        let plan = server_plan(dir.path(), &loader, "1.20.1", &[]).unwrap();
        assert!(plan.issues.iter().any(|e| e.contains("serverlib")));
        assert!(!plan.issues.iter().any(|e| e.contains("clientlib")));
    }
}
