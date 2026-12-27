//! `Forge` and `NeoForge`: the official installer patches the client, then its version file is read.

use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
    path::{Component, Path, PathBuf},
    process::Stdio,
    sync::Arc,
    time::{Duration, SystemTime},
};

use async_trait::async_trait;
use chelauncher_core::{
    DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm, LoaderInstallRequest,
    LoaderLaunchMetadata, LoaderProvider, LoaderVersion,
};
use chelauncher_domain::{DomainError, Result, instance::LoaderType};
use chelauncher_platform::{
    SendError, SharedClient,
    hash::{hash_file, verify_file},
    send_with_retry,
};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio_util::sync::CancellationToken;
use url::Url;

use crate::fabric::{maven_path, validate_hash, version_numbers};

const MAX_METADATA_BYTES: usize = 8 * 1024 * 1024;
const OUTPUT_TAIL_LINES: usize = 12;
/// Lies next to the version file. The installer writes that file before it downloads anything
/// and patches the client, so the file alone cannot tell a finished install from a broken one.
const INSTALL_MARKER: &str = ".chelauncher-install.json";
/// The previous version file waits here while the installer runs, so only a file this run
/// writes counts as its output.
const VERSION_BACKUP: &str = ".chelauncher-version.json";
/// Pauses before the installer runs again after a network failure; its own downloads and
/// certificate check do not retry, and dropped connections are often momentary.
const INSTALLER_RETRY_PAUSES: [Duration; 4] = if cfg!(test) {
    [Duration::ZERO; 4]
} else {
    [
        Duration::from_secs(2),
        Duration::from_secs(5),
        Duration::from_secs(10),
        Duration::from_secs(15),
    ]
};
/// Processor outputs the game loads besides the patched client where an installer names them
/// (Forge up to 1.20.4, `NeoForge` up to 1.21.8).
const RUNTIME_OUTPUTS: [&str; 2] = ["MC_EXTRA", "MC_SRG"];

#[derive(Debug, Clone, Copy)]
struct Flavor {
    loader_type: LoaderType,
    name: &'static str,
}

const FORGE: Flavor = Flavor {
    loader_type: LoaderType::Forge,
    name: "Forge",
};

const NEOFORGE: Flavor = Flavor {
    loader_type: LoaderType::NeoForge,
    name: "NeoForge",
};

#[derive(Clone)]
pub struct ForgeLoaderProvider {
    client: SharedClient,
    downloads: Arc<dyn DownloadManager>,
    /// Shared `.minecraft`-style folder: the installer reuses its vanilla jar and libraries.
    minecraft_root: PathBuf,
    flavor: Flavor,
}

impl std::fmt::Debug for ForgeLoaderProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ForgeLoaderProvider")
            .field("flavor", &self.flavor.name)
            .field("minecraft_root", &self.minecraft_root)
            .finish_non_exhaustive()
    }
}

impl ForgeLoaderProvider {
    pub fn forge(downloads: Arc<dyn DownloadManager>, minecraft_root: PathBuf) -> Result<Self> {
        Self::with_flavor(downloads, minecraft_root, FORGE)
    }

    pub fn neoforge(downloads: Arc<dyn DownloadManager>, minecraft_root: PathBuf) -> Result<Self> {
        Self::with_flavor(downloads, minecraft_root, NEOFORGE)
    }

    fn with_flavor(
        downloads: Arc<dyn DownloadManager>,
        minecraft_root: PathBuf,
        flavor: Flavor,
    ) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .connect_timeout(Duration::from_secs(15))
                .timeout(Duration::from_secs(60))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            client,
            downloads,
            minecraft_root,
            flavor,
        })
    }

    async fn get_bytes(&self, url: &str, cancellation: &CancellationToken) -> Result<Vec<u8>> {
        let unavailable =
            |error: reqwest::Error| DomainError::ExternalServiceUnavailable(error.to_string());
        let response = send_with_retry(self.client.current().get(url), cancellation)
            .await
            .map_err(|error| match error {
                SendError::Cancelled => DomainError::Conflict("loader request cancelled".into()),
                SendError::Failed(error) => unavailable(error),
            })?;
        let response = response.error_for_status().map_err(unavailable)?;
        let bytes = tokio::select! {
            () = cancellation.cancelled() => return Err(DomainError::Conflict("loader request cancelled".into())),
            bytes = response.bytes() => bytes.map_err(unavailable)?,
        };
        if bytes.len() > MAX_METADATA_BYTES {
            return Err(DomainError::IntegrityFailure {
                artifact: format!("{} metadata", self.flavor.name),
                reason: "response exceeds the safety limit".into(),
            });
        }
        Ok(bytes.to_vec())
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        url: &str,
        cancellation: &CancellationToken,
    ) -> Result<T> {
        let bytes = self.get_bytes(url, cancellation).await?;
        serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
            artifact: format!("{} metadata", self.flavor.name),
            reason: error.to_string(),
        })
    }

    /// All published builds, newest first, with the Minecraft version each one targets.
    async fn builds(&self, cancellation: &CancellationToken) -> Result<Vec<(String, String)>> {
        let mut builds = self.published_builds(cancellation).await?;
        // Maven listings are not chronological; numbers decide what is newest.
        builds.sort_by(|left, right| {
            version_numbers(&right.0)
                .cmp(&version_numbers(&left.0))
                .then_with(|| version_numbers(&right.1).cmp(&version_numbers(&left.1)))
        });
        Ok(builds)
    }

    async fn published_builds(
        &self,
        cancellation: &CancellationToken,
    ) -> Result<Vec<(String, String)>> {
        if self.flavor.loader_type == LoaderType::NeoForge {
            let listing: NeoForgeVersions = self
                .get_json(
                    "https://maven.neoforged.net/api/maven/versions/releases/net/neoforged/neoforge",
                    cancellation,
                )
                .await?;
            return Ok(listing
                .versions
                .into_iter()
                .filter_map(|version| neoforge_minecraft(&version).map(|game| (game, version)))
                .collect());
        }
        let xml = self
            .get_bytes(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml",
                cancellation,
            )
            .await?;
        Ok(maven_versions(&String::from_utf8_lossy(&xml))
            .into_iter()
            .filter_map(|full| {
                full.split_once('-')
                    .map(|(game, build)| (game.to_owned(), build.to_owned()))
            })
            .filter(|(game, _)| modern_forge(game))
            .collect())
    }

    async fn forge_promotions(&self, cancellation: &CancellationToken) -> BTreeMap<String, String> {
        self.get_json::<ForgePromotions>(
            "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json",
            cancellation,
        )
        .await
        .map(|promotions| promotions.promos)
        .unwrap_or_default()
    }

    fn version_id(&self, minecraft_version: &str, loader_version: &str) -> String {
        match self.flavor.loader_type {
            LoaderType::NeoForge => format!("neoforge-{loader_version}"),
            _ => format!("{minecraft_version}-forge-{loader_version}"),
        }
    }

    fn installer_url(&self, minecraft_version: &str, loader_version: &str) -> Result<Url> {
        let url = match self.flavor.loader_type {
            LoaderType::NeoForge => format!(
                "https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"
            ),
            _ => format!(
                "https://maven.minecraftforge.net/net/minecraftforge/forge/{minecraft_version}-{loader_version}/forge-{minecraft_version}-{loader_version}-installer.jar"
            ),
        };
        Url::parse(&url).map_err(|error| DomainError::Internal(error.to_string()))
    }

    /// Downloads the checksummed official installer for a separate, dedicated server.
    pub async fn server_installer(
        &self,
        game: &str,
        loader: &str,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf> {
        if [game, loader].iter().any(|v| {
            v.is_empty()
                || v.len() > 100
                || !v.starts_with(|c: char| c.is_ascii_digit())
                || !v
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b".+-_".contains(&c))
        }) {
            return Err(DomainError::Incompatible(
                "Некорректная версия загрузчика сервера.".into(),
            ));
        }
        self.download_installer(game, loader, cancellation).await
    }

    async fn download_installer(
        &self,
        minecraft_version: &str,
        loader_version: &str,
        cancellation: &CancellationToken,
    ) -> Result<PathBuf> {
        let url = self.installer_url(minecraft_version, loader_version)?;
        let sidecar = self.get_bytes(&format!("{url}.sha1"), cancellation).await?;
        let sha1 = String::from_utf8_lossy(&sidecar)
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .to_owned();
        validate_hash(&sha1, 40)?;
        let destination = self.installer_path(&url);
        self.downloads.plan(1);
        self.downloads
            .download(
                &DownloadRequest {
                    url,
                    destination,
                    expected_size: None,
                    expected_hash: Some(ExpectedHash {
                        algorithm: HashAlgorithm::Sha1,
                        value: sha1,
                    }),
                    headers: BTreeMap::new(),
                    sensitive_header_names: Vec::new(),
                },
                cancellation.clone(),
            )
            .await
    }

    /// Installers stay after use; an install made before the marker existed is read from its own.
    fn installer_path(&self, url: &Url) -> PathBuf {
        let filename = url
            .path_segments()
            .and_then(Iterator::last)
            .unwrap_or("installer.jar");
        self.minecraft_root.join("installers").join(filename)
    }

    async fn run_installer(
        &self,
        java: &Path,
        installer: &Path,
        windows_trust: bool,
        offline: bool,
        cancellation: &CancellationToken,
    ) -> Result<InstallerRun> {
        // The installer refuses to work without a launcher profile file in the target folder.
        let profiles = self.minecraft_root.join("launcher_profiles.json");
        if !tokio::fs::try_exists(&profiles).await.map_err(io_error)? {
            tokio::fs::write(&profiles, br#"{"profiles":{}}"#)
                .await
                .map_err(io_error)?;
        }
        let mut command = tokio::process::Command::new(java);
        command
            // Java ignores the Windows proxy unless asked; the launcher's own downloads use it.
            .arg("-Djava.net.useSystemProxies=true")
            // The certificate check connects without timeouts and hangs on a stalled handshake.
            .arg("-Dsun.net.client.defaultConnectTimeout=30000")
            .arg("-Dsun.net.client.defaultReadTimeout=60000");
        if windows_trust {
            command
                .arg("-Djavax.net.ssl.trustStore=NONE")
                .arg("-Djavax.net.ssl.trustStoreType=Windows-ROOT");
        }
        command
            .arg("-jar")
            .arg(installer)
            .arg("--installClient")
            .arg(&self.minecraft_root);
        if offline {
            command.arg("--offline");
        }
        command
            .current_dir(installer.parent().unwrap_or(&self.minecraft_root))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000);
        let mut child = command.spawn().map_err(|error| {
            DomainError::Io(format!(
                "не удалось запустить установщик {}: {error}",
                self.flavor.name
            ))
        })?;
        // Both pipes are drained at once: while one is read to the end, a full other one
        // would block the installer forever.
        let stdout = read_all(child.stdout.take());
        let stderr = read_all(child.stderr.take());
        let read_output = async {
            let (mut output, errors) = tokio::join!(stdout, stderr);
            output.extend(errors);
            output
        };
        let (output, status) = tokio::select! {
            () = cancellation.cancelled() => {
                let _ = child.kill().await;
                return Err(DomainError::Conflict("loader installation cancelled".into()));
            }
            result = async { tokio::join!(read_output, child.wait()) } => result,
        };
        let status = status.map_err(io_error)?;
        Ok(InstallerRun {
            succeeded: status.success(),
            output: String::from_utf8_lossy(&output).into_owned(),
        })
    }

    /// Reads the installed version file and makes sure its libraries are present, and the
    /// `checked` ones the game finds in the libraries folder without the class path.
    async fn launch_metadata(
        &self,
        version_file: &Path,
        minecraft_version: &str,
        checked: &[VersionLibrary],
        cancellation: &CancellationToken,
    ) -> Result<std::result::Result<LoaderLaunchMetadata, MissingLibraries>> {
        let bytes = tokio::fs::read(version_file).await.map_err(io_error)?;
        let version: VersionFile =
            serde_json::from_slice(&bytes).map_err(|error| DomainError::IntegrityFailure {
                artifact: version_file.display().to_string(),
                reason: error.to_string(),
            })?;
        if version.inherits_from != minecraft_version || version.main_class.trim().is_empty() {
            return Err(DomainError::IntegrityFailure {
                artifact: version.id,
                reason: "version file does not match the requested Minecraft version".into(),
            });
        }
        let libraries_root = self.minecraft_root.join("libraries");
        let mut libraries = Vec::new();
        let mut downloads = Vec::new();
        let mut missing = false;
        let listed = version.libraries.iter().map(|library| (library, true));
        for (library, on_class_path) in listed.chain(checked.iter().map(|library| (library, false)))
        {
            let path = libraries_root.join(library.relative_path()?);
            // Present files are checked by hash too, as «Починить» promises: the installer
            // writes libraries in place, so a cancelled run can leave a truncated jar.
            if let Some(request) = library.request(&path)? {
                downloads.push(request);
            } else if !produced_library_intact(library, &path).await? {
                // Unpacked or generated by the installer: only running it again restores them.
                missing = true;
            }
            if on_class_path {
                libraries.push(path);
            }
        }
        if missing {
            return Ok(Err(MissingLibraries));
        }
        self.downloads.plan(downloads.len());
        for request in downloads {
            self.downloads
                .download(&request, cancellation.clone())
                .await?;
        }
        let separator = if cfg!(windows) { ";" } else { ":" };
        let substitute = |argument: &str| {
            argument
                .replace("${library_directory}", &libraries_root.to_string_lossy())
                .replace("${classpath_separator}", separator)
                // Our client jar is `<version>.jar`; the ignore list must name that file.
                .replace("${version_name}", minecraft_version)
        };
        Ok(Ok(LoaderLaunchMetadata {
            main_class: Some(version.main_class),
            libraries,
            jvm_args: plain_arguments(&version.arguments.jvm)
                .map(substitute)
                .collect(),
            game_args: plain_arguments(&version.arguments.game)
                .map(substitute)
                .collect(),
        }))
    }

    /// Runs the installer and marks the install finished only once its output is on disk.
    async fn install_from(
        &self,
        java: &Path,
        installer: &Path,
        version_file: &Path,
        cancellation: &CancellationToken,
    ) -> Result<InstallMarker> {
        let contents = installer_contents(installer).await?;
        self.download_libraries(&contents.libraries, &contents.bundled, cancellation)
            .await?;
        let libraries_root = self.minecraft_root.join("libraries");
        let marker = version_file.with_file_name(INSTALL_MARKER);
        let backup = version_file.with_file_name(VERSION_BACKUP);
        if let Some(directory) = marker.parent() {
            tokio::fs::create_dir_all(directory)
                .await
                .map_err(io_error)?;
        }
        let previous_marker = match tokio::fs::read(&marker).await {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(io_error(error)),
        };
        // Moved aside, an old version file cannot pass for the output of this run.
        match tokio::fs::rename(version_file, &backup).await {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
        let stamps = output_stamps(&libraries_root, contents.outputs()).await;
        let result = async {
            // An unfinished marker outlives a launcher that is closed or crashes mid-install.
            write_marker(&marker, &InstallMarker::default()).await?;
            self.run_until_installed(java, installer, version_file, &contents, cancellation)
                .await
        }
        .await;
        if let Err(error) = result {
            let _ = tokio::fs::remove_file(version_file).await;
            if output_stamps(&libraries_root, contents.outputs()).await == stamps {
                // The outputs are untouched, so a version that worked before keeps working,
                // offline too.
                let _ = tokio::fs::rename(&backup, version_file).await;
                let _ = match previous_marker {
                    Some(bytes) => tokio::fs::write(&marker, bytes).await,
                    None => tokio::fs::remove_file(&marker).await,
                };
            } else {
                // The run may have left an output half-written; the version file would pass
                // for an installed version.
                let _ = tokio::fs::remove_file(&backup).await;
                let _ = tokio::fs::remove_file(&marker).await;
            }
            return Err(error);
        }
        let _ = tokio::fs::remove_file(&backup).await;
        let state = finished_marker(&libraries_root, contents, true).await?;
        write_marker(&marker, &state).await?;
        Ok(state)
    }

    async fn run_until_installed(
        &self,
        java: &Path,
        installer: &Path,
        version_file: &Path,
        contents: &InstallerContents,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let libraries_root = self.minecraft_root.join("libraries");
        let mut windows_trust = false;
        // Everything the installer would download is in place already, and offline Forge's
        // installer skips its certificate check, the step a flaky TLS connection breaks most.
        let mut offline = contents.offline;
        let mut pauses = INSTALLER_RETRY_PAUSES.into_iter();
        loop {
            let run = self
                .run_installer(java, installer, windows_trust, offline, cancellation)
                .await?;
            let output = run.output.to_ascii_lowercase();
            // A failed certificate check ends the installer with code 0 and nothing installed.
            if run.succeeded
                && !output.contains("failed to validate certificates")
                && tokio::fs::try_exists(version_file)
                    .await
                    .map_err(io_error)?
                && outputs_intact(
                    &libraries_root,
                    contents.patched.as_slice(),
                    &BTreeMap::new(),
                )
                .await?
            {
                return Ok(());
            }
            let certificate = certificate_trouble(&run.output);
            // Dropped connections are often momentary; the installer skips files it already has.
            let Some(pause) = pauses
                .next()
                .filter(|_| certificate || download_trouble(&run.output))
            else {
                return Err(self.installer_failure(&run));
            };
            // Java's own roots lack the one of an HTTPS-scanning antivirus or a corporate proxy.
            // Windows roots are only a retry: Windows adds roots lazily and may miss one.
            windows_trust |= cfg!(windows) && certificate;
            // Offline the installer only reports a file it lacks; online it fetches it itself.
            offline &= !output.contains("failed to download");
            retry_pause(pause, cancellation).await?;
        }
    }

    fn installer_failure(&self, run: &InstallerRun) -> DomainError {
        let name = self.flavor.name;
        let tail = output_tail(&run.output);
        if certificate_trouble(&run.output) {
            DomainError::ExternalServiceUnavailable(format!(
                "Java не смогла установить защищённое соединение при установке {name}: связь обрывается или сертификат подменён (VPN, прокси, антивирус с проверкой HTTPS). Повторите попытку или отключите проверку HTTPS в антивирусе.\n{tail}"
            ))
        } else if download_trouble(&run.output) {
            DomainError::ExternalServiceUnavailable(format!(
                "Установщик {name} не смог скачать нужные файлы. Проверьте подключение к интернету или VPN и повторите попытку.\n{tail}"
            ))
        } else if run.succeeded {
            DomainError::Incompatible(format!(
                "Установщик {name} завершился, но не установил {name}. Повторите попытку или выберите другую версию {name}.\n{tail}"
            ))
        } else {
            DomainError::Incompatible(format!(
                "Установщик {name} завершился с ошибкой. Попробуйте другую версию {name}.\n{tail}"
            ))
        }
    }

    /// Fetches what the installer would download itself through the launcher's connection,
    /// which retries and uses the Windows proxy and certificates; the installer then only
    /// validates the files.
    async fn download_libraries(
        &self,
        libraries: &[VersionLibrary],
        bundled: &BTreeSet<String>,
        cancellation: &CancellationToken,
    ) -> Result<()> {
        let libraries_root = self.minecraft_root.join("libraries");
        let mut requests = BTreeMap::new();
        for library in libraries {
            let relative = library.relative_path()?;
            // The installer unpacks its own copy and checks the hash: no network needed.
            if bundled.contains(&slash_path(&relative)) {
                continue;
            }
            let path = libraries_root.join(relative);
            if let Some(request) = library.request(&path)? {
                // The profile and the version file share libraries; one file is fetched once.
                requests.insert(path, request);
            }
        }
        self.downloads.plan(requests.len());
        let downloads = self.downloads.clone();
        let token = cancellation.clone();
        stream::iter(requests.into_values())
            .map(move |request| {
                let downloads = downloads.clone();
                let token = token.clone();
                async move { downloads.download(&request, token).await }
            })
            .buffer_unordered(8)
            .try_collect::<Vec<_>>()
            .await?;
        Ok(())
    }

    /// The marker of an install finished here before, if its output is still in place.
    async fn finished_install(
        &self,
        marker: &Path,
        minecraft_version: &str,
        loader_version: &str,
    ) -> Result<Option<InstallMarker>> {
        let libraries_root = self.minecraft_root.join("libraries");
        match tokio::fs::read(marker).await {
            Ok(bytes) => {
                let Ok(state) = serde_json::from_slice::<InstallMarker>(&bytes) else {
                    return Ok(None);
                };
                Ok((state.finished
                    && outputs_intact(&libraries_root, &state.outputs, &state.hashes).await?)
                    .then_some(state))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(state) = self
                    .legacy_marker(minecraft_version, loader_version)
                    .await?
                else {
                    return Ok(None);
                };
                write_marker(marker, &state).await?;
                Ok(Some(state))
            }
            Err(error) => Err(io_error(error)),
        }
    }

    /// Installed before the marker existed: the patched client, which the processors write
    /// last, shows the installer got to the end. Offline play keeps working.
    async fn legacy_marker(
        &self,
        minecraft_version: &str,
        loader_version: &str,
    ) -> Result<Option<InstallMarker>> {
        let libraries_root = self.minecraft_root.join("libraries");
        // The installer kept from that run names exactly what it produced.
        let installer =
            self.installer_path(&self.installer_url(minecraft_version, loader_version)?);
        if let Ok(contents) = installer_contents(&installer).await {
            let finished = match &contents.patched {
                Some(patched) => tokio::fs::try_exists(libraries_root.join(patched))
                    .await
                    .map_err(io_error)?,
                None => false,
            };
            return Ok(if finished {
                Some(finished_marker(&libraries_root, contents, false).await?)
            } else {
                None
            });
        }
        for patched in self.patched_clients(minecraft_version, loader_version)? {
            if tokio::fs::try_exists(libraries_root.join(&patched))
                .await
                .map_err(io_error)?
            {
                return Ok(Some(InstallMarker {
                    finished: true,
                    outputs: vec![slash_path(&patched)],
                    ..InstallMarker::default()
                }));
            }
        }
        Ok(None)
    }

    /// Where the installers this launcher has used put the patched client (`data.PATCHED`):
    /// `NeoForge` renamed it during the 21.10 betas.
    fn patched_clients(
        &self,
        minecraft_version: &str,
        loader_version: &str,
    ) -> Result<Vec<PathBuf>> {
        match self.flavor.loader_type {
            LoaderType::NeoForge => vec![
                format!("net.neoforged:neoforge:{loader_version}:client"),
                format!("net.neoforged:minecraft-client-patched:{loader_version}"),
            ],
            _ => vec![format!(
                "net.minecraftforge:forge:{minecraft_version}-{loader_version}:client"
            )],
        }
        .iter()
        .map(|coordinate| maven_path(coordinate))
        .collect()
    }
}

#[async_trait]
impl LoaderProvider for ForgeLoaderProvider {
    fn loader_type(&self) -> LoaderType {
        self.flavor.loader_type
    }

    async fn versions(
        &self,
        minecraft_version: &str,
        cancellation: CancellationToken,
    ) -> Result<Vec<LoaderVersion>> {
        let builds = self.builds(&cancellation).await?;
        let promotions = if self.flavor.loader_type == LoaderType::Forge {
            self.forge_promotions(&cancellation).await
        } else {
            BTreeMap::new()
        };
        let recommended = promotions
            .get(&format!("{minecraft_version}-recommended"))
            .or_else(|| promotions.get(&format!("{minecraft_version}-latest")));
        Ok(builds
            .into_iter()
            .filter(|(game, _)| game == minecraft_version)
            .map(|(_, version)| {
                let stable = match self.flavor.loader_type {
                    LoaderType::Forge => recommended == Some(&version),
                    _ => !version.contains("beta") && !version.contains("alpha"),
                };
                LoaderVersion { version, stable }
            })
            .collect())
    }

    async fn game_versions(&self, cancellation: CancellationToken) -> Result<Vec<String>> {
        let mut seen = BTreeSet::new();
        Ok(self
            .builds(&cancellation)
            .await?
            .into_iter()
            .filter_map(|(game, _)| seen.insert(game.clone()).then_some(game))
            .collect())
    }

    async fn install(
        &self,
        request: &LoaderInstallRequest,
        cancellation: CancellationToken,
    ) -> Result<LoaderLaunchMetadata> {
        let loader_version =
            request
                .loader_version
                .as_deref()
                .ok_or_else(|| DomainError::InvalidInput {
                    field: "loaderVersion",
                    reason: "the loader requires an explicit version".into(),
                })?;
        safe_relative(loader_version)?;
        let id = self.version_id(&request.minecraft_version, loader_version);
        let version_file = self
            .minecraft_root
            .join("versions")
            .join(&id)
            .join(format!("{id}.json"));
        if tokio::fs::try_exists(&version_file)
            .await
            .map_err(io_error)?
            && let Some(state) = self
                .finished_install(
                    &version_file.with_file_name(INSTALL_MARKER),
                    &request.minecraft_version,
                    loader_version,
                )
                .await?
            && let Ok(metadata) = self
                .launch_metadata(
                    &version_file,
                    &request.minecraft_version,
                    &state.libraries,
                    &cancellation,
                )
                .await?
        {
            return Ok(metadata);
        }
        let java = request.java_executable.as_deref().ok_or_else(|| {
            DomainError::Incompatible(format!("Для установки {} нужна Java.", self.flavor.name))
        })?;
        let installer = self
            .download_installer(&request.minecraft_version, loader_version, &cancellation)
            .await?;
        let state = self
            .install_from(java, &installer, &version_file, &cancellation)
            .await?;
        self.launch_metadata(
            &version_file,
            &request.minecraft_version,
            &state.libraries,
            &cancellation,
        )
        .await?
        .map_err(|MissingLibraries| DomainError::IntegrityFailure {
            artifact: id,
            reason: "the installer did not produce all libraries".into(),
        })
    }
}

/// Libraries only the installer can produce are absent; it has to run again.
#[derive(Debug)]
struct MissingLibraries;

#[derive(Debug, Default, Serialize, Deserialize)]
struct InstallMarker {
    finished: bool,
    /// Installer outputs the game needs, relative to the libraries folder with `/` separators.
    #[serde(default)]
    outputs: Vec<String>,
    /// SHA-1 of those outputs where it is known.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    hashes: BTreeMap<String, String>,
    /// Libraries only the installer profile names; the game finds them in the libraries folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    libraries: Vec<VersionLibrary>,
}

#[derive(Debug)]
struct InstallerRun {
    succeeded: bool,
    output: String,
}

/// What an installer downloads and produces, read from its own profile.
#[derive(Debug)]
struct InstallerContents {
    libraries: Vec<VersionLibrary>,
    /// Library paths the installer carries under `maven/`; it unpacks them itself.
    bundled: BTreeSet<String>,
    /// The patched client: the last processor writes it, on every installer version.
    patched: Option<String>,
    /// Other processor outputs the game loads.
    extras: Vec<String>,
    /// SHA-1 the installer itself checks its outputs against.
    hashes: BTreeMap<String, String>,
    runtime_libraries: Vec<VersionLibrary>,
    /// Forge's installer takes `--offline`, which skips its certificate check.
    offline: bool,
}

impl InstallerContents {
    fn outputs(&self) -> impl Iterator<Item = &String> {
        self.patched.iter().chain(&self.extras)
    }
}

async fn installer_contents(installer: &Path) -> Result<InstallerContents> {
    let installer = installer.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&installer).map_err(io_error)?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|error| DomainError::IntegrityFailure {
                artifact: installer.display().to_string(),
                reason: error.to_string(),
            })?;
        let profile: InstallProfile = archive_json(&mut archive, "install_profile.json")?;
        let version: LibraryList = archive_json(
            &mut archive,
            profile
                .json
                .as_deref()
                .unwrap_or("version.json")
                .trim_start_matches('/'),
        )?;
        let bundled = archive
            .file_names()
            .filter_map(|name| name.strip_prefix("maven/"))
            .filter(|name| !name.is_empty() && !name.ends_with('/'))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>();
        // The constants of a class sit in it verbatim. `NeoForge` installers check no certificates.
        let offline = archive_mentions(
            &mut archive,
            "net/minecraftforge/installer/SimpleInstaller.class",
            &["ENABLING OFFLINE MODE", "checkCertificate"],
        );
        let artifact = |key: &str| -> Result<Option<String>> {
            Ok(match profile.data.get(key) {
                Some(value) => data_artifact(&value.client)?.map(|path| slash_path(&path)),
                None => None,
            })
        };
        let patched = artifact("PATCHED")?;
        let extras = RUNTIME_OUTPUTS
            .iter()
            .filter_map(|key| artifact(key).transpose())
            .collect::<Result<Vec<_>>>()?;
        let hashes = checked_output_hashes(&profile);
        let runtime_libraries = runtime_libraries(&profile, &version, &bundled);
        let mut libraries = profile.libraries;
        libraries.extend(version.libraries);
        Ok(InstallerContents {
            libraries,
            bundled,
            patched,
            extras,
            hashes,
            runtime_libraries,
            offline,
        })
    })
    .await
    .map_err(|error| DomainError::Internal(error.to_string()))?
}

/// The SHA-1 the installer itself checks its client outputs against. Other `*_SHA` values in
/// the profile go unchecked, so nothing promises the produced file matches them.
fn checked_output_hashes(profile: &InstallProfile) -> BTreeMap<String, String> {
    profile
        .processors
        .iter()
        .filter(|processor| processor.runs_on_client())
        .flat_map(|processor| &processor.outputs)
        .filter_map(|(output, hash)| {
            let path = data_artifact(profile.value(output)).ok().flatten()?;
            let hash = profile.value(hash).trim_matches('\'');
            validate_hash(hash, 40).ok()?;
            Some((slash_path(&path), hash.to_ascii_lowercase()))
        })
        .collect()
}

/// Libraries only the profile names, apart from the processors' tools: the game finds them in
/// the libraries folder (Forge's fmlcore and universal jar), so the version file omits them.
fn runtime_libraries(
    profile: &InstallProfile,
    version: &LibraryList,
    bundled: &BTreeSet<String>,
) -> Vec<VersionLibrary> {
    let mut known = version
        .libraries
        .iter()
        .map(|library| library.name.as_str())
        .collect::<BTreeSet<_>>();
    for processor in &profile.processors {
        known.insert(&processor.jar);
        known.extend(processor.classpath.iter().map(String::as_str));
        known.extend(
            processor
                .args
                .iter()
                .filter_map(|argument| argument.strip_prefix('[')?.strip_suffix(']')),
        );
    }
    profile
        .libraries
        .iter()
        .filter(|library| !known.contains(library.name.as_str()))
        // Only what an install puts in place: downloaded, or unpacked from the installer.
        .filter(|library| {
            library.url().is_some()
                || library
                    .relative_path()
                    .is_ok_and(|path| bundled.contains(&slash_path(&path)))
        })
        .cloned()
        .collect()
}

/// What the fast path checks once the install is finished: the outputs the game loads that are
/// in place, with the hashes known for them, and the libraries only the profile names.
async fn finished_marker(
    libraries_root: &Path,
    contents: InstallerContents,
    just_installed: bool,
) -> Result<InstallMarker> {
    let mut outputs = Vec::new();
    for output in contents.outputs() {
        // Not every installer version writes each of them on the client.
        if tokio::fs::try_exists(libraries_root.join(output))
            .await
            .map_err(io_error)?
        {
            outputs.push(output.clone());
        }
    }
    let mut hashes = contents.hashes;
    hashes.retain(|output, _| outputs.contains(output));
    // The patched client belongs to this build alone, so right after the run it is the
    // reference. Other builds for the same game version rewrite the shared outputs.
    if just_installed
        && let Some(patched) = contents
            .patched
            .filter(|patched| outputs.contains(patched) && !hashes.contains_key(patched))
    {
        let value = hash_file(&libraries_root.join(&patched), &HashAlgorithm::Sha1).await?;
        hashes.insert(patched, value);
    }
    Ok(InstallMarker {
        finished: true,
        outputs,
        hashes,
        libraries: contents.runtime_libraries,
    })
}

/// Whether a file in the installer contains all these strings.
fn archive_mentions(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
    needles: &[&str],
) -> bool {
    let Ok(entry) = archive.by_name(name) else {
        return false;
    };
    let mut bytes = Vec::new();
    if entry
        .take(MAX_METADATA_BYTES as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return false;
    }
    needles.iter().all(|needle| {
        bytes
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    })
}

fn archive_json<T: DeserializeOwned>(
    archive: &mut zip::ZipArchive<std::fs::File>,
    name: &str,
) -> Result<T> {
    let damaged = |reason: String| DomainError::IntegrityFailure {
        artifact: format!("installer {name}"),
        reason,
    };
    let entry = archive
        .by_name(name)
        .map_err(|error| damaged(error.to_string()))?;
    let mut bytes = Vec::new();
    entry
        .take(MAX_METADATA_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > MAX_METADATA_BYTES {
        return Err(damaged("file exceeds the safety limit".into()));
    }
    serde_json::from_slice(&bytes).map_err(|error| damaged(error.to_string()))
}

/// `[net.minecraftforge:forge:1.20.1-47.4.28:client]` names a file in the libraries folder;
/// quoted literals and paths inside the installer do not.
fn data_artifact(value: &str) -> Result<Option<PathBuf>> {
    let Some(coordinate) = value
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
    else {
        return Ok(None);
    };
    let (coordinate, extension) = coordinate.split_once('@').unwrap_or((coordinate, "jar"));
    Ok(Some(maven_path(coordinate)?.with_extension(extension)))
}

fn slash_path(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

async fn outputs_intact(
    libraries_root: &Path,
    outputs: &[String],
    hashes: &BTreeMap<String, String>,
) -> Result<bool> {
    for output in outputs {
        let Ok(relative) = safe_relative(output) else {
            return Ok(false);
        };
        let path = libraries_root.join(relative);
        if !tokio::fs::try_exists(&path).await.map_err(io_error)? {
            return Ok(false);
        }
        if let Some(value) = hashes.get(output)
            && !verify_file(
                &path,
                &ExpectedHash {
                    algorithm: HashAlgorithm::Sha1,
                    value: value.clone(),
                },
            )
            .await?
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Size and time of each output: a run that rewrote one may have left it half-written.
async fn output_stamps(
    libraries_root: &Path,
    outputs: impl Iterator<Item = &String>,
) -> Vec<Option<(u64, Option<SystemTime>)>> {
    let mut stamps = Vec::new();
    for output in outputs {
        let metadata = tokio::fs::metadata(libraries_root.join(output)).await.ok();
        stamps.push(metadata.map(|metadata| (metadata.len(), metadata.modified().ok())));
    }
    stamps
}

async fn retry_pause(pause: Duration, cancellation: &CancellationToken) -> Result<()> {
    tokio::select! {
        biased;
        () = cancellation.cancelled() => Err(DomainError::Conflict("loader installation cancelled".into())),
        () = tokio::time::sleep(pause) => Ok(()),
    }
}

async fn write_marker(path: &Path, marker: &InstallMarker) -> Result<()> {
    let bytes =
        serde_json::to_vec(marker).map_err(|error| DomainError::Internal(error.to_string()))?;
    tokio::fs::write(path, bytes).await.map_err(io_error)
}

/// A library without a download link is unpacked by the installer; its hash still applies.
async fn produced_library_intact(library: &VersionLibrary, path: &Path) -> Result<bool> {
    if !tokio::fs::try_exists(path).await.map_err(io_error)? {
        return Ok(false);
    }
    match library
        .artifact()
        .and_then(|artifact| artifact.sha1.clone())
    {
        Some(value) => {
            verify_file(
                path,
                &ExpectedHash {
                    algorithm: HashAlgorithm::Sha1,
                    value,
                },
            )
            .await
        }
        None => Ok(true),
    }
}

async fn read_all(stream: Option<impl AsyncRead + Unpin>) -> Vec<u8> {
    let mut output = Vec::new();
    if let Some(mut stream) = stream {
        let _ = stream.read_to_end(&mut output).await;
    }
    output
}

fn output_tail(output: &str) -> String {
    let lines = output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    lines[lines.len().saturating_sub(OUTPUT_TAIL_LINES)..].join("\n")
}

/// Java rejected a certificate or the TLS handshake broke off; the installer's own
/// certificate check reports this, or the stack trace of a download does.
fn certificate_trouble(output: &str) -> bool {
    let output = output.to_ascii_lowercase();
    [
        "failed to validate certificates",
        "pkix path",
        "certification path",
        "sslhandshakeexception",
        "sslexception",
        "ssl exception",
    ]
    .iter()
    .any(|marker| output.contains(marker))
}

fn download_trouble(output: &str) -> bool {
    let output = output.to_ascii_lowercase();
    [
        "failed to establish connection",
        "failed to download",
        "unknownhostexception",
        "sockettimeoutexception",
        "connectexception",
        "connection reset",
        // `SocketException: Software caused connection abort` and the like.
        "socketexception",
    ]
    .iter()
    .any(|marker| output.contains(marker))
}

/// Forge 1.13+ ships the installer that can install a client without a window.
fn modern_forge(minecraft_version: &str) -> bool {
    let mut parts = minecraft_version.split('.');
    match (
        parts.next(),
        parts.next().and_then(|minor| minor.parse::<u32>().ok()),
    ) {
        (Some("1"), Some(minor)) => minor >= 13,
        (Some(major), _) => major.parse::<u32>().is_ok_and(|major| major > 1),
        _ => false,
    }
}

/// `21.1.77` → `1.21.1`, `20.4.237` → `1.20.4`, `21.0.167` → `1.21`; `26.1.0.4` → `26.1`.
fn neoforge_minecraft(version: &str) -> Option<String> {
    let numbers = version
        .split(['-', '+'])
        .next()?
        .split('.')
        .map(str::parse::<u32>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .ok()?;
    match numbers.as_slice() {
        [major, minor, ..] if *major < 26 => Some(if *minor == 0 {
            format!("1.{major}")
        } else {
            format!("1.{major}.{minor}")
        }),
        [major, minor, patch, _] => Some(if *patch == 0 {
            format!("{major}.{minor}")
        } else {
            format!("{major}.{minor}.{patch}")
        }),
        _ => None,
    }
}

fn maven_versions(xml: &str) -> Vec<String> {
    xml.split("<version>")
        .skip(1)
        .filter_map(|part| {
            part.split_once("</version>")
                .map(|(version, _)| version.trim().to_owned())
        })
        .filter(|version| !version.is_empty())
        .collect()
}

fn plain_arguments(arguments: &[serde_json::Value]) -> impl Iterator<Item = &str> {
    // Rule-based entries target other platforms or features; Forge keeps its own as plain strings.
    arguments.iter().filter_map(serde_json::Value::as_str)
}

pub(crate) fn safe_relative(path: &str) -> Result<PathBuf> {
    let relative = PathBuf::from(path);
    if relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        && !path.is_empty()
    {
        Ok(relative)
    } else {
        Err(DomainError::IntegrityFailure {
            artifact: path.into(),
            reason: "library path must stay inside the libraries folder".into(),
        })
    }
}

#[allow(clippy::needless_pass_by_value)] // Shaped for `map_err`.
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[derive(Debug, Deserialize)]
struct NeoForgeVersions {
    versions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct ForgePromotions {
    promos: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionFile {
    id: String,
    inherits_from: String,
    main_class: String,
    #[serde(default)]
    arguments: VersionArguments,
    #[serde(default)]
    libraries: Vec<VersionLibrary>,
}

#[derive(Debug, Default, Deserialize)]
struct VersionArguments {
    #[serde(default)]
    game: Vec<serde_json::Value>,
    #[serde(default)]
    jvm: Vec<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VersionLibrary {
    name: String,
    #[serde(default)]
    downloads: Option<LibraryDownloads>,
}

impl VersionLibrary {
    fn url(&self) -> Option<&str> {
        self.artifact()
            .and_then(|artifact| artifact.url.as_deref())
            .filter(|url| !url.is_empty())
    }

    fn artifact(&self) -> Option<&LibraryArtifact> {
        self.downloads
            .as_ref()
            .and_then(|downloads| downloads.artifact.as_ref())
    }

    fn relative_path(&self) -> Result<PathBuf> {
        match self
            .artifact()
            .and_then(|artifact| artifact.path.as_deref())
        {
            Some(path) => safe_relative(path),
            None => maven_path(self.name.split('@').next().unwrap_or_default()),
        }
    }

    /// Libraries published with a link; the installer produces the others itself.
    fn request(&self, destination: &Path) -> Result<Option<DownloadRequest>> {
        let (Some(artifact), Some(url)) = (self.artifact(), self.url()) else {
            return Ok(None);
        };
        Ok(Some(DownloadRequest {
            url: Url::parse(url).map_err(|error| DomainError::IntegrityFailure {
                artifact: self.name.clone(),
                reason: error.to_string(),
            })?,
            destination: destination.to_path_buf(),
            expected_size: artifact.size,
            expected_hash: artifact.sha1.clone().map(|value| ExpectedHash {
                algorithm: HashAlgorithm::Sha1,
                value,
            }),
            headers: BTreeMap::new(),
            sensitive_header_names: Vec::new(),
        }))
    }
}

/// `install_profile.json` of a 1.13+ installer.
#[derive(Debug, Deserialize)]
struct InstallProfile {
    /// The version file inside the installer, `/version.json`.
    #[serde(default)]
    json: Option<String>,
    #[serde(default)]
    data: BTreeMap<String, ProfileValue>,
    #[serde(default)]
    libraries: Vec<VersionLibrary>,
    #[serde(default)]
    processors: Vec<Processor>,
}

impl InstallProfile {
    /// `{PATCHED}` stands for the client value of that data entry; anything else for itself.
    fn value<'a>(&'a self, value: &'a str) -> &'a str {
        value
            .strip_prefix('{')
            .and_then(|key| key.strip_suffix('}'))
            .and_then(|key| self.data.get(key))
            .map_or(value, |data| data.client.as_str())
    }
}

#[derive(Debug, Deserialize)]
struct ProfileValue {
    #[serde(default)]
    client: String,
}

#[derive(Debug, Deserialize)]
struct Processor {
    #[serde(default)]
    jar: String,
    #[serde(default)]
    classpath: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
    /// Absent means both sides.
    #[serde(default)]
    sides: Option<Vec<String>>,
    /// Output file → its SHA-1, which the installer checks after the processor runs.
    #[serde(default)]
    outputs: BTreeMap<String, String>,
}

impl Processor {
    fn runs_on_client(&self) -> bool {
        self.sides
            .as_ref()
            .is_none_or(|sides| sides.iter().any(|side| side == "client"))
    }
}

#[derive(Debug, Deserialize)]
struct LibraryList {
    #[serde(default)]
    libraries: Vec<VersionLibrary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LibraryDownloads {
    #[serde(default)]
    artifact: Option<LibraryArtifact>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LibraryArtifact {
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    size: Option<u64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_builds_map_to_minecraft_versions() {
        assert_eq!(neoforge_minecraft("21.1.77").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_minecraft("21.0.167").as_deref(), Some("1.21"));
        assert_eq!(
            neoforge_minecraft("20.4.237-beta").as_deref(),
            Some("1.20.4")
        );
        assert_eq!(neoforge_minecraft("26.1.0.4-beta").as_deref(), Some("26.1"));
        assert_eq!(neoforge_minecraft("garbage"), None);
    }

    #[test]
    fn versions_compare_by_numbers() {
        assert!(version_numbers("47.4.28") > version_numbers("47.4.9"));
        assert!(version_numbers("1.21") > version_numbers("1.20.6"));
        assert!(version_numbers("26.3") > version_numbers("1.21.11"));
    }

    #[test]
    fn only_modern_forge_is_offered() {
        assert!(modern_forge("1.20.1"));
        assert!(modern_forge("1.13.2"));
        assert!(!modern_forge("1.12.2"));
        assert!(modern_forge("26.1"));
    }

    #[test]
    fn reads_maven_metadata_versions() {
        let xml = "<metadata><versioning><versions><version>1.20.1-47.2.0</version><version>1.20.1-47.3.0</version></versions></versioning></metadata>";
        assert_eq!(maven_versions(xml), ["1.20.1-47.2.0", "1.20.1-47.3.0"]);
    }

    #[test]
    fn library_paths_cannot_escape() {
        assert!(safe_relative("net/minecraftforge/forge/1/forge-1.jar").is_ok());
        assert!(safe_relative("../escape.jar").is_err());
        assert!(safe_relative("C:/escape.jar").is_err());
    }

    #[tokio::test]
    async fn installed_version_file_becomes_launch_metadata() {
        struct NoDownloads;
        #[async_trait]
        impl DownloadManager for NoDownloads {
            async fn download(&self, _: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
                unreachable!()
            }
        }
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let library =
            root.join("libraries/cpw/mods/bootstraplauncher/1.1.2/bootstraplauncher-1.1.2.jar");
        tokio::fs::create_dir_all(library.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(&library, b"jar").await.unwrap();
        let file = root.join("versions/1.20.1-forge-47.3.0/1.20.1-forge-47.3.0.json");
        tokio::fs::create_dir_all(file.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(
            &file,
            r#"{"id":"1.20.1-forge-47.3.0","inheritsFrom":"1.20.1","mainClass":"cpw.mods.bootstraplauncher.BootstrapLauncher",
               "arguments":{"game":["--launchTarget","forgeclient"],"jvm":["-DignoreList=forge-,${version_name}.jar","-p","${library_directory}/a.jar${classpath_separator}${library_directory}/b.jar",{"rules":[],"value":"-Xss1M"}]},
               "libraries":[{"name":"cpw.mods:bootstraplauncher:1.1.2","downloads":{"artifact":{"path":"cpw/mods/bootstraplauncher/1.1.2/bootstraplauncher-1.1.2.jar","url":"","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3}}}]}"#,
        )
        .await
        .unwrap();
        let provider = ForgeLoaderProvider::forge(Arc::new(NoDownloads), root.clone()).unwrap();
        let metadata = provider
            .launch_metadata(&file, "1.20.1", &[], &CancellationToken::new())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            metadata.main_class.as_deref(),
            Some("cpw.mods.bootstraplauncher.BootstrapLauncher")
        );
        assert_eq!(metadata.libraries, [library]);
        assert_eq!(metadata.game_args, ["--launchTarget", "forgeclient"]);
        assert_eq!(metadata.jvm_args[0], "-DignoreList=forge-,1.20.1.jar");
        assert!(!metadata.jvm_args[2].contains("${"));
        assert_eq!(metadata.jvm_args.len(), 3);
    }

    #[derive(Default)]
    struct RecordingDownloads(std::sync::Mutex<Vec<DownloadRequest>>);

    #[async_trait]
    impl DownloadManager for RecordingDownloads {
        async fn download(
            &self,
            request: &DownloadRequest,
            _: CancellationToken,
        ) -> Result<PathBuf> {
            self.0.lock().unwrap().push(request.clone());
            Ok(request.destination.clone())
        }
    }

    const PATCHED: &str = "net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-client.jar";

    fn version_file(root: &Path) -> PathBuf {
        root.join("versions/1.20.1-forge-47.3.0/1.20.1-forge-47.3.0.json")
    }

    async fn write_file(path: &Path, contents: &[u8]) {
        tokio::fs::create_dir_all(path.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(path, contents).await.unwrap();
    }

    async fn write_version_file(root: &Path, libraries: &str) -> PathBuf {
        let file = version_file(root);
        write_file(
            &file,
            format!(
                r#"{{"id":"1.20.1-forge-47.3.0","inheritsFrom":"1.20.1","mainClass":"cpw.mods.bootstraplauncher.BootstrapLauncher","libraries":[{libraries}]}}"#
            )
            .as_bytes(),
        )
        .await;
        file
    }

    fn install_request() -> LoaderInstallRequest {
        LoaderInstallRequest {
            minecraft_version: "1.20.1".into(),
            loader_version: Some("47.3.0".into()),
            instance_directory: PathBuf::from("unused"),
            // Without Java a needed installer run fails at once, so tests see the decision.
            java_executable: None,
        }
    }

    fn needs_installer(result: &Result<LoaderLaunchMetadata>) -> bool {
        matches!(result, Err(DomainError::Incompatible(message)) if message.contains("нужна Java"))
    }

    #[tokio::test]
    async fn present_libraries_are_checked_by_hash() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let library = root.join("libraries/net/minecraftforge/fmlloader/1/fmlloader-1.jar");
        write_file(&library, b"truncated").await;
        let file = write_version_file(
            &root,
            r#"{"name":"net.minecraftforge:fmlloader:1","downloads":{"artifact":{"path":"net/minecraftforge/fmlloader/1/fmlloader-1.jar","url":"https://maven.minecraftforge.net/net/minecraftforge/fmlloader/1/fmlloader-1.jar","sha1":"0123456789abcdef0123456789abcdef01234567","size":5}}}"#,
        )
        .await;
        let downloads = Arc::new(RecordingDownloads::default());
        let provider = ForgeLoaderProvider::forge(downloads.clone(), root).unwrap();
        provider
            .launch_metadata(&file, "1.20.1", &[], &CancellationToken::new())
            .await
            .unwrap()
            .unwrap();
        let requests = downloads.0.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].destination, library);
        assert_eq!(
            requests[0].expected_hash.as_ref().unwrap().value,
            "0123456789abcdef0123456789abcdef01234567"
        );
    }

    #[tokio::test]
    async fn damaged_library_from_the_installer_needs_another_run() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        write_file(
            &root
                .join("libraries/net/minecraftforge/forge/1.16.5-36.2.34/forge-1.16.5-36.2.34.jar"),
            b"damaged",
        )
        .await;
        let file = write_version_file(
            &root,
            r#"{"name":"net.minecraftforge:forge:1.16.5-36.2.34","downloads":{"artifact":{"path":"net/minecraftforge/forge/1.16.5-36.2.34/forge-1.16.5-36.2.34.jar","url":"","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3}}}"#,
        )
        .await;
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root).unwrap();
        assert!(
            provider
                .launch_metadata(&file, "1.20.1", &[], &CancellationToken::new())
                .await
                .unwrap()
                .is_err()
        );
    }

    #[tokio::test]
    async fn version_file_alone_is_not_an_install() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let file = write_version_file(&root, "").await;
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let request = install_request();
        assert!(needs_installer(
            &provider.install(&request, CancellationToken::new()).await
        ));

        // Installed before the marker existed: the patched client proves the run finished.
        write_file(&root.join("libraries").join(PATCHED), b"jar").await;
        provider
            .install(&request, CancellationToken::new())
            .await
            .unwrap();
        let marker: InstallMarker = serde_json::from_slice(
            &tokio::fs::read(file.with_file_name(INSTALL_MARKER))
                .await
                .unwrap(),
        )
        .unwrap();
        assert!(marker.finished);
        assert_eq!(marker.outputs, [PATCHED]);
    }

    #[tokio::test]
    async fn marker_must_be_finished_and_its_outputs_present() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let file = write_version_file(&root, "").await;
        write_file(&root.join("libraries").join(PATCHED), b"jar").await;
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let request = install_request();
        let marker = file.with_file_name(INSTALL_MARKER);
        for (state, reruns) in [
            (
                format!(r#"{{"finished":false,"outputs":["{PATCHED}"]}}"#),
                true,
            ),
            (
                r#"{"finished":true,"outputs":["net/gone/1/gone-1.jar"]}"#.into(),
                true,
            ),
            ("garbage".into(), true),
            (
                format!(r#"{{"finished":true,"outputs":["{PATCHED}"]}}"#),
                false,
            ),
            // Zeroed or truncated by an antivirus: the file is there, its hash is not.
            (
                format!(
                    r#"{{"finished":true,"outputs":["{PATCHED}"],"hashes":{{"{PATCHED}":"0123456789abcdef0123456789abcdef01234567"}}}}"#
                ),
                true,
            ),
            (
                format!(
                    r#"{{"finished":true,"outputs":["{PATCHED}"],"hashes":{{"{PATCHED}":"f92e777f4341930bad9b2422283c4680d00dbc06"}}}}"#
                ),
                false,
            ),
        ] {
            tokio::fs::write(&marker, &state).await.unwrap();
            let result = provider.install(&request, CancellationToken::new()).await;
            assert_eq!(needs_installer(&result), reruns, "{state}");
        }
    }

    #[tokio::test]
    async fn neoforge_install_older_than_the_marker_keeps_working() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let file = root.join("versions/neoforge-21.11.48/neoforge-21.11.48.json");
        write_file(
            &file,
            br#"{"id":"neoforge-21.11.48","inheritsFrom":"1.21.11","mainClass":"net.neoforged.fml.startup.Client","libraries":[]}"#,
        )
        .await;
        // Since the 21.10 betas `data.PATCHED` names this, not `neoforge:<v>:client`.
        let patched =
            "net/neoforged/minecraft-client-patched/21.11.48/minecraft-client-patched-21.11.48.jar";
        write_file(&root.join("libraries").join(patched), b"jar").await;
        let provider =
            ForgeLoaderProvider::neoforge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let request = LoaderInstallRequest {
            minecraft_version: "1.21.11".into(),
            loader_version: Some("21.11.48".into()),
            instance_directory: PathBuf::from("unused"),
            java_executable: None,
        };
        provider
            .install(&request, CancellationToken::new())
            .await
            .unwrap();
        let marker: InstallMarker =
            serde_json::from_slice(&std::fs::read(file.with_file_name(INSTALL_MARKER)).unwrap())
                .unwrap();
        assert!(marker.finished);
        assert_eq!(marker.outputs, [patched]);
    }

    const EXTRA: &str =
        "net/minecraft/client/1.20.1-20230612.114412/client-1.20.1-20230612.114412-extra.jar";
    const FMLCORE: &str = "net/minecraftforge/fmlcore/1.20.1-47.3.0/fmlcore-1.20.1-47.3.0.jar";
    const MCLANGUAGE: &str =
        "net/minecraftforge/mclanguage/1.20.1-47.3.0/mclanguage-1.20.1-47.3.0.jar";

    #[tokio::test]
    async fn finished_marker_checks_files_the_game_loads_by_itself() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let libraries = root.join("libraries");
        let file = write_version_file(&root, "").await;
        write_file(&libraries.join(PATCHED), b"jar").await;
        write_file(&libraries.join(EXTRA), b"extra").await;
        write_file(&libraries.join(FMLCORE), b"jar").await;
        let downloads = Arc::new(RecordingDownloads::default());
        let provider = ForgeLoaderProvider::forge(downloads.clone(), root.clone()).unwrap();
        let request = install_request();
        tokio::fs::write(
            file.with_file_name(INSTALL_MARKER),
            format!(
                r#"{{"finished":true,"outputs":["{PATCHED}","{EXTRA}"],"hashes":{{"{EXTRA}":"b43c4b82570e182eb1c74072896167113d2c7345"}},
                    "libraries":[{{"name":"net.minecraftforge:fmlcore:1.20.1-47.3.0","downloads":{{"artifact":{{"path":"{FMLCORE}","url":"","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06"}}}}}},
                                 {{"name":"net.minecraftforge:mclanguage:1.20.1-47.3.0","downloads":{{"artifact":{{"path":"{MCLANGUAGE}","url":"https://maven.minecraftforge.net/{MCLANGUAGE}","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06"}}}}}}]}}"#
            ),
        )
        .await
        .unwrap();
        let metadata = provider
            .install(&request, CancellationToken::new())
            .await
            .unwrap();
        // Found in the libraries folder, not on the class path; linked ones go to downloads.
        assert_eq!(metadata.libraries.len(), 0);
        let requests = downloads.0.lock().unwrap().clone();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].destination, libraries.join(MCLANGUAGE));

        write_file(&libraries.join(FMLCORE), b"").await;
        assert!(needs_installer(
            &provider.install(&request, CancellationToken::new()).await
        ));
        write_file(&libraries.join(FMLCORE), b"jar").await;
        write_file(&libraries.join(EXTRA), b"").await;
        assert!(needs_installer(
            &provider.install(&request, CancellationToken::new()).await
        ));
    }

    #[tokio::test]
    async fn install_older_than_the_marker_is_read_from_its_kept_installer() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let libraries = root.join("libraries");
        let file = write_version_file(&root, "").await;
        installer_jar(&root.join("installers/forge-1.20.1-47.3.0-installer.jar"));
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let request = install_request();
        assert!(needs_installer(
            &provider.install(&request, CancellationToken::new()).await
        ));

        write_file(&libraries.join(PATCHED), b"jar").await;
        write_file(&libraries.join(EXTRA), b"extra").await;
        provider
            .install(&request, CancellationToken::new())
            .await
            .unwrap();
        let marker: InstallMarker =
            serde_json::from_slice(&std::fs::read(file.with_file_name(INSTALL_MARKER)).unwrap())
                .unwrap();
        assert_eq!(marker.outputs, [PATCHED, EXTRA]);
        // Only what the installer checks itself; no hash is made up for an older install.
        assert_eq!(
            marker.hashes,
            BTreeMap::from([(EXTRA.to_owned(), EXTRA_SHA.to_owned())])
        );
        let names = marker
            .libraries
            .iter()
            .map(|library| library.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "net.minecraftforge:fmlcore:1.20.1-47.3.0",
                "net.minecraftforge:mclanguage:1.20.1-47.3.0"
            ]
        );
    }

    /// sha1 of `extra`.
    const EXTRA_SHA: &str = "b43c4b82570e182eb1c74072896167113d2c7345";

    fn installer_jar(path: &Path) {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file("install_profile.json", options).unwrap();
        zip.write_all(br#"{"spec":1,"version":"1.20.1-forge-47.3.0","json":"/version.json",
            "data":{"PATCHED":{"client":"[net.minecraftforge:forge:1.20.1-47.3.0:client]","server":"[net.minecraftforge:forge:1.20.1-47.3.0:server]"},
                    "PATCHED_SHA":{"client":"'0123'","server":"'4567'"},"BINPATCH":{"client":"/data/client.lzma","server":"/data/server.lzma"},
                    "MC_EXTRA":{"client":"[net.minecraft:client:1.20.1-20230612.114412:extra]","server":"[net.minecraft:server:1.20.1-20230612.114412:extra]"},
                    "MC_EXTRA_SHA":{"client":"'b43c4b82570e182eb1c74072896167113d2c7345'","server":"'0000'"}},
            "processors":[{"jar":"net.minecraftforge:jarsplitter:1.1.4","classpath":["net.sf.jopt-simple:jopt-simple:6.0-alpha-3"],
                           "args":["--input","{MINECRAFT_JAR}","--extra","{MC_EXTRA}"],"outputs":{"{MC_EXTRA}":"{MC_EXTRA_SHA}"}},
                          {"sides":["server"],"jar":"net.minecraftforge:installertools:1.4.1","args":["--output","{PATCHED}"],
                           "outputs":{"{PATCHED}":"'dddddddddddddddddddddddddddddddddddddddd'"}},
                          {"jar":"net.minecraftforge:binarypatcher:1.1.1","classpath":["org.ow2.asm:asm:9.5"],"args":["--output","{PATCHED}"]}],
            "libraries":[{"name":"net.minecraftforge:binarypatcher:1.1.1","downloads":{"artifact":{"path":"net/minecraftforge/binarypatcher/1.1.1/binarypatcher-1.1.1.jar","url":"https://maven.minecraftforge.net/net/minecraftforge/binarypatcher/1.1.1/binarypatcher-1.1.1.jar","sha1":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","size":1}}},
                         {"name":"org.ow2.asm:asm:9.5","downloads":{"artifact":{"path":"org/ow2/asm/asm/9.5/asm-9.5.jar","url":"https://maven.minecraftforge.net/org/ow2/asm/asm/9.5/asm-9.5.jar","sha1":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","size":1}}},
                         {"name":"net.minecraftforge:fmlcore:1.20.1-47.3.0","downloads":{"artifact":{"path":"net/minecraftforge/fmlcore/1.20.1-47.3.0/fmlcore-1.20.1-47.3.0.jar","url":"https://maven.minecraftforge.net/net/minecraftforge/fmlcore/1.20.1-47.3.0/fmlcore-1.20.1-47.3.0.jar","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3}}},
                         {"name":"net.minecraftforge:mclanguage:1.20.1-47.3.0","downloads":{"artifact":{"path":"net/minecraftforge/mclanguage/1.20.1-47.3.0/mclanguage-1.20.1-47.3.0.jar","url":"https://maven.minecraftforge.net/net/minecraftforge/mclanguage/1.20.1-47.3.0/mclanguage-1.20.1-47.3.0.jar","sha1":"f92e777f4341930bad9b2422283c4680d00dbc06","size":3}}},
                         {"name":"net.minecraftforge:gone:1","downloads":{"artifact":{"path":"net/minecraftforge/gone/1/gone-1.jar","url":"","sha1":"eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee","size":1}}}]}"#).unwrap();
        zip.start_file("version.json", options).unwrap();
        zip.write_all(br#"{"id":"1.20.1-forge-47.3.0","libraries":[
            {"name":"org.ow2.asm:asm:9.5","downloads":{"artifact":{"path":"org/ow2/asm/asm/9.5/asm-9.5.jar","url":"https://maven.minecraftforge.net/org/ow2/asm/asm/9.5/asm-9.5.jar","sha1":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","size":1}}},
            {"name":"net.minecraftforge:forge:1.20.1-47.3.0:universal","downloads":{"artifact":{"path":"net/minecraftforge/forge/1.20.1-47.3.0/forge-1.20.1-47.3.0-universal.jar","url":"","sha1":"cccccccccccccccccccccccccccccccccccccccc","size":1}}}]}"#).unwrap();
        zip.add_directory("maven/", options).unwrap();
        zip.start_file(
            "maven/net/minecraftforge/fmlcore/1.20.1-47.3.0/fmlcore-1.20.1-47.3.0.jar",
            options,
        )
        .unwrap();
        zip.write_all(b"jar").unwrap();
        zip.start_file(
            "net/minecraftforge/installer/SimpleInstaller.class",
            options,
        )
        .unwrap();
        zip.write_all(b"\x01\x00\x15ENABLING OFFLINE MODE\x01\x00\x10checkCertificate")
            .unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, zip.finish().unwrap().into_inner()).unwrap();
    }

    #[tokio::test]
    async fn installer_profile_names_its_libraries_and_outputs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let contents = installer_contents(&installer).await.unwrap();
        assert_eq!(contents.patched.as_deref(), Some(PATCHED));
        assert_eq!(contents.extras, [EXTRA]);
        // `PATCHED_SHA` goes unchecked by this installer, and the server's processor does not run.
        assert_eq!(
            contents.hashes,
            BTreeMap::from([(EXTRA.to_owned(), EXTRA_SHA.to_owned())])
        );
        assert_eq!(contents.libraries.len(), 7);
        assert_eq!(contents.bundled, BTreeSet::from([FMLCORE.to_owned()]));
        assert!(contents.offline);
        // Tools and libraries of the version file are not loaded from the folder; nor is a
        // linkless one the installer cannot unpack.
        let runtime = contents
            .runtime_libraries
            .iter()
            .map(|library| library.name.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            runtime,
            [
                "net.minecraftforge:fmlcore:1.20.1-47.3.0",
                "net.minecraftforge:mclanguage:1.20.1-47.3.0"
            ]
        );

        let downloads = Arc::new(RecordingDownloads::default());
        let provider = ForgeLoaderProvider::forge(downloads.clone(), root.clone()).unwrap();
        provider
            .download_libraries(
                &contents.libraries,
                &contents.bundled,
                &CancellationToken::new(),
            )
            .await
            .unwrap();
        // Shared entries are fetched once; the installer unpacks the linkless and bundled ones.
        let mut destinations = downloads
            .0
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.destination.clone())
            .collect::<Vec<_>>();
        destinations.sort();
        assert_eq!(
            destinations,
            [
                root.join(
                    "libraries/net/minecraftforge/binarypatcher/1.1.1/binarypatcher-1.1.1.jar"
                ),
                root.join("libraries").join(MCLANGUAGE),
                root.join("libraries/org/ow2/asm/asm/9.5/asm-9.5.jar"),
            ]
        );
    }

    #[test]
    fn neoforge_installer_has_no_offline_certificate_skip() {
        use std::io::Write as _;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("neoforge-installer.jar");
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(
            "net/minecraftforge/installer/SimpleInstaller.class",
            options,
        )
        .unwrap();
        zip.write_all(b"ENABLING OFFLINE MODE").unwrap();
        std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let class = "net/minecraftforge/installer/SimpleInstaller.class";
        assert!(archive_mentions(&mut archive, class, &["OFFLINE"]));
        assert!(!archive_mentions(
            &mut archive,
            class,
            &["ENABLING OFFLINE MODE", "checkCertificate"]
        ));
        assert!(!archive_mentions(&mut archive, "missing.class", &[]));
    }

    #[tokio::test]
    async fn retry_pause_ends_on_cancellation() {
        let cancellation = CancellationToken::new();
        retry_pause(Duration::ZERO, &cancellation).await.unwrap();
        cancellation.cancel();
        assert!(matches!(
            retry_pause(Duration::from_secs(3600), &cancellation).await,
            Err(DomainError::Conflict(_))
        ));
    }

    #[test]
    fn profile_data_names_artifacts() {
        assert_eq!(
            data_artifact("[net.neoforged:neoforge:21.1.200:client]").unwrap(),
            Some(PathBuf::from(
                "net/neoforged/neoforge/21.1.200/neoforge-21.1.200-client.jar"
            ))
        );
        assert_eq!(
            data_artifact("[net.minecraft:client:1.20.1-20230612.114412:mappings@txt]").unwrap(),
            Some(PathBuf::from(
                "net/minecraft/client/1.20.1-20230612.114412/client-1.20.1-20230612.114412-mappings.txt"
            ))
        );
        assert_eq!(data_artifact("'6b7afd53'").unwrap(), None);
        assert_eq!(data_artifact("/data/client.lzma").unwrap(), None);
        assert!(data_artifact("[../escape:x:1]").is_err());
    }

    #[test]
    fn installer_failures_name_their_cause() {
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), "unused".into())
                .unwrap();
        let failure = |output: &str, succeeded| {
            provider.installer_failure(&InstallerRun {
                succeeded,
                output: output.into(),
            })
        };
        assert!(matches!(
            failure("Failed to validate certificates for https://files.minecraftforge.net/\nIf installation fails, try updating your Java!", true),
            DomainError::ExternalServiceUnavailable(message) if message.contains("защищённое соединение") && message.contains("If installation fails")
        ));
        assert!(matches!(
            failure("javax.net.ssl.SSLHandshakeException: PKIX path building failed", false),
            DomainError::ExternalServiceUnavailable(message) if message.contains("защищённое соединение")
        ));
        assert!(matches!(
            failure("Failed to establish connection to https://maven.minecraftforge.net/x.jar\nThese libraries failed to download. Try again.", false),
            DomainError::ExternalServiceUnavailable(message) if message.contains("не смог скачать")
        ));
        assert!(matches!(
            failure("Failed to run processor: java.net.SocketException: Software caused connection abort: recv failed", false),
            DomainError::ExternalServiceUnavailable(message) if message.contains("не смог скачать")
        ));
        assert!(matches!(
            failure("Processor failed", false),
            DomainError::Incompatible(message) if message.contains("завершился с ошибкой")
        ));
        assert!(matches!(
            failure("", true),
            DomainError::Incompatible(message) if message.contains("не установил")
        ));
    }

    /// Stands in for `java`: logs its arguments, then runs the batch `body`.
    #[cfg(windows)]
    fn fake_java_script(directory: &Path, body: &str) -> PathBuf {
        let script = format!(
            "@echo off\r\n>>\"{}\" echo %*\r\n{body}",
            directory.join("runs.log").display()
        );
        let java = directory.join("java.cmd");
        std::fs::write(&java, script).unwrap();
        java
    }

    /// Stands in for `java`: logs its arguments, leaves the files and prints the message.
    #[cfg(windows)]
    fn fake_java(directory: &Path, files: &[PathBuf], message: &str, code: u8) -> PathBuf {
        use std::fmt::Write as _;
        let mut body = String::new();
        for file in files {
            let _ = write!(
                body,
                "mkdir \"{}\" 2>nul\r\n>\"{}\" echo {{}}\r\n",
                file.parent().unwrap().display(),
                file.display()
            );
        }
        let _ = write!(body, "echo {message}\r\nexit /b {code}\r\n");
        fake_java_script(directory, &body)
    }

    #[cfg(windows)]
    fn installer_runs(root: &Path) -> Vec<String> {
        std::fs::read_to_string(root.join("runs.log"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn failed_installer_run_leaves_no_version_file() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        let java = fake_java(&root, std::slice::from_ref(&file), "Processor failed", 1);
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let error = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, DomainError::Incompatible(ref message) if message.contains("Processor failed")),
            "{error}"
        );
        assert!(!file.exists());
        assert!(!file.with_file_name(INSTALL_MARKER).exists());
        assert_eq!(installer_runs(&root).len(), 1);
    }

    const OLD_VERSION: &str = r#"{"id":"old"}"#;

    #[cfg(windows)]
    #[tokio::test]
    async fn certificate_failure_is_retried_with_windows_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        // Left from an earlier install, these must not pass for the output of this run.
        let file = version_file(&root);
        write_file(&file, OLD_VERSION.as_bytes()).await;
        write_file(&root.join("libraries").join(PATCHED), b"jar").await;
        // The installer exits with 0 after a failed certificate check and installs nothing.
        let java = fake_java(
            &root,
            &[],
            "Failed to validate certificates for https://files.minecraftforge.net/",
            0,
        );
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let error = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, DomainError::ExternalServiceUnavailable(ref message) if message.contains("защищённое соединение")),
            "{error}"
        );
        // Nothing was rewritten, so the version stays as it was.
        assert_eq!(std::fs::read_to_string(&file).unwrap(), OLD_VERSION);
        assert!(!file.with_file_name(INSTALL_MARKER).exists());
        assert!(!file.with_file_name(VERSION_BACKUP).exists());
        let runs = installer_runs(&root);
        assert_eq!(runs.len(), 1 + INSTALLER_RETRY_PAUSES.len());
        assert!(!runs[0].contains("Windows-ROOT"));
        assert!(
            runs[1..]
                .iter()
                .all(|run| run.contains("-Djavax.net.ssl.trustStoreType=Windows-ROOT"))
        );
        // JVM options only work in front of `-jar`; the installer's own ones after it.
        for run in &runs {
            let jar = run.find("-jar").unwrap();
            assert!(run.find("-Djava.net.useSystemProxies=true").unwrap() < jar);
            assert!(run.find("-Dsun.net.client.defaultReadTimeout").unwrap() < jar);
            assert!(run.find("--offline").unwrap() > jar);
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn certificate_failure_message_is_never_success() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        let java = fake_java(
            &root,
            &[file.clone(), root.join("libraries").join(PATCHED)],
            "Failed to validate certificates for https://launchermeta.mojang.com/",
            0,
        );
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let error = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, DomainError::ExternalServiceUnavailable(_)),
            "{error}"
        );
        // The run rewrote an output, so no marker vouches for it.
        assert!(!file.exists());
        assert!(!file.with_file_name(INSTALL_MARKER).exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_roots_stay_after_a_certificate_failure() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        let seen = root.join("seen");
        let java = fake_java_script(
            &root,
            &format!(
                "if exist \"{seen}\" (\r\necho Failed to run processor: java.net.SocketTimeoutException: Read timed out\r\n) else (\r\ntype nul > \"{seen}\"\r\necho javax.net.ssl.SSLHandshakeException: Remote host terminated the handshake\r\n)\r\nexit /b 1\r\n",
                seen = seen.display()
            ),
        );
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let error = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, DomainError::ExternalServiceUnavailable(ref message) if message.contains("не смог скачать")),
            "{error}"
        );
        let runs = installer_runs(&root);
        assert_eq!(runs.len(), 1 + INSTALLER_RETRY_PAUSES.len());
        assert!(runs[1..].iter().all(|run| run.contains("Windows-ROOT")));
        // A processor's own download does not need the installer online.
        assert!(runs.iter().all(|run| run.contains("--offline")));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn download_failure_is_retried_online() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        let java = fake_java(
            &root,
            std::slice::from_ref(&file),
            "These libraries failed to download. Try again.",
            1,
        );
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let error = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(
            matches!(error, DomainError::ExternalServiceUnavailable(ref message) if message.contains("не смог скачать")),
            "{error}"
        );
        let runs = installer_runs(&root);
        assert_eq!(runs.len(), 1 + INSTALLER_RETRY_PAUSES.len());
        assert!(runs.iter().all(|run| !run.contains("Windows-ROOT")));
        // Offline the installer only reports the file it lacks; online it fetches it.
        assert!(runs[0].contains("--offline"));
        assert!(runs[1..].iter().all(|run| !run.contains("--offline")));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn failed_reinstall_keeps_the_previous_version() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        let marker = file.with_file_name(INSTALL_MARKER);
        let previous = format!(r#"{{"finished":true,"outputs":["{PATCHED}"]}}"#);
        write_file(&file, OLD_VERSION.as_bytes()).await;
        write_file(&marker, previous.as_bytes()).await;
        write_file(&root.join("libraries").join(PATCHED), b"jar").await;
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let java = fake_java(&root, std::slice::from_ref(&file), "Processor failed", 1);
        provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), OLD_VERSION);
        assert_eq!(std::fs::read_to_string(&marker).unwrap(), previous);
        assert!(!file.with_file_name(VERSION_BACKUP).exists());

        // A run that rewrote the patched client may have left it half-written.
        let java = fake_java(
            &root,
            &[file.clone(), root.join("libraries").join(PATCHED)],
            "Processor failed",
            1,
        );
        provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap_err();
        assert!(!file.exists());
        assert!(!marker.exists());
        assert!(!file.with_file_name(VERSION_BACKUP).exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn finished_installer_run_is_marked() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        let installer = root.join("installers/forge-installer.jar");
        installer_jar(&installer);
        let file = version_file(&root);
        write_file(&file, OLD_VERSION.as_bytes()).await;
        let java = fake_java(
            &root,
            &[file.clone(), root.join("libraries").join(PATCHED)],
            "Successfully installed client profile forge",
            0,
        );
        let provider =
            ForgeLoaderProvider::forge(Arc::new(RecordingDownloads::default()), root.clone())
                .unwrap();
        let state = provider
            .install_from(&java, &installer, &file, &CancellationToken::new())
            .await
            .unwrap();
        let marker: InstallMarker =
            serde_json::from_slice(&std::fs::read(file.with_file_name(INSTALL_MARKER)).unwrap())
                .unwrap();
        assert!(marker.finished);
        // The extra jar was not written, so it is not expected either.
        assert_eq!(marker.outputs, [PATCHED]);
        // What `echo {}` wrote: the reference for later checks.
        assert_eq!(
            marker.hashes,
            BTreeMap::from([(
                PATCHED.to_owned(),
                "3c957535345645dce7190b85eb10b39da96b2518".to_owned()
            )])
        );
        assert_eq!(marker.libraries.len(), 2);
        assert_eq!(state.libraries.len(), 2);
        assert_ne!(std::fs::read_to_string(&file).unwrap(), OLD_VERSION);
        assert!(!file.with_file_name(VERSION_BACKUP).exists());
        assert_eq!(installer_runs(&root).len(), 1);
    }

    #[tokio::test]
    #[ignore = "needs network access to the Forge and NeoForge Maven"]
    async fn live_forge_and_neoforge_versions() {
        struct NoDownloads;
        #[async_trait]
        impl DownloadManager for NoDownloads {
            async fn download(&self, _: &DownloadRequest, _: CancellationToken) -> Result<PathBuf> {
                unreachable!()
            }
        }
        let forge =
            ForgeLoaderProvider::forge(Arc::new(NoDownloads), PathBuf::from("unused")).unwrap();
        assert!(
            forge
                .game_versions(CancellationToken::new())
                .await
                .unwrap()
                .contains(&"1.20.1".to_string())
        );
        let builds = forge
            .versions("1.20.1", CancellationToken::new())
            .await
            .unwrap();
        assert!(builds.iter().any(|build| build.stable));
        let neoforge =
            ForgeLoaderProvider::neoforge(Arc::new(NoDownloads), PathBuf::from("unused")).unwrap();
        assert!(
            !neoforge
                .versions("1.21.1", CancellationToken::new())
                .await
                .unwrap()
                .is_empty()
        );
    }
}
