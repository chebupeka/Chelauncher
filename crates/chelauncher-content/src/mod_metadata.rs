//! What mod JARs declare about themselves, and the checks the loader runs on them at launch.
//!
//! Fabric reads `fabric.mod.json`, Quilt `quilt.mod.json` (or Fabric's file), Forge
//! `META-INF/mods.toml` and `NeoForge` `META-INF/neoforge.mods.toml` (`mods.toml` before 20.5).
//! Only what the loader itself would refuse is refused; anything uncertain is let through,
//! because a wrong refusal blocks a mod that works.

use std::{
    collections::HashMap,
    io::{Cursor, Read, Seek},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

use chelauncher_domain::instance::{LoaderSpec, LoaderType};
use serde_json::Value;
use zip::ZipArchive;

use super::{manage::DISABLED_SUFFIX, mod_versions::Constraint};

pub(super) const MAX_METADATA_BYTES: u64 = 1024 * 1024;
/// Bigger nested JARs are native libraries, never mods others depend on.
const MAX_NESTED_JAR_BYTES: u64 = 16 * 1024 * 1024;
const MAX_NESTING: usize = 2;

/// Fabric Loader versions that the stable Quilt Loader releases stand in for (`provides` in the
/// `quilt.mod.json` of their JARs on maven.quiltmc.org); newer releases do not always provide a
/// newer one. Fabric mods on other Quilt releases are not checked against it.
const QUILT_FABRIC_LOADER: &[(&str, &str)] = &[
    ("0.30.1", "0.19.3"),
    ("0.30.0", "0.19.2"),
    ("0.29.2", "0.17.2"),
    ("0.29.1", "0.16.14"),
    ("0.29.0", "0.16.14"),
    ("0.28.1", "0.16.10"),
    ("0.28.0", "0.16.10"),
    ("0.27.1", "0.16.9"),
    ("0.27.0", "0.16.7"),
    ("0.26.4", "0.16.4"),
    ("0.26.3", "0.15.11"),
    ("0.26.2", "0.16.0"),
    ("0.26.1", "0.15.11"),
    ("0.26.0", "0.15.11"),
    ("0.25.0", "0.15.7"),
    ("0.24.0", "0.15.7"),
    ("0.23.1", "0.15.3"),
    ("0.23.0", "0.15.3"),
    ("0.22.0", "0.14.24"),
    ("0.21.2", "0.14.24"),
    ("0.21.1", "0.14.22"),
    ("0.21.0", "0.14.22"),
    ("0.20.2", "0.14.22"),
    ("0.20.1", "0.14.22"),
    ("0.20.0", "0.14.22"),
    ("0.19.5", "0.14.22"),
    ("0.19.4", "0.14.22"),
    ("0.19.3", "0.14.21"),
    ("0.19.2", "0.14.21"),
    ("0.19.1", "0.14.21"),
    ("0.19.0", "0.14.21"),
    ("0.18.10", "0.14.19"),
    ("0.18.9", "0.14.19"),
    ("0.18.8", "0.14.19"),
    ("0.18.7", "0.14.18"),
    ("0.18.6", "0.14.18"),
    ("0.18.5", "0.14.17"),
    ("0.18.4", "0.14.17"),
    ("0.18.3", "0.14.14"),
    ("0.18.2", "0.14.14"),
    ("0.18.1", "0.14.13"),
    ("0.17.11", "0.14.13"),
    ("0.17.10", "0.14.13"),
    ("0.17.8", "0.14.11"),
    ("0.17.7", "0.14.10"),
    ("0.17.6", "0.14.10"),
    ("0.17.5", "0.14.10"),
    ("0.17.4", "0.14.9"),
    ("0.17.3", "0.14.9"),
    ("0.17.1", "0.14.8"),
    ("0.17.0", "0.14.7"),
    ("0.16.1", "0.13.3"),
    ("0.16.0", "0.13.3"),
];

/// Versions FML also accepts when a range misses the real one (its `VersionSupportMatrix`), by
/// loader and game release: mods built for 1.21 load on 1.21.1. The table only ever lets more
/// through; `NeoForge` for 1.20.1 has none. Taken from Forge's `VersionSupportMatrix` (fmllauncher
/// on 1.16.x, fmlloader on 1.19.2–26.x; 1.17.x and 1.18.x have it disabled) and from `NeoForge`'s
/// `FancyModLoader` branches.
const FML_STAND_INS: &[(LoaderType, &str, &str, &str)] = &[
    (LoaderType::Forge, "1.16.4", "minecraft", "1.16.3"),
    (LoaderType::Forge, "1.16.4", "minecraft", "1.16.4"),
    (LoaderType::Forge, "1.16.4", "forge", "34.1.42"),
    (LoaderType::Forge, "1.16.4", "forge", "35.1.37"),
    (LoaderType::Forge, "1.16.4", "javafml", "34"),
    (LoaderType::Forge, "1.16.4", "javafml", "35"),
    (LoaderType::Forge, "1.16.5", "minecraft", "1.16.3"),
    (LoaderType::Forge, "1.16.5", "minecraft", "1.16.4"),
    (LoaderType::Forge, "1.16.5", "forge", "34.1.42"),
    (LoaderType::Forge, "1.16.5", "forge", "35.1.37"),
    (LoaderType::Forge, "1.16.5", "javafml", "34"),
    (LoaderType::Forge, "1.16.5", "javafml", "35"),
    (LoaderType::Forge, "1.19.2", "minecraft", "1.19.1"),
    (LoaderType::Forge, "1.19.2", "forge", "42.0.9"),
    (LoaderType::Forge, "1.19.2", "javafml", "42"),
    (LoaderType::Forge, "1.20.1", "forge", "47.1.79"),
    (LoaderType::Forge, "1.21.1", "minecraft", "1.21"),
    (LoaderType::Forge, "1.21.1", "forge", "51.0.33"),
    (LoaderType::Forge, "1.21.1", "javafml", "51"),
    (LoaderType::NeoForge, "1.21.1", "minecraft", "1.21"),
    (LoaderType::NeoForge, "1.21.1", "neoforge", "21.0.166"),
    (LoaderType::NeoForge, "1.21.8", "minecraft", "1.21.7"),
    (LoaderType::NeoForge, "1.21.8", "neoforge", "21.7.26-beta"),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct JarMetadata {
    /// The mods the file is: usually one, Forge JARs may hold several.
    pub mods: Vec<ModInfo>,
    /// Mods it carries inside or stands in for: nested JARs and `provides`.
    pub bundled: Vec<ModInfo>,
    pub requirements: Vec<Requirement>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModInfo {
    pub id: String,
    pub name: Option<String>,
    /// `None` when unknown, such as an unexpanded `${file.jarVersion}`.
    pub version: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Relation {
    Depends,
    Breaks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Requirement {
    pub id: String,
    pub relation: Relation,
    pub constraint: Constraint,
}

impl JarMetadata {
    fn name(&self) -> Option<&str> {
        self.mods
            .first()
            .map(|item| item.name.as_deref().unwrap_or(&item.id))
    }

    /// Whether both files are the same mod, recognized by a mod id they both are.
    pub fn same_mod(&self, other: &Self) -> bool {
        self.mods
            .iter()
            .any(|item| other.mods.iter().any(|known| known.id == item.id))
    }
}

/// Reads the metadata `loader` uses from a JAR; `None` when it has none or it cannot be read.
pub(super) fn read_jar(path: &Path, loader: LoaderType) -> Option<JarMetadata> {
    let file = std::fs::File::open(path).ok()?;
    let metadata = ZipArchive::new(std::io::BufReader::new(file))
        .ok()
        .and_then(|mut archive| parse_archive(&mut archive, loader, 0, Side::Client));
    if metadata.is_none() {
        tracing::debug!(path = %path.display(), "mod file has no readable loader metadata");
    }
    metadata
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Client,
    Server,
}
impl Side {
    fn excluded(self) -> &'static str {
        match self {
            Self::Client => "server",
            Self::Server => "client",
        }
    }
}
/// Keep the same version/range checks on both sides, including mods inside nested JARs.
pub(super) fn server_jar(path: &Path, loader: LoaderType) -> Option<JarMetadata> {
    let file = std::fs::File::open(path).ok()?;
    let mut archive = ZipArchive::new(std::io::BufReader::new(file)).ok()?;
    parse_archive(&mut archive, loader, 0, Side::Server)
}

fn parse_archive<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    loader: LoaderType,
    depth: usize,
    side: Side,
) -> Option<JarMetadata> {
    match loader {
        LoaderType::Fabric => fabric(archive, loader, depth, side),
        LoaderType::Quilt => {
            quilt(archive, depth, side).or_else(|| fabric(archive, loader, depth, side))
        }
        LoaderType::Forge => forge(archive, "META-INF/mods.toml", loader, depth, side),
        LoaderType::NeoForge => forge(archive, "META-INF/neoforge.mods.toml", loader, depth, side)
            .or_else(|| forge(archive, "META-INF/mods.toml", loader, depth, side)),
        LoaderType::Vanilla => None,
    }
}

fn fabric<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    loader: LoaderType,
    depth: usize,
    side: Side,
) -> Option<JarMetadata> {
    let json = read_json(archive, "fabric.mod.json")?;
    // Schema 0 predates Fabric Loader 0.4 and has another shape; ignore metadata for the opposite side.
    if json.get("schemaVersion").and_then(Value::as_u64) != Some(1)
        || json.get("environment").and_then(Value::as_str) == Some(side.excluded())
    {
        return None;
    }
    let mut metadata = JarMetadata {
        mods: vec![ModInfo {
            id: json.get("id")?.as_str()?.to_owned(),
            name: text(&json, "name"),
            version: text(&json, "version"),
        }],
        ..JarMetadata::default()
    };
    metadata.bundled = strings(json.get("provides"))
        .map(|id| ModInfo {
            id: id.to_owned(),
            name: None,
            version: None,
        })
        .collect();
    for (key, relation) in [("depends", Relation::Depends), ("breaks", Relation::Breaks)] {
        for (id, value) in json
            .get(key)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
        {
            if let Some(constraint) = fabric_constraint(value) {
                metadata.requirements.push(Requirement {
                    id: id.clone(),
                    relation,
                    constraint,
                });
            }
        }
    }
    let nested = json
        .get("jars")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|jar| jar.get("file")?.as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    add_nested(archive, &nested, loader, depth, side, &mut metadata);
    Some(metadata)
}

/// A string is one predicate, a list accepts any of its predicates.
fn fabric_constraint(value: &Value) -> Option<Constraint> {
    match value {
        Value::String(predicate) => Some(Constraint::Semantic(predicate.clone())),
        Value::Array(items) if !items.is_empty() => items
            .iter()
            .map(|item| Some(Constraint::Semantic(item.as_str()?.to_owned())))
            .collect::<Option<Vec<_>>>()
            .map(Constraint::AnyOf),
        _ => None,
    }
}

fn quilt<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    depth: usize,
    side: Side,
) -> Option<JarMetadata> {
    let json = read_json(archive, "quilt.mod.json")?;
    if json
        .pointer("/minecraft/environment")
        .and_then(Value::as_str)
        == Some(if side == Side::Client {
            "dedicated_server"
        } else {
            "client"
        })
    {
        return None;
    }
    let loader = json.get("quilt_loader")?;
    let mut metadata = JarMetadata {
        mods: vec![ModInfo {
            id: loader.get("id")?.as_str()?.to_owned(),
            name: loader
                .pointer("/metadata/name")
                .and_then(Value::as_str)
                .map(str::to_owned),
            version: text(loader, "version"),
        }],
        ..JarMetadata::default()
    };
    // Versions claimed through `provides` are not trusted: they decide nothing on their own.
    metadata.bundled = loader
        .get("provides")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().or_else(|| item.get("id")?.as_str()))
        .map(|id| ModInfo {
            id: quilt_id(id).to_owned(),
            name: None,
            version: None,
        })
        .collect();
    for (key, relation) in [("depends", Relation::Depends), ("breaks", Relation::Breaks)] {
        for entry in loader
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(requirement) = quilt_requirement(entry, relation) {
                metadata.requirements.push(requirement);
            }
        }
    }
    let nested = strings(loader.get("jars"))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    add_nested(
        archive,
        &nested,
        LoaderType::Quilt,
        depth,
        side,
        &mut metadata,
    );
    Some(metadata)
}

/// A bare id, or an object with `versions`; optional, conditional (`unless`) and any-of
/// groups are skipped because they depend on more than this one file.
fn quilt_requirement(entry: &Value, relation: Relation) -> Option<Requirement> {
    let (id, constraint) = match entry {
        Value::String(id) => (id.as_str(), Constraint::Any),
        Value::Object(object) => {
            if object.get("optional").and_then(Value::as_bool) == Some(true)
                || object.contains_key("unless")
            {
                return None;
            }
            (
                object.get("id")?.as_str()?,
                quilt_constraint(object.get("versions"))?,
            )
        }
        _ => return None,
    };
    Some(Requirement {
        id: quilt_id(id).to_owned(),
        relation,
        constraint,
    })
}

fn quilt_constraint(value: Option<&Value>) -> Option<Constraint> {
    let group = |items: &Value| {
        let items = items
            .as_array()?
            .iter()
            .map(|item| quilt_constraint(Some(item)))
            .collect::<Option<Vec<_>>>()?;
        (!items.is_empty()).then_some(items)
    };
    match value {
        None => Some(Constraint::Any),
        Some(Value::String(predicate)) => Some(Constraint::Semantic(predicate.clone())),
        Some(items @ Value::Array(_)) => group(items).map(Constraint::AnyOf),
        Some(Value::Object(object)) => match (object.get("any"), object.get("all")) {
            (Some(items), None) => group(items).map(Constraint::AnyOf),
            (None, Some(items)) => group(items).map(Constraint::AllOf),
            _ => None,
        },
        _ => None,
    }
}

/// Quilt allows `maven.group:mod_id`; the loader matches on the mod id.
fn quilt_id(id: &str) -> &str {
    id.rsplit_once(':').map_or(id, |(_, id)| id)
}

fn forge<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    entry: &str,
    loader: LoaderType,
    depth: usize,
    side: Side,
) -> Option<JarMetadata> {
    let bytes = read_entry(archive, entry, MAX_METADATA_BYTES)?;
    let table = String::from_utf8(bytes)
        .ok()?
        .trim_start_matches('\u{feff}')
        .parse::<toml::Table>()
        .ok()?;
    // NeoForge's own file makes `type = "required"` the default; Forge needs `mandatory`.
    let required_by_default = entry.ends_with("neoforge.mods.toml");
    let mut jar_version = None;
    let mut metadata = JarMetadata::default();
    for item in table.get("mods")?.as_array()? {
        let Some(id) = item.get("modId").and_then(toml::Value::as_str) else {
            continue;
        };
        let version = match item.get("version").and_then(toml::Value::as_str) {
            Some("${file.jarVersion}") => jar_version
                .get_or_insert_with(|| manifest_version(archive))
                .clone(),
            Some(version) if !version.contains("${") => Some(version.to_owned()),
            _ => None,
        };
        metadata.mods.push(ModInfo {
            id: id.to_owned(),
            name: item
                .get("displayName")
                .and_then(toml::Value::as_str)
                .map(str::to_owned),
            version,
        });
    }
    if metadata.mods.is_empty() {
        return None;
    }
    for item in &metadata.mods {
        let dependencies = table
            .get("dependencies")
            .and_then(|dependencies| dependencies.get(&item.id))
            .and_then(toml::Value::as_array);
        for dependency in dependencies.into_iter().flatten() {
            if let Some(requirement) = forge_requirement(dependency, required_by_default, side) {
                metadata.requirements.push(requirement);
            }
        }
    }
    // The Java language provider of Forge has Forge's version; NeoForge's is FML's own.
    if let (Some(language @ ("javafml" | "lowcodefml")), Some(range)) = (
        table.get("modLoader").and_then(toml::Value::as_str),
        table.get("loaderVersion").and_then(toml::Value::as_str),
    ) {
        metadata.requirements.push(Requirement {
            id: language.to_owned(),
            relation: Relation::Depends,
            constraint: Constraint::Maven(range.to_owned()),
        });
    }
    let nested = archive
        .file_names()
        .filter(|name| name.starts_with("META-INF/jarjar/") && is_jar(name))
        .map(str::to_owned)
        .collect::<Vec<_>>();
    add_nested(archive, &nested, loader, depth, side, &mut metadata);
    Some(metadata)
}

fn forge_requirement(
    dependency: &toml::Value,
    required_by_default: bool,
    side: Side,
) -> Option<Requirement> {
    // Ignore dependencies that only load on the other physical side.
    if dependency
        .get("side")
        .and_then(toml::Value::as_str)
        .is_some_and(|value| value.eq_ignore_ascii_case(side.excluded()))
    {
        return None;
    }
    let kind = dependency
        .get("type")
        .and_then(toml::Value::as_str)
        .map(str::to_ascii_lowercase);
    let mandatory = dependency.get("mandatory").and_then(toml::Value::as_bool);
    let relation = match (kind.as_deref(), mandatory) {
        (Some("required"), _) | (None, Some(true)) => Relation::Depends,
        (Some("incompatible"), _) => Relation::Breaks,
        (None, None) if required_by_default => Relation::Depends,
        _ => return None,
    };
    let constraint = match dependency.get("versionRange").and_then(toml::Value::as_str) {
        None => Constraint::Any,
        Some(range) => Constraint::Maven(range.to_owned()),
    };
    Some(Requirement {
        id: dependency.get("modId")?.as_str()?.to_owned(),
        relation,
        constraint,
    })
}

/// Mods inside nested JARs count as present, with the versions they declare.
fn add_nested<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    paths: &[String],
    loader: LoaderType,
    depth: usize,
    side: Side,
    metadata: &mut JarMetadata,
) {
    if depth >= MAX_NESTING {
        return;
    }
    for path in paths {
        let Some(bytes) = read_entry(archive, path, MAX_NESTED_JAR_BYTES) else {
            continue;
        };
        let Ok(mut inner) = ZipArchive::new(Cursor::new(bytes)) else {
            continue;
        };
        if let Some(nested) = parse_archive(&mut inner, loader, depth + 1, side) {
            metadata.bundled.extend(nested.mods);
            metadata.bundled.extend(nested.bundled);
        }
    }
}

pub(super) fn read_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> Option<Vec<u8>> {
    let entry = archive.by_name(name).ok()?;
    if entry.size() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    entry.take(limit).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub(super) fn read_json<R: Read + Seek>(archive: &mut ZipArchive<R>, name: &str) -> Option<Value> {
    let bytes = read_entry(archive, name, MAX_METADATA_BYTES)?;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    serde_json::from_slice(bytes).ok().or_else(|| {
        // Raw line breaks inside strings are common, and the loaders accept them.
        let relaxed = bytes
            .iter()
            .map(|byte| if *byte < 0x20 { b' ' } else { *byte })
            .collect::<Vec<_>>();
        serde_json::from_slice(&relaxed).ok()
    })
}

fn manifest_version<R: Read + Seek>(archive: &mut ZipArchive<R>) -> Option<String> {
    let manifest = String::from_utf8(read_entry(
        archive,
        "META-INF/MANIFEST.MF",
        MAX_METADATA_BYTES,
    )?)
    .ok()?;
    manifest
        .lines()
        .take_while(|line| !line.trim().is_empty())
        .find_map(|line| line.strip_prefix("Implementation-Version:"))
        .map(|version| version.trim().to_owned())
        .filter(|version| !version.is_empty())
}

fn is_jar(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.contains("${"))
        .map(str::to_owned)
}

fn strings(value: Option<&Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// Metadata of the JARs in instance folders, read again only when a file changes.
#[derive(Debug, Clone, Default)]
pub(super) struct JarMetadataCache(Arc<Mutex<HashMap<(PathBuf, LoaderType), CachedJar>>>);

#[derive(Debug)]
struct CachedJar {
    stamp: (u64, Option<SystemTime>),
    metadata: Option<Arc<JarMetadata>>,
}

impl JarMetadataCache {
    fn get(&self, path: &Path, loader: LoaderType) -> Option<Arc<JarMetadata>> {
        let stamp = std::fs::metadata(path)
            .map(|metadata| (metadata.len(), metadata.modified().ok()))
            .ok()?;
        let key = (path.to_path_buf(), loader);
        if let Some(cached) = self.entries().get(&key)
            && cached.stamp == stamp
        {
            return cached.metadata.clone();
        }
        let metadata = read_jar(path, loader).map(Arc::new);
        self.entries().insert(
            key,
            CachedJar {
                stamp,
                metadata: metadata.clone(),
            },
        );
        metadata
    }

    fn entries(&self) -> std::sync::MutexGuard<'_, HashMap<(PathBuf, LoaderType), CachedJar>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A JAR in the instance's mods folder, tracked by the manifest or put there by hand.
#[derive(Debug, Clone)]
pub(super) struct InstalledJar {
    /// The name the manifest knows it by, without the `.disabled` suffix.
    pub filename: String,
    pub enabled: bool,
    pub metadata: Arc<JarMetadata>,
}

/// Every mod JAR in `directory`, switched off ones included; files without metadata are left out.
pub(super) fn scan_mods(
    directory: &Path,
    loader: LoaderType,
    cache: &JarMetadataCache,
) -> std::io::Result<Vec<InstalledJar>> {
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut jars = Vec::new();
    // An entry that cannot be read is skipped like a file without metadata.
    for entry in entries.filter_map(std::result::Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        let lowercase = name.to_ascii_lowercase();
        let (filename, enabled) = if is_jar(&name) {
            (name, true)
        } else if lowercase.ends_with(&format!(".jar{DISABLED_SUFFIX}")) {
            (name[..name.len() - DISABLED_SUFFIX.len()].to_owned(), false)
        } else {
            continue;
        };
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) {
            continue;
        }
        if let Some(metadata) = cache.get(&entry.path(), loader) {
            jars.push(InstalledJar {
                filename,
                enabled,
                metadata,
            });
        }
    }
    Ok(jars)
}

/// A downloaded file about to join the instance.
#[derive(Debug, Clone, Copy)]
pub(super) struct NewJar<'a> {
    /// Identifies the file for trying an older one instead.
    pub file_key: &'a str,
    pub name: &'a str,
    pub metadata: &'a JarMetadata,
}

/// Why the loader would refuse a new file, and which file to replace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unfit {
    pub file_key: String,
    pub reason: String,
    /// The new dependency `file_key` refuses for being newer than anything it names; an older
    /// build of that dependency may fit, where older builds of `file_key` want older ones still.
    pub too_new: Option<String>,
}

/// One copy of a mod id the instance would have.
#[derive(Debug, Clone)]
struct Presence {
    /// For messages: «Sodium», or Fabric Loader for the loader itself.
    label: String,
    version: Option<String>,
    /// Extra context for the version, such as the Quilt release that stands in for Fabric.
    via: Option<String>,
    /// The new file that brings it; `None` for the game, the loader and installed files.
    new: Option<String>,
    /// Inside another JAR or claimed through `provides`: the loader may pick another copy.
    bundled: bool,
    /// An older version FML also accepts for the game or itself; it only helps a dependency.
    stand_in: bool,
}

/// Checks new files against the game, the loader and the enabled mods, as the loader would.
/// A dependency that is missing altogether is not refused: nested JARs and built-in mods the
/// loader adds may still provide it, and the loader names missing mods clearly by itself.
pub(super) fn check(
    loader: &LoaderSpec,
    minecraft_version: &str,
    new: &[NewJar<'_>],
    installed: &[InstalledJar],
) -> Result<(), Unfit> {
    let mut present: HashMap<String, Vec<Presence>> = HashMap::new();
    for (id, presence) in builtins(loader, minecraft_version) {
        present.entry(id.to_owned()).or_default().push(presence);
    }
    let enabled = installed.iter().filter(|jar| jar.enabled);
    for jar in enabled.clone() {
        add_presences(&mut present, &jar.metadata, None);
    }
    for jar in new {
        add_presences(&mut present, jar.metadata, Some(jar.file_key));
    }
    for jar in new {
        for requirement in &jar.metadata.requirements {
            if jar
                .metadata
                .mods
                .iter()
                .any(|item| item.id == requirement.id)
            {
                continue;
            }
            let presences = present.get(&requirement.id);
            if let Some(reason) = verdict(jar.name, requirement, presences) {
                return Err(Unfit {
                    file_key: jar.file_key.to_owned(),
                    reason,
                    too_new: too_new(requirement, presences),
                });
            }
        }
    }
    // Installed mods are checked only against mods the new files add; older problems are not
    // this installation's to solve.
    for jar in enabled {
        for requirement in &jar.metadata.requirements {
            if jar
                .metadata
                .mods
                .iter()
                .any(|item| item.id == requirement.id)
            {
                continue;
            }
            let presences = present.get(&requirement.id);
            let Some(blamed) = presences
                .into_iter()
                .flatten()
                .filter(|presence| !presence.bundled)
                .find_map(|presence| presence.new.clone())
            else {
                continue;
            };
            let name = jar.metadata.name().unwrap_or(&jar.filename);
            if let Some(reason) = verdict(name, requirement, presences) {
                return Err(Unfit {
                    file_key: blamed,
                    reason,
                    too_new: None,
                });
            }
        }
    }
    Ok(())
}

fn add_presences(
    present: &mut HashMap<String, Vec<Presence>>,
    metadata: &JarMetadata,
    new: Option<&str>,
) {
    let copies = metadata
        .mods
        .iter()
        .map(|item| (item, false))
        .chain(metadata.bundled.iter().map(|item| (item, true)));
    for (item, bundled) in copies {
        present.entry(item.id.clone()).or_default().push(Presence {
            label: format!("«{}»", item.name.as_deref().unwrap_or(&item.id)),
            version: item.version.clone(),
            via: None,
            new: new.map(str::to_owned),
            bundled,
            stand_in: false,
        });
    }
}

/// The game and the loader as the mods see them; `None` versions are never judged.
pub(super) fn builtin_ids(
    loader: &LoaderSpec,
    minecraft_version: &str,
) -> std::collections::HashSet<&'static str> {
    builtins(loader, minecraft_version)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

fn builtins(loader: &LoaderSpec, minecraft_version: &str) -> Vec<(&'static str, Presence)> {
    let presence = |label: &str, version: Option<&str>| Presence {
        label: label.to_owned(),
        version: version.map(str::to_owned),
        via: None,
        new: None,
        bundled: false,
        stand_in: false,
    };
    let loader_version = loader.version.as_deref();
    // Loaders rewrite snapshot names into their own version forms, so only releases are judged.
    let release = minecraft_version
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()));
    let mut builtins = vec![
        (
            "minecraft",
            presence("Minecraft", release.then_some(minecraft_version)),
        ),
        ("java", presence("Java", None)),
        ("mixinextras", presence("MixinExtras", None)),
    ];
    match loader.loader_type {
        LoaderType::Fabric => {
            builtins.push(("fabricloader", presence("Fabric Loader", loader_version)));
        }
        LoaderType::Quilt => {
            builtins.push(("quilt_loader", presence("Quilt Loader", loader_version)));
            let fabric = loader_version.and_then(|quilt| {
                QUILT_FABRIC_LOADER
                    .iter()
                    .find(|(release, _)| *release == quilt)
                    .map(|(_, fabric)| *fabric)
            });
            builtins.push((
                "fabricloader",
                Presence {
                    via: loader_version.map(|quilt| format!("Quilt Loader {quilt}")),
                    ..presence("Fabric Loader", fabric)
                },
            ));
        }
        LoaderType::Forge => {
            for id in ["forge", "javafml", "lowcodefml"] {
                builtins.push((id, presence("Forge", loader_version)));
            }
        }
        LoaderType::NeoForge => {
            builtins.push(("neoforge", presence("NeoForge", loader_version)));
            // NeoForge for 1.20.1 is the Forge fork and still answers to `forge`.
            if loader_version.is_some_and(|version| version.starts_with("47.")) {
                builtins.push(("forge", presence("NeoForge", loader_version)));
            }
            for id in ["javafml", "lowcodefml", "fml"] {
                builtins.push((id, presence("FML", None)));
            }
        }
        LoaderType::Vanilla => {}
    }
    // After the real versions, which messages name. A loader build older than its stand-in
    // predates that table entry.
    for (_, _, id, version) in FML_STAND_INS.iter().filter(|(kind, release, _, _)| {
        *kind == loader.loader_type && *release == minecraft_version
    }) {
        let at_least = Constraint::Maven(format!("[{version},)"));
        if let Some(real) = builtins
            .iter()
            .find(|(known, _)| known == id)
            .map(|(_, presence)| presence.clone())
            .filter(|real| at_least.allows(real.version.as_deref()) == Some(true))
        {
            builtins.push((
                *id,
                Presence {
                    version: Some((*version).to_owned()),
                    stand_in: true,
                    ..real
                },
            ));
        }
    }
    builtins
}

fn verdict(
    name: &str,
    requirement: &Requirement,
    presences: Option<&Vec<Presence>>,
) -> Option<String> {
    let presences = presences.filter(|presences| !presences.is_empty());
    let Some(presences) = presences else {
        if requirement.relation == Relation::Depends {
            tracing::debug!(%name, dependency = %requirement.id, "required mod is not in the instance");
        }
        return None;
    };
    // Copies inside other JARs may lose to one the loader picks; judge only with a top-level one.
    let decisive = presences.iter().find(|presence| !presence.bundled)?;
    // FML counts its stand-in versions for dependencies only; a break with them would refuse
    // more than the real version does.
    let results = presences
        .iter()
        .filter(|presence| requirement.relation == Relation::Depends || !presence.stand_in)
        .map(|presence| requirement.constraint.allows(presence.version.as_deref()))
        .collect::<Vec<_>>();
    let found = || {
        let version = decisive.version.as_deref().unwrap_or("другая версия");
        let version = match &decisive.via {
            Some(via) => format!("{version} ({via})"),
            None => version.to_owned(),
        };
        // A planned file is not in the instance yet.
        if decisive.new.is_some() {
            format!("а ставится {version}")
        } else {
            format!("в сборке {version}")
        }
    };
    let wanted = requirement.constraint.describe();
    match requirement.relation {
        Relation::Depends if results.iter().all(|result| *result == Some(false)) => Some(format!(
            "Для «{name}» нужен {} {wanted}, {}.",
            decisive.label,
            found()
        )),
        Relation::Breaks if results.iter().all(|result| *result == Some(true)) => {
            Some(if wanted.is_empty() {
                format!("«{name}» несовместим с {}.", decisive.label)
            } else {
                format!(
                    "«{name}» несовместим с {} {wanted}, {}.",
                    decisive.label,
                    found()
                )
            })
        }
        _ => None,
    }
}

/// The planned file behind a refused dependency when it is newer than anything the requirement
/// names, as with a mod pinned to older builds of a library.
fn too_new(requirement: &Requirement, presences: Option<&Vec<Presence>>) -> Option<String> {
    let decisive = presences?.iter().find(|presence| !presence.bundled)?;
    let exceeded = requirement.relation == Relation::Depends
        && decisive
            .version
            .as_deref()
            .is_some_and(|version| requirement.constraint.exceeded_by(version));
    if exceeded { decisive.new.clone() } else { None }
}

#[cfg(test)]
#[path = "mod_metadata_tests.rs"]
mod tests;
