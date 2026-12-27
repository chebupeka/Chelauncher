use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::Duration,
};

use async_trait::async_trait;
use chelauncher_core::{
    ArchiveExtractor, DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm,
    JavaRequirement, JavaRuntime, JavaRuntimeManager,
};
use chelauncher_domain::{
    DomainError, Result,
    instance::{LoaderSpec, LoaderType},
    settings::JvmProfile,
};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use serde::Deserialize;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

use crate::fabric::version_numbers;

/// Java 8u321 changed a JDK-internal constructor that modlauncher 8.0.x calls directly.
const FIRST_BREAKING_JAVA8_UPDATE: u16 = 321;
const LEGACY_JAVA8_DIRECTORY: &str = "java8-legacy";

#[derive(Debug, Clone)]
pub struct SystemJavaRuntimeManager {
    managed_root: PathBuf,
    probes: Arc<std::sync::Mutex<BTreeMap<PathBuf, CachedProbe>>>,
}

#[derive(Debug, Clone)]
struct CachedProbe {
    files: Vec<(u64, std::time::SystemTime)>,
    requested: JvmProfile,
    java: InspectedJava,
}

fn runtime_stamps(executable: &Path) -> Option<Vec<(u64, std::time::SystemTime)>> {
    let home = executable.parent()?.parent()?;
    let mut files = vec![
        executable.to_owned(),
        console_java_path(executable),
        home.join("release"),
    ];
    #[cfg(windows)]
    files.push(home.join("bin/server/jvm.dll"));
    let modules = home.join("lib/modules");
    if modules.exists() {
        files.push(modules);
    }
    files
        .iter()
        .map(|file| {
            let metadata = std::fs::metadata(file).ok()?;
            Some((metadata.len(), metadata.modified().ok()?))
        })
        .collect()
}

pub(crate) fn external_vm_options() -> bool {
    ["JAVA_TOOL_OPTIONS", "JDK_JAVA_OPTIONS", "_JAVA_OPTIONS"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
}

impl SystemJavaRuntimeManager {
    pub fn new(managed_root: PathBuf) -> Self {
        Self {
            managed_root,
            probes: Arc::default(),
        }
    }

    async fn probe(
        &self,
        executable: PathBuf,
        managed: bool,
        requested: Option<JvmProfile>,
        cancellation: &CancellationToken,
    ) -> Result<InspectedJava> {
        if cancellation.is_cancelled() {
            return Err(DomainError::Conflict("Java detection cancelled".into()));
        }
        let Some(profile) = requested.filter(|_| managed && !external_vm_options()) else {
            return Self::inspect(executable, managed, JvmProfile::Default, cancellation).await;
        };
        let files = runtime_stamps(&executable);
        if let Some(ref files) = files
            && let Some(cached) = self
                .probes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&executable)
            && cached.requested == profile
            && cached.files == *files
        {
            return Ok(cached.java.clone());
        }
        // Test the generated options as part of the ordinary version check.
        // Failure must not force a runtime download or break a working Java.
        let mut tested = profile;
        let java = loop {
            match Self::inspect(executable.clone(), true, tested, cancellation).await {
                Err(_) if tested != JvmProfile::Default && !cancellation.is_cancelled() => {
                    tested = if tested == JvmProfile::Compact25 {
                        JvmProfile::Generational25
                    } else {
                        JvmProfile::Default
                    };
                }
                other => break other?,
            }
        };
        if let Some(files) = files {
            self.probes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(
                    executable,
                    CachedProbe {
                        files,
                        requested: profile,
                        java: java.clone(),
                    },
                );
        }
        Ok(java)
    }

    async fn inspect(
        executable: PathBuf,
        managed: bool,
        profile: JvmProfile,
        cancellation: &CancellationToken,
    ) -> Result<InspectedJava> {
        let probe = console_java_path(&executable);
        let mut command = Command::new(&probe);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let output = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("Java detection cancelled".into())),
            output = command
                .kill_on_drop(true)
                .args(profile.arguments())
                .arg("-XshowSettings:properties")
                .arg("-version")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output() => output.map_err(|error| DomainError::Io(format!("failed to inspect Java at {}: {error}", probe.display())))?,
        };
        if !output.status.success() {
            return Err(DomainError::Incompatible(format!(
                "Java at {} failed its version check",
                executable.display()
            )));
        }
        let text = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        let major_version = parse_java_major(&text).ok_or_else(|| {
            DomainError::Incompatible(format!(
                "Java at {} did not report java.version",
                executable.display()
            ))
        })?;
        Ok(InspectedJava {
            runtime: JavaRuntime {
                executable,
                major_version,
                managed,
                tested_profile: profile,
            },
            bits: parse_java_bits(&text),
            java8_update: parse_java8_update(&text),
        })
    }

    fn managed_candidates(&self, need: JavaNeed) -> Vec<PathBuf> {
        need.managed_directories()
            .into_iter()
            .map(|directory| self.managed_root.join(directory))
            .flat_map(|root| {
                [
                    root.join("bin/javaw.exe"),
                    root.join("bin/java.exe"),
                    root.join("bin/java"),
                ]
            })
            .filter(|path| path.is_file())
            .collect()
    }
}

#[async_trait]
impl JavaRuntimeManager for SystemJavaRuntimeManager {
    async fn resolve(
        &self,
        requirement: JavaRequirement<'_>,
        custom_executable: Option<&str>,
        cancellation: CancellationToken,
    ) -> Result<JavaRuntime> {
        let need = JavaNeed::of(requirement);
        let candidates = if let Some(custom) = custom_executable {
            vec![(PathBuf::from(custom), false)]
        } else {
            let mut candidates: Vec<_> = self
                .managed_candidates(need)
                .into_iter()
                .map(|path| (path, true))
                .collect();
            if let Some(java_home) = std::env::var_os("JAVA_HOME") {
                let home = PathBuf::from(java_home);
                for name in ["javaw.exe", "java.exe", "java"] {
                    let candidate = home.join("bin").join(name);
                    if candidate.is_file() {
                        candidates.push((candidate, false));
                    }
                }
            }
            candidates.push((PathBuf::from("java"), false));
            candidates
        };
        select_runtime(need, candidates, |candidate, managed| {
            self.probe(candidate, managed, requirement.probe_profile, &cancellation)
        })
        .await
    }
}

/// Inspects `candidates` in order and returns the first runtime `need` accepts. A stand-in,
/// such as a managed Java 17 for a game made for Java 16, is taken only when none of the
/// remaining candidates is the exact line: a player's own Java 16 must not lose to it.
async fn select_runtime<Inspect, Inspection>(
    need: JavaNeed,
    candidates: Vec<(PathBuf, bool)>,
    mut inspect: Inspect,
) -> Result<JavaRuntime>
where
    Inspect: FnMut(PathBuf, bool) -> Inspection,
    Inspection: std::future::Future<Output = Result<InspectedJava>>,
{
    let mut stand_in = None;
    let mut inspected = Vec::new();
    for (candidate, managed) in candidates {
        match inspect(candidate.clone(), managed).await {
            Ok(java) => match need.mismatch(&java) {
                None if need.is_exact(&java) => return Ok(java.runtime),
                None => {
                    stand_in.get_or_insert(java.runtime);
                }
                Some(reason) => inspected.push(format!("{} {reason}", candidate.display())),
            },
            Err(error) => inspected.push(format!("{}: {error}", candidate.display())),
        }
    }
    stand_in.ok_or_else(|| {
        DomainError::Incompatible(format!(
            "{need} was not found; checked: {}",
            inspected.join("; ")
        ))
    })
}

#[derive(Clone)]
pub struct TemurinJavaRuntimeManager {
    system: SystemJavaRuntimeManager,
    managed_root: PathBuf,
    downloads: Arc<dyn DownloadManager>,
    extractor: Arc<dyn ArchiveExtractor>,
    client: SharedClient,
    install_lock: Arc<tokio::sync::Mutex<()>>,
}

impl std::fmt::Debug for TemurinJavaRuntimeManager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("TemurinJavaRuntimeManager")
            .field("managed_root", &self.managed_root)
            .finish_non_exhaustive()
    }
}

impl TemurinJavaRuntimeManager {
    pub fn new(
        managed_root: PathBuf,
        downloads: Arc<dyn DownloadManager>,
        extractor: Arc<dyn ArchiveExtractor>,
    ) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            system: SystemJavaRuntimeManager::new(managed_root.clone()),
            managed_root,
            downloads,
            extractor,
            client,
            install_lock: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    async fn release(&self, major: u16, cancellation: &CancellationToken) -> Result<JavaRelease> {
        let (operating_system, architecture) = temurin_platform()?;
        let url = Url::parse(&format!(
            "https://api.adoptium.net/v3/assets/latest/{major}/hotspot"
        ))
        .map_err(|error| DomainError::Internal(error.to_string()))?;
        let request = self.client.current().get(url).query(&[
            ("architecture", architecture),
            ("image_type", "jre"),
            ("os", operating_system),
            ("vendor", "eclipse"),
            ("release_type", "ga"),
        ]);
        let response =
            send_with_retry(request, cancellation)
                .await
                .map_err(|error| match error {
                    SendError::Cancelled => DomainError::Conflict("Java download cancelled".into()),
                    SendError::Failed(error) => {
                        DomainError::ExternalServiceUnavailable(error.to_string())
                    }
                })?;
        let bytes = response
            .error_for_status()
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?
            .bytes()
            .await
            .map_err(|error| DomainError::ExternalServiceUnavailable(error.to_string()))?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err(DomainError::IntegrityFailure {
                artifact: "Adoptium release metadata".into(),
                reason: "response exceeds the safety limit".into(),
            });
        }
        let releases: Vec<AdoptiumAsset> =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: "Adoptium release metadata".into(),
                reason: error.to_string(),
            })?;
        let asset = releases
            .into_iter()
            .next()
            .ok_or_else(|| DomainError::NotFound {
                entity: "Temurin Java runtime",
                id: format!("Java {major} {operating_system}/{architecture}"),
            })?;
        asset.into_release(major, operating_system, architecture)
    }

    async fn install(
        &self,
        need: JavaNeed,
        profile: Option<JvmProfile>,
        cancellation: CancellationToken,
    ) -> Result<JavaRuntime> {
        tokio::fs::create_dir_all(&self.managed_root)
            .await
            .map_err(io_error)?;
        let release = match need {
            JavaNeed::Major(major) => self.release(served_major(major), &cancellation).await?,
            JavaNeed::LegacyJava8 => legacy_java8_release()?,
            JavaNeed::ExactJava16 => java16_release()?,
        };
        let transaction = self.managed_root.join(format!(
            ".install-{}-{}",
            need.install_directory(),
            Uuid::new_v4()
        ));
        let archive = transaction.join(&release.filename);
        let extracted = transaction.join("extracted");
        tokio::fs::create_dir_all(&extracted)
            .await
            .map_err(io_error)?;
        let result = self
            .install_transaction(&release, &archive, &extracted, need, cancellation.clone())
            .await;
        let _ = tokio::fs::remove_dir_all(&transaction).await;
        let executable = result?;
        let installed = self
            .system
            .probe(executable, true, profile, &cancellation)
            .await?;
        if let Some(reason) = need.mismatch(&installed) {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("Temurin {need}"),
                reason: format!("installed runtime {reason}"),
            });
        }
        Ok(installed.runtime)
    }

    async fn install_transaction(
        &self,
        release: &JavaRelease,
        archive: &Path,
        extracted: &Path,
        need: JavaNeed,
        cancellation: CancellationToken,
    ) -> Result<PathBuf> {
        self.downloads
            .download(
                &DownloadRequest {
                    url: release.url.clone(),
                    destination: archive.to_path_buf(),
                    expected_size: Some(release.size),
                    expected_hash: Some(ExpectedHash {
                        algorithm: HashAlgorithm::Sha256,
                        value: release.sha256.clone(),
                    }),
                    headers: BTreeMap::new(),
                    sensitive_header_names: Vec::new(),
                },
                cancellation.clone(),
            )
            .await?;
        self.extractor
            .extract_zip(archive, extracted, &[], cancellation.clone())
            .await?;
        let runtime_root = locate_runtime_root(extracted).await?;
        let staged_executable = runtime_executable(&runtime_root).await.ok_or_else(|| {
            DomainError::IntegrityFailure {
                artifact: release.release_name.clone(),
                reason: "runtime archive has no Java executable".into(),
            }
        })?;
        let staged = SystemJavaRuntimeManager::inspect(
            staged_executable,
            true,
            JvmProfile::Default,
            &cancellation,
        )
        .await?;
        if let Some(reason) = need.mismatch(&staged) {
            return Err(DomainError::IntegrityFailure {
                artifact: release.release_name.clone(),
                reason: format!("archived runtime {reason}"),
            });
        }
        let destination = self.managed_root.join(need.install_directory());
        replace_runtime(&runtime_root, &destination).await?;
        runtime_executable(&destination)
            .await
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: release.release_name.clone(),
                reason: "runtime archive has no Java executable".into(),
            })
    }
}

#[async_trait]
impl JavaRuntimeManager for TemurinJavaRuntimeManager {
    async fn resolve(
        &self,
        requirement: JavaRequirement<'_>,
        custom_executable: Option<&str>,
        cancellation: CancellationToken,
    ) -> Result<JavaRuntime> {
        match self
            .system
            .resolve(requirement, custom_executable, cancellation.clone())
            .await
        {
            Ok(runtime) => Ok(runtime),
            Err(error) if custom_executable.is_some() => Err(error),
            Err(DomainError::Incompatible(_)) => {
                let _guard = self.install_lock.lock().await;
                if let Ok(runtime) = self
                    .system
                    .resolve(requirement, None, cancellation.clone())
                    .await
                {
                    return Ok(runtime);
                }
                self.install(
                    JavaNeed::of(requirement),
                    requirement.probe_profile,
                    cancellation,
                )
                .await
            }
            Err(error) => Err(error),
        }
    }
}

/// A runtime together with the details that decide whether a game can run on it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InspectedJava {
    runtime: JavaRuntime,
    /// `sun.arch.data.model`; a 32-bit JVM cannot reserve the 2+ GB heap the launcher asks for.
    bits: Option<u8>,
    /// `1.8.0_312` → 312.
    java8_update: Option<u16>,
}

/// The Java a particular game can run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JavaNeed {
    /// This major line, see [`satisfies_java_major`].
    Major(u16),
    /// Java 8 before 8u321, see [`forge_breaks_on_new_java8`].
    LegacyJava8,
    /// Java 16 and not the 17 that usually stands in for it, see [`forge_breaks_on_java17`].
    ExactJava16,
}

impl JavaNeed {
    fn of(requirement: JavaRequirement<'_>) -> Self {
        if requirement.major == 8
            && forge_breaks_on_new_java8(requirement.minecraft_version, requirement.loader)
        {
            Self::LegacyJava8
        } else if requirement.major == 16
            && forge_breaks_on_java17(requirement.minecraft_version, requirement.loader)
        {
            Self::ExactJava16
        } else {
            Self::Major(requirement.major)
        }
    }

    /// Managed folders that may already hold a fitting runtime, best first.
    fn managed_directories(self) -> Vec<String> {
        match self {
            Self::Major(required) => {
                let mut directories = vec![format!("java{required}"), required.to_string()];
                let served = served_major(required);
                if served != required {
                    directories.extend([format!("java{served}"), served.to_string()]);
                }
                directories
            }
            // Kept apart from `java8` so other Java 8 games still get the newest update.
            Self::LegacyJava8 => vec![LEGACY_JAVA8_DIRECTORY.into()],
            Self::ExactJava16 => vec!["java16".into(), "16".into()],
        }
    }

    fn install_directory(self) -> String {
        match self {
            Self::Major(required) => format!("java{}", served_major(required)),
            Self::LegacyJava8 => LEGACY_JAVA8_DIRECTORY.into(),
            Self::ExactJava16 => "java16".into(),
        }
    }

    /// Whether a fitting `java` is the line the game was made for rather than a stand-in.
    fn is_exact(self, java: &InspectedJava) -> bool {
        match self {
            Self::Major(required) => java.runtime.major_version == required,
            Self::LegacyJava8 | Self::ExactJava16 => true,
        }
    }

    /// Why `java` cannot run the game, or `None` when it can.
    fn mismatch(self, java: &InspectedJava) -> Option<String> {
        let major = java.runtime.major_version;
        // A 64-bit launcher can always fall back to the 64-bit Temurin instead.
        if cfg!(target_pointer_width = "64") && java.bits == Some(32) {
            return Some(format!("is 32-bit Java {major}"));
        }
        match self {
            Self::Major(required) if satisfies_java_major(required, major) => None,
            Self::LegacyJava8 if major == 8 => match java.java8_update {
                Some(update) if update < FIRST_BREAKING_JAVA8_UPDATE => None,
                Some(update) => Some(format!("is Java 8u{update}")),
                None => Some("did not report its Java 8 update".into()),
            },
            Self::ExactJava16 if major == 16 => None,
            _ => Some(format!("is Java {major}")),
        }
    }
}

impl std::fmt::Display for JavaNeed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Major(major) => write!(formatter, "Java {major}"),
            Self::LegacyJava8 => write!(
                formatter,
                "Java 8 older than 8u{FIRST_BREAKING_JAVA8_UPDATE}"
            ),
            Self::ExactJava16 => write!(formatter, "Java 16 (not 17)"),
        }
    }
}

/// Mojang asks for Java 16 for 1.17–1.18-pre1, but Temurin 16 has no JRE; 17 runs them too,
/// except the Forge builds of [`forge_breaks_on_java17`].
fn served_major(required: u16) -> u16 {
    if required == 16 { 17 } else { required }
}

/// Whether a runtime of `actual` major version can start a version that asks for `required`.
pub(crate) fn satisfies_java_major(required: u16, actual: u16) -> bool {
    actual == required || actual == served_major(required)
}

/// Forge's modlauncher 8.0.x calls `ManifestEntryVerifier(Manifest)` directly, and Java 8u321
/// replaced that constructor, so the game dies with `NoSuchMethodError`. Forge ships 8.0.x from
/// 1.16.3-34.1.27 through 1.16.5-36.2.25; older builds have modlauncher 7 without jar verification
/// and 36.2.26 moved to 8.1.3, which finds the constructor by reflection.
fn forge_breaks_on_new_java8(minecraft_version: &str, loader: &LoaderSpec) -> bool {
    let Some(build) = forge_build(minecraft_version, loader) else {
        return false;
    };
    match minecraft_version {
        "1.16.3" => build.as_slice() >= [34, 1, 27].as_slice(),
        "1.16.4" => true,
        "1.16.5" => build.as_slice() < [36, 2, 26].as_slice(),
        _ => false,
    }
}

/// Forge 1.17.1 before 37.0.75 bundles securejarhandler 0.9.44/0.9.46, which calls the same
/// `ManifestEntryVerifier(Manifest)` constructor, and Java 17 no longer has it; builds before
/// 37.0.60 also crash on 17 in nashorn. 37.0.75 moved to securejarhandler 0.9.54.
fn forge_breaks_on_java17(minecraft_version: &str, loader: &LoaderSpec) -> bool {
    minecraft_version == "1.17.1"
        && forge_build(minecraft_version, loader)
            .is_some_and(|build| !build.is_empty() && build.as_slice() < [37, 0, 75].as_slice())
}

/// `36.2.9` or `1.16.5-36.2.9` → `[36, 2, 9]`; `None` for other loaders.
fn forge_build(minecraft_version: &str, loader: &LoaderSpec) -> Option<Vec<u32>> {
    if loader.loader_type != LoaderType::Forge {
        return None;
    }
    let version = loader.version.as_deref()?;
    Some(version_numbers(
        version
            .strip_prefix(&format!("{minecraft_version}-"))
            .unwrap_or(version),
    ))
}

/// Temurin 8u312, the newest Java 8 before 8u321. A fixed build, so its archive is pinned here.
fn legacy_java8_release() -> Result<JavaRelease> {
    let (operating_system, architecture) = temurin_platform()?;
    if architecture != "x64" {
        return Err(DomainError::NotFound {
            entity: "Temurin Java runtime",
            id: format!("Java 8u312 {operating_system}/{architecture}"),
        });
    }
    Ok(JavaRelease {
        release_name: "jdk8u312-b07".into(),
        filename: "OpenJDK8U-jre_x64_windows_hotspot_8u312b07.zip".into(),
        url: Url::parse(
            "https://github.com/adoptium/temurin8-binaries/releases/download/jdk8u312-b07/OpenJDK8U-jre_x64_windows_hotspot_8u312b07.zip",
        )
        .map_err(|error| DomainError::Internal(error.to_string()))?,
        size: 39_046_089,
        sha256: "a4623365d70e7bc969e84b7f29b6b2eecb6c0686863ed67651506e2b5adf43b0".into(),
    })
}

/// Temurin 16.0.2, the last Java 16. Adoptium never built a Java 16 JRE, so this is the JDK.
fn java16_release() -> Result<JavaRelease> {
    let (operating_system, architecture) = temurin_platform()?;
    if architecture != "x64" {
        return Err(DomainError::NotFound {
            entity: "Temurin Java runtime",
            id: format!("Java 16 {operating_system}/{architecture}"),
        });
    }
    Ok(JavaRelease {
        release_name: "jdk-16.0.2+7".into(),
        filename: "OpenJDK16U-jdk_x64_windows_hotspot_16.0.2_7.zip".into(),
        url: Url::parse(
            "https://github.com/adoptium/temurin16-binaries/releases/download/jdk-16.0.2%2B7/OpenJDK16U-jdk_x64_windows_hotspot_16.0.2_7.zip",
        )
        .map_err(|error| DomainError::Internal(error.to_string()))?,
        size: 203_448_494,
        sha256: "40191ffbafd8a6f9559352d8de31e8d22a56822fb41bbcf45f34e3fd3afa5f9e".into(),
    })
}

#[derive(Debug, Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    release_name: String,
}

impl AdoptiumAsset {
    fn into_release(
        self,
        major: u16,
        expected_os: &str,
        expected_architecture: &str,
    ) -> Result<JavaRelease> {
        let binary = self.binary;
        if binary.os != expected_os
            || binary.architecture != expected_architecture
            || binary.image_type != "jre"
        {
            return Err(DomainError::IntegrityFailure {
                artifact: "Adoptium release metadata".into(),
                reason: "API returned a runtime for a different platform".into(),
            });
        }
        validate_sha256(&binary.package.checksum)?;
        if !binary.package.name.to_ascii_lowercase().ends_with(".zip") {
            return Err(DomainError::Incompatible(format!(
                "Temurin Java {major} is not available as a ZIP archive"
            )));
        }
        let filename = Path::new(&binary.package.name)
            .file_name()
            .filter(|name| *name == std::ffi::OsStr::new(&binary.package.name))
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: "Adoptium release metadata".into(),
                reason: "package filename is unsafe".into(),
            })?
            .to_string_lossy()
            .into_owned();
        Ok(JavaRelease {
            release_name: self.release_name,
            filename,
            url: binary.package.link,
            size: binary.package.size,
            sha256: binary.package.checksum,
        })
    }
}

#[derive(Debug, Deserialize)]
struct AdoptiumBinary {
    architecture: String,
    image_type: String,
    os: String,
    package: AdoptiumPackage,
}

#[derive(Debug, Deserialize)]
struct AdoptiumPackage {
    checksum: String,
    link: Url,
    name: String,
    size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct JavaRelease {
    release_name: String,
    filename: String,
    url: Url,
    size: u64,
    sha256: String,
}

fn temurin_platform() -> Result<(&'static str, &'static str)> {
    let operating_system = if cfg!(target_os = "windows") {
        "windows"
    } else {
        return Err(DomainError::ManualActionRequired(
            "automatic Java installation is currently supported on Windows only".into(),
        ));
    };
    let architecture = if cfg!(target_arch = "x86_64") {
        "x64"
    } else if cfg!(target_arch = "aarch64") {
        "aarch64"
    } else {
        return Err(DomainError::ManualActionRequired(
            "automatic Java installation is unavailable for this CPU architecture".into(),
        ));
    };
    Ok((operating_system, architecture))
}

async fn locate_runtime_root(extracted: &Path) -> Result<PathBuf> {
    if runtime_executable(extracted).await.is_some() {
        return Ok(extracted.to_path_buf());
    }
    let mut entries = tokio::fs::read_dir(extracted).await.map_err(io_error)?;
    while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
        if entry.file_type().await.map_err(io_error)?.is_dir()
            && runtime_executable(&entry.path()).await.is_some()
        {
            return Ok(entry.path());
        }
    }
    Err(DomainError::IntegrityFailure {
        artifact: "Temurin runtime archive".into(),
        reason: "archive has no runtime root".into(),
    })
}

async fn runtime_executable(root: &Path) -> Option<PathBuf> {
    for name in ["javaw.exe", "java.exe", "java"] {
        let candidate = root.join("bin").join(name);
        if tokio::fs::try_exists(&candidate).await.ok()? {
            return Some(candidate);
        }
    }
    None
}

async fn replace_runtime(source: &Path, destination: &Path) -> Result<()> {
    let backup = destination.with_file_name(format!(
        ".{}-backup-{}",
        destination
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        Uuid::new_v4()
    ));
    let had_existing = tokio::fs::try_exists(destination).await.map_err(io_error)?;
    if had_existing {
        rename_when_unlocked(destination, &backup)
            .await
            .map_err(io_error)?;
    }
    if let Err(error) = rename_when_unlocked(source, destination).await {
        if had_existing {
            let _ = rename_when_unlocked(&backup, destination).await;
        }
        return Err(io_error(error));
    }
    if had_existing {
        tokio::fs::remove_dir_all(backup).await.map_err(io_error)?;
    }
    Ok(())
}

/// Windows antivirus scans a freshly run `java.exe` and briefly locks its folder,
/// so moving the runtime right after the version check fails with "access denied".
async fn rename_when_unlocked(source: &Path, destination: &Path) -> std::io::Result<()> {
    let mut delay = Duration::from_millis(250);
    for _ in 0..7 {
        match tokio::fs::rename(source, destination).await {
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
                tokio::time::sleep(delay).await;
                delay = (delay * 2).min(Duration::from_secs(2));
            }
            result => return result,
        }
    }
    tokio::fs::rename(source, destination).await
}

fn validate_sha256(value: &str) -> Result<()> {
    if value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(DomainError::IntegrityFailure {
            artifact: "Adoptium release metadata".into(),
            reason: "package has an invalid SHA-256".into(),
        })
    }
}

#[allow(clippy::needless_pass_by_value)]
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

/// Windows passes agent paths through the native code page, even on JDK 25.
/// Probe the conversion without loading any agent. Cache only successful
/// checks for this executable and character set in the running launcher.
#[cfg(windows)]
pub async fn native_agent_path_supported(java: &Path, path: &Path) -> bool {
    use std::{collections::BTreeSet, sync::LazyLock};
    use tokio::sync::Mutex;

    type ProbeCache = Mutex<BTreeSet<(PathBuf, String)>>;
    static CHECKED: LazyLock<ProbeCache> = LazyLock::new(Mutex::default);
    let Some(value) = path.to_str() else {
        return false;
    };
    if value.is_ascii() {
        return true;
    }
    let characters: String = value
        .chars()
        .filter(|ch| !ch.is_ascii())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let key = (console_java_path(java), characters);
    let mut cache = CHECKED.lock().await;
    if cache.contains(&key) {
        return true;
    }
    let mut command = Command::new(&key.0);
    let probe = command
        .creation_flags(0x0800_0000)
        .kill_on_drop(true)
        .args(["-Xmx64M", "-XshowSettings:properties"])
        .arg(format!("-Dchelauncher.test.path={}", key.1))
        .arg("-version")
        .stdin(Stdio::null())
        .output();
    let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(8), probe).await else {
        return false;
    };
    let report = String::from_utf8_lossy(&output.stderr);
    let supported = output.status.success()
        && java_property(&report, "chelauncher.test.path")
            .is_some_and(|text| !text.is_empty() && !text.contains('?'));
    if supported {
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(key);
    }
    supported
}

fn console_java_path(executable: &Path) -> PathBuf {
    if executable
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("javaw.exe"))
    {
        let console = executable.with_file_name("java.exe");
        if console.is_file() {
            return console;
        }
    }
    executable.to_path_buf()
}

/// A property from `-XshowSettings:properties` output, printed as `    name = value`.
fn java_property<'a>(output: &'a str, name: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim())
    })
}

fn parse_java_major(output: &str) -> Option<u16> {
    let version = java_property(output, "java.version")?;
    let mut numbers = version
        .trim_start_matches('"')
        .split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<u16>().ok());
    let first = numbers.next()?;
    if first == 1 {
        numbers.next()
    } else {
        Some(first)
    }
}

fn parse_java_bits(output: &str) -> Option<u8> {
    match java_property(output, "sun.arch.data.model") {
        Some("32") => Some(32),
        Some("64") => Some(64),
        _ => match java_property(output, "os.arch")? {
            "x86" | "i386" | "i486" | "i586" | "i686" => Some(32),
            "amd64" | "x86_64" | "aarch64" | "arm64" => Some(64),
            _ => None,
        },
    }
}

/// `1.8.0_312` → 312; `None` for other Java lines.
fn parse_java8_update(output: &str) -> Option<u16> {
    let update = java_property(output, "java.version")?
        .trim_matches('"')
        .strip_prefix("1.8.0_")?;
    let digits = update
        .find(|character: char| !character.is_ascii_digit())
        .map_or(update, |end| &update[..end]);
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_legacy_and_modern_java_versions() {
        assert_eq!(parse_java_major("    java.version = 1.8.0_412\n"), Some(8));
        assert_eq!(parse_java_major("java.version = 21.0.4\n"), Some(21));
        assert_eq!(parse_java_major("java.version = 25-ea\n"), Some(25));
    }

    fn inspected(major_version: u16, bits: Option<u8>, java8_update: Option<u16>) -> InspectedJava {
        InspectedJava {
            runtime: JavaRuntime {
                executable: "java".into(),
                major_version,
                managed: false,
                tested_profile: JvmProfile::Default,
            },
            bits,
            java8_update,
        }
    }

    fn forge(minecraft_version: &str, version: &str) -> JavaNeed {
        need_of(8, minecraft_version, LoaderType::Forge, version)
    }

    fn need_of(
        major: u16,
        minecraft_version: &str,
        loader_type: LoaderType,
        version: &str,
    ) -> JavaNeed {
        JavaNeed::of(JavaRequirement {
            major,
            probe_profile: None,
            minecraft_version,
            loader: &LoaderSpec {
                loader_type,
                version: Some(version.into()),
            },
        })
    }

    fn java_at(executable: &str, major_version: u16) -> InspectedJava {
        InspectedJava {
            runtime: JavaRuntime {
                executable: executable.into(),
                major_version,
                managed: false,
                tested_profile: JvmProfile::Default,
            },
            bits: Some(64),
            java8_update: None,
        }
    }

    /// Runs [`select_runtime`] over fake runtimes and reports which executables were inspected.
    async fn select(
        need: JavaNeed,
        runtimes: &[InspectedJava],
    ) -> (Result<JavaRuntime>, Vec<PathBuf>) {
        let mut inspected = Vec::new();
        let candidates = runtimes
            .iter()
            .map(|java| (java.runtime.executable.clone(), false))
            .collect();
        let selected = select_runtime(need, candidates, |candidate, _| {
            inspected.push(candidate.clone());
            let java = runtimes
                .iter()
                .find(|java| java.runtime.executable == candidate)
                .cloned();
            async move { java.ok_or_else(|| DomainError::Io("missing".into())) }
        })
        .await;
        (selected, inspected)
    }

    #[test]
    fn parses_bitness_and_java8_update() {
        let java8_x86 =
            "    java.version = 1.8.0_401\n    os.arch = x86\n    sun.arch.data.model = 32\n";
        assert_eq!(parse_java_bits(java8_x86), Some(32));
        assert_eq!(parse_java8_update(java8_x86), Some(401));
        assert_eq!(parse_java_bits("    os.arch = i686\n"), Some(32));
        assert_eq!(parse_java_bits("    os.arch = amd64\n"), Some(64));
        assert_eq!(parse_java_bits("    java.version = 21.0.4\n"), None);
        assert_eq!(
            parse_java8_update("java.version = 1.8.0_312-ea\n"),
            Some(312)
        );
        assert_eq!(parse_java8_update("java.version = 17.0.2\n"), None);
    }

    #[test]
    fn java_17_serves_versions_that_ask_for_16() {
        assert!(satisfies_java_major(16, 16));
        assert!(satisfies_java_major(16, 17));
        assert!(!satisfies_java_major(16, 21));
        assert!(!satisfies_java_major(17, 16));
        assert!(!satisfies_java_major(8, 11));
        assert!(!satisfies_java_major(21, 25));
        let need = JavaNeed::Major(16);
        assert_eq!(need.mismatch(&inspected(17, Some(64), None)), None);
        assert_eq!(need.install_directory(), "java17");
        assert_eq!(need.managed_directories(), ["java16", "16", "java17", "17"]);
        assert_eq!(JavaNeed::Major(8).managed_directories(), ["java8", "8"]);
    }

    #[test]
    fn skips_32_bit_java_on_64_bit_launcher() {
        let need = JavaNeed::Major(8);
        assert_eq!(need.mismatch(&inspected(8, Some(64), Some(401))), None);
        assert_eq!(need.mismatch(&inspected(8, None, Some(401))), None);
        if cfg!(target_pointer_width = "64") {
            assert_eq!(
                need.mismatch(&inspected(8, Some(32), Some(401))).as_deref(),
                Some("is 32-bit Java 8")
            );
        }
    }

    #[test]
    fn old_modlauncher_forge_needs_java8_before_8u321() {
        assert_eq!(forge("1.16.3", "34.1.0"), JavaNeed::Major(8));
        assert_eq!(forge("1.16.3", "34.1.27"), JavaNeed::LegacyJava8);
        assert_eq!(forge("1.16.4", "35.1.4"), JavaNeed::LegacyJava8);
        assert_eq!(forge("1.16.5", "36.2.9"), JavaNeed::LegacyJava8);
        assert_eq!(forge("1.16.5", "1.16.5-36.2.25"), JavaNeed::LegacyJava8);
        assert_eq!(forge("1.16.5", "36.2.26"), JavaNeed::Major(8));
        assert_eq!(forge("1.16.5", "36.2.39"), JavaNeed::Major(8));
        assert_eq!(forge("1.15.2", "31.2.57"), JavaNeed::Major(8));
        let fabric = LoaderSpec {
            loader_type: LoaderType::Fabric,
            version: Some("0.14.21".into()),
        };
        let requirement = JavaRequirement {
            major: 8,
            probe_profile: None,
            minecraft_version: "1.16.4",
            loader: &fabric,
        };
        assert_eq!(JavaNeed::of(requirement), JavaNeed::Major(8));

        let need = JavaNeed::LegacyJava8;
        assert_eq!(need.mismatch(&inspected(8, Some(64), Some(312))), None);
        assert_eq!(
            need.mismatch(&inspected(8, Some(64), Some(321))).as_deref(),
            Some("is Java 8u321")
        );
        assert!(need.mismatch(&inspected(8, Some(64), None)).is_some());
        assert!(need.mismatch(&inspected(11, Some(64), None)).is_some());
        assert_eq!(need.managed_directories(), ["java8-legacy"]);
        assert_eq!(need.install_directory(), "java8-legacy");
    }

    #[test]
    fn old_securejarhandler_forge_needs_exact_java16() {
        let forge_1_17_1 = |version| need_of(16, "1.17.1", LoaderType::Forge, version);
        assert_eq!(forge_1_17_1("37.0.0"), JavaNeed::ExactJava16);
        assert_eq!(forge_1_17_1("37.0.67"), JavaNeed::ExactJava16);
        assert_eq!(forge_1_17_1("1.17.1-37.0.74"), JavaNeed::ExactJava16);
        assert_eq!(forge_1_17_1("37.0.75"), JavaNeed::Major(16));
        assert_eq!(forge_1_17_1("37.1.1"), JavaNeed::Major(16));
        assert_eq!(
            need_of(16, "1.17.1", LoaderType::Fabric, "0.11.6"),
            JavaNeed::Major(16)
        );
        assert_eq!(
            need_of(17, "1.18.2", LoaderType::Forge, "40.2.0"),
            JavaNeed::Major(17)
        );

        let need = JavaNeed::ExactJava16;
        assert_eq!(need.mismatch(&inspected(16, Some(64), None)), None);
        assert_eq!(
            need.mismatch(&inspected(17, Some(64), None)).as_deref(),
            Some("is Java 17")
        );
        assert_eq!(need.managed_directories(), ["java16", "16"]);
        assert_eq!(need.install_directory(), "java16");
    }

    #[tokio::test]
    async fn players_java_16_beats_managed_java_17() {
        let runtimes = [
            java_at("managed/java17/bin/javaw.exe", 17),
            java_at("JAVA_HOME/bin/javaw.exe", 16),
            java_at("java", 17),
        ];
        let (selected, _) = select(JavaNeed::Major(16), &runtimes).await;
        assert_eq!(selected.unwrap(), runtimes[1].runtime);

        let (selected, _) = select(
            JavaNeed::Major(16),
            &[runtimes[0].clone(), runtimes[2].clone()],
        )
        .await;
        assert_eq!(selected.unwrap(), runtimes[0].runtime);

        let (selected, _) = select(JavaNeed::ExactJava16, &runtimes).await;
        assert_eq!(selected.unwrap(), runtimes[1].runtime);
        let error = select(JavaNeed::ExactJava16, &[runtimes[0].clone()])
            .await
            .0
            .unwrap_err()
            .to_string();
        assert!(error.contains("Java 16 (not 17) was not found"), "{error}");
        assert!(error.contains("is Java 17"), "{error}");
    }

    #[tokio::test]
    async fn exact_runtime_stops_the_search() {
        let runtimes = [
            java_at("managed/java21/bin/javaw.exe", 21),
            java_at("java", 21),
        ];
        let (selected, inspected) = select(JavaNeed::Major(21), &runtimes).await;
        assert_eq!(selected.unwrap(), runtimes[0].runtime);
        assert_eq!(inspected, [PathBuf::from("managed/java21/bin/javaw.exe")]);
    }

    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    #[test]
    fn legacy_releases_are_pinned_zips() {
        let release = legacy_java8_release().unwrap();
        validate_sha256(&release.sha256).unwrap();
        assert!(
            release
                .url
                .path()
                .ends_with(&format!("/{}", release.filename))
        );
        assert!(release.filename.contains("8u312"));

        let release = java16_release().unwrap();
        validate_sha256(&release.sha256).unwrap();
        assert!(
            release
                .url
                .path()
                .ends_with(&format!("/{}", release.filename))
        );
        assert!(release.filename.contains("_16.0.2_"));
    }

    #[test]
    fn parses_and_validates_adoptium_release() {
        let asset: AdoptiumAsset = serde_json::from_value(serde_json::json!({
            "release_name": "jdk-21.0.12+1",
            "binary": {
                "architecture": "x64",
                "image_type": "jre",
                "os": "windows",
                "package": {
                    "checksum": "a".repeat(64),
                    "link": "https://example.test/runtime.zip",
                    "name": "runtime.zip",
                    "size": 123
                }
            }
        }))
        .unwrap();
        let release = asset.into_release(21, "windows", "x64").unwrap();
        assert_eq!(release.size, 123);
        assert_eq!(release.sha256, "a".repeat(64));
    }
}
