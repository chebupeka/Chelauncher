//! Server artifacts from Mojang and each loader's own Maven repository.
//! Never execute a shell script or a command from a pack.
use super::super::tuning::{conflict, io, read_bounded, write_atomic};
use super::{AppState, Mode, managed::ensure_dir};
use chelauncher_core::{
    DownloadManager, DownloadRequest, ExpectedHash, HashAlgorithm, JavaRequirement,
    JavaRuntimeManager,
};
use chelauncher_domain::{
    Result,
    instance::{InstanceManifest, LoaderSpec, LoaderType},
};
use chelauncher_minecraft::ForgeLoaderProvider;
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;
use url::Url;

const FABRIC: (&str, &str) = (
    "https://maven.fabricmc.net/net/fabricmc/fabric-installer/2.0.1/fabric-installer-2.0.1.jar",
    "156f5daf48d3a50157c79259cb5221ccb775a19ce7ccfb2ebc4c4284e2715f71",
);
const QUILT: (&str, &str) = (
    "https://maven.quiltmc.org/repository/release/org/quiltmc/quilt-installer/0.15.1/quilt-installer-0.15.1.jar",
    "0a229138caa1b87fd8f5622038410696f98bb85871a279640e7002404c4d0dc2",
);
#[derive(Deserialize)]
struct Descriptor {
    id: String,
    #[serde(rename = "javaVersion")]
    java: Runtime,
    downloads: Artifacts,
}
#[derive(Deserialize)]
struct Runtime {
    #[serde(rename = "majorVersion")]
    major: u16,
}
#[derive(Deserialize)]
struct Artifacts {
    server: Server,
}
#[derive(Deserialize)]
struct Server {
    url: Url,
    sha1: String,
    size: u64,
}

pub fn supported(version: &str, loader: &LoaderSpec) -> Result<()> {
    let numbers = version
        .split('.')
        .map(str::parse::<u16>)
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap_or_default();
    if !(2..=3).contains(&numbers.len())
        || !version.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        || numbers.as_slice() < [1, 18, 2].as_slice()
    {
        return Err(conflict(
            "Автоподготовка сервера доступна для релизов Minecraft Java начиная с 1.18.2.",
        ));
    }
    if loader.loader_type != LoaderType::Vanilla {
        let tag = loader.version.as_deref().unwrap_or_default();
        if !tag.as_bytes().first().is_some_and(u8::is_ascii_digit)
            || tag.len() > 90
            || !tag
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".+-_".contains(&c))
        {
            return Err(conflict(
                "Точная версия загрузчика неизвестна. Сначала запустите сборку.",
            ));
        }
    }
    Ok(())
}
pub fn directory(state: &AppState, pack: &InstanceManifest, mode: Mode) -> Result<PathBuf> {
    supported(&pack.minecraft_version, &pack.loader)?;
    Ok(state
        .paths
        .root
        .join(match mode {
            Mode::Microsoft => "together",
            Mode::Offline => "together-offline",
        })
        .join(pack.id.to_string())
        .join(format!(
            "{}-{:?}-{}",
            pack.minecraft_version,
            pack.loader.loader_type,
            pack.loader
                .version
                .as_deref()
                .filter(|_| pack.loader.loader_type != LoaderType::Vanilla)
                .unwrap_or("official")
        )))
}

fn sha1(value: &str) -> Result<ExpectedHash> {
    if value.len() != 40 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(conflict("Нет контрольной суммы сервера."));
    }
    Ok(ExpectedHash {
        algorithm: HashAlgorithm::Sha1,
        value: value.to_owned(),
    })
}
async fn download(
    state: &AppState,
    url: Url,
    target: PathBuf,
    size: Option<u64>,
    hash: ExpectedHash,
    cancel: &CancellationToken,
) -> Result<PathBuf> {
    state
        .server_downloads
        .download(
            &DownloadRequest {
                url,
                destination: target,
                expected_size: size,
                expected_hash: Some(hash),
                headers: std::collections::BTreeMap::new(),
                sensitive_header_names: vec![],
            },
            cancel.clone(),
        )
        .await
}
async fn descriptor(
    state: &AppState,
    version: &str,
    dir: &Path,
    cancel: &CancellationToken,
) -> Result<Descriptor> {
    let catalog = state
        .minecraft
        .version_catalog(true, cancel.clone())
        .await?;
    let summary = catalog
        .versions
        .into_iter()
        .find(|v| v.id == version)
        .ok_or_else(|| conflict("Minecraft не опубликовал эту версию."))?;
    let hash = sha1(summary.metadata_sha1.as_deref().unwrap_or(""))?;
    let file = download(
        state,
        summary.metadata_url,
        dir.join(".minecraft-version.json"),
        None,
        hash,
        cancel,
    )
    .await?;
    let info: Descriptor = serde_json::from_slice(&read_bounded(&file, 16 * 1024 * 1024)?)
        .map_err(|_| conflict("Для этой версии не найден сервер Minecraft Java."))?;
    if info.id != version
        || info.downloads.server.url.scheme() != "https"
        || !matches!(
            info.downloads.server.url.host_str(),
            Some("piston-data.mojang.com" | "launcher.mojang.com")
        )
        || !(1..=512 * 1024 * 1024).contains(&info.downloads.server.size)
    {
        return Err(conflict("Некорректные данные официального сервера."));
    }
    Ok(info)
}
pub fn command(java: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(java);
    cmd.current_dir(dir).kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd
}

fn launcher(loader: LoaderType, mc: &str, tag: &str) -> String {
    let file = if cfg!(windows) {
        "win_args.txt"
    } else {
        "unix_args.txt"
    };
    match loader {
        LoaderType::Vanilla => "server.jar".to_owned(),
        LoaderType::Fabric => "fabric-server-launch.jar".to_owned(),
        LoaderType::Quilt => "quilt-server-launch.jar".to_owned(),
        LoaderType::NeoForge => format!("libraries/net/neoforged/neoforge/{tag}/{file}"),
        LoaderType::Forge => format!("libraries/net/minecraftforge/forge/{mc}-{tag}/{file}"),
    }
}

async fn install(
    state: &AppState,
    pack: &InstanceManifest,
    dir: &Path,
    java: &Path,
    cancel: &CancellationToken,
) -> Result<Vec<String>> {
    let loader = pack.loader.loader_type;
    let mc = &pack.minecraft_version;
    let tag = pack.loader.version.as_deref().unwrap_or_default();
    let name = launcher(loader, mc, tag);
    let forge = matches!(loader, LoaderType::NeoForge | LoaderType::Forge);
    let start = if forge {
        vec![format!("@{name}")]
    } else {
        vec!["-jar".into(), name.clone()]
    };
    if loader == LoaderType::Vanilla {
        return Ok(start);
    }
    let marker = dir.join(".chelauncher-install");
    let output = dir.join(&name);
    if output.is_file() && marker.is_file() && read_bounded(&marker, 1024)? == name.as_bytes() {
        return Ok(start);
    }
    let mut cmd = command(java, dir);
    cmd.args(["-Xmx1024M", "-Djava.awt.headless=true", "-jar"]);
    if forge {
        let root = state.paths.minecraft.clone();
        let downloads = state.server_downloads.clone();
        let provider = if loader == LoaderType::NeoForge {
            ForgeLoaderProvider::neoforge(downloads, root)?
        } else {
            ForgeLoaderProvider::forge(downloads, root)?
        };
        cmd.arg(provider.server_installer(mc, tag, cancel).await?)
            .arg("--installServer");
    } else {
        let (url, hash) = if loader == LoaderType::Quilt {
            QUILT
        } else {
            FABRIC
        };
        let url = Url::parse(url).map_err(conflict)?;
        let file = state
            .paths
            .cache
            .join("server-installers")
            .join(format!("{hash}.jar"));
        let jar = download(
            state,
            url,
            file,
            None,
            ExpectedHash {
                algorithm: HashAlgorithm::Sha256,
                value: hash.into(),
            },
            cancel,
        )
        .await?;
        cmd.arg(jar);
        if loader == LoaderType::Quilt {
            cmd.args(["install", "server", mc, tag, "--install-dir=."]);
        } else {
            cmd.args(["server", "-dir", ".", "-mcversion", mc, "-loader", tag]);
        }
    }
    let log = std::fs::File::create(dir.join("installer.log")).map_err(io)?;
    cmd.stdin(Stdio::null())
        .stderr(log.try_clone().map_err(io)?)
        .stdout(log);
    let status = tokio::select! {
        ()=cancel.cancelled()=>return Err(conflict("Подготовка отменена.")),
        exit=tokio::time::timeout(Duration::from_secs(900),cmd.status())=>exit.map_err(|_|conflict("Установка сервера превысила 15 минут."))?.map_err(io)?,
    };
    if !status.success() || !output.is_file() {
        return Err(conflict(
            "Загрузчик не подготовил сервер. Откройте installer.log в папке сервера.",
        ));
    }
    write_atomic(&marker, name.as_bytes())?;
    Ok(start)
}

pub async fn prepare(
    state: &AppState,
    pack: &InstanceManifest,
    dir: &Path,
    cancel: &CancellationToken,
) -> Result<(PathBuf, Vec<String>)> {
    ensure_dir(dir)?;
    let version = &pack.minecraft_version;
    state.together.phase("Готовим файлы…");
    let info = descriptor(state, version, dir, cancel).await?;
    let runtime = state
        .server_java
        .resolve(
            JavaRequirement {
                major: info.java.major,
                minecraft_version: version,
                loader: &pack.loader,
                probe_profile: None,
            },
            None,
            cancel.clone(),
        )
        .await?;
    let mut java = runtime.executable;
    if cfg!(windows) && java.with_file_name("java.exe").is_file() {
        java.set_file_name("java.exe");
    }
    if !matches!(
        pack.loader.loader_type,
        LoaderType::Forge | LoaderType::NeoForge
    ) {
        let s = info.downloads.server;
        download(
            state,
            s.url,
            dir.join("server.jar"),
            Some(s.size),
            sha1(&s.sha1)?,
            cancel,
        )
        .await?;
    }
    state.together.phase("Устанавливаем загрузчик…");
    let start = install(state, pack, dir, &java, cancel).await?;
    Ok((java, start))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "requests the two pinned installer JARs from their official Maven repositories"]
    async fn pinned_installers_match_provider_files() {
        use sha2::{Digest, Sha256};
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap();
        for (url, expected) in [FABRIC, QUILT] {
            let file = http
                .get(url)
                .send()
                .await
                .unwrap()
                .error_for_status()
                .unwrap()
                .bytes()
                .await
                .unwrap();
            assert!(file.starts_with(b"PK"));
            assert_eq!(hex::encode(Sha256::digest(&file)), expected, "{url}");
        }
    }

    #[test]
    fn no_download_paths_from_untrusted_versions() {
        let mut loader = LoaderSpec {
            loader_type: LoaderType::Fabric,
            version: Some("0.18.1".into()),
        };
        for version in ["1.18.2", "1.20.1", "1.21", "26.3"] {
            assert!(supported(version, &loader).is_ok());
        }
        for version in ["1.5.2", "1.18.1", "../26.3", "x", "26w01a", "-jar"] {
            assert!(supported(version, &loader).is_err());
        }
        loader.version = Some("../replace.jar".into());
        assert!(supported("1.21.1", &loader).is_err());
    }
}
