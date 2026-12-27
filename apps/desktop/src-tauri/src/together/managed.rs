use super::super::tuning::{conflict, io, read_bounded, regular, write_atomic};
use super::Mode;
use chelauncher_content::ServerPlan;
use chelauncher_domain::Result;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Read, net::Ipv4Addr, path::Path};
use tokio_util::sync::CancellationToken;

const INDEX: &str = ".chelauncher-mods.json";
pub fn ensure_dir(folder: &Path) -> Result<()> {
    if !folder.exists() {
        fs::create_dir_all(folder).map_err(io)?;
    }
    let m = fs::symlink_metadata(folder).map_err(io)?;
    if !regular(&m) || !m.is_dir() {
        return Err(conflict("Каталог сервера не должен быть ссылкой."));
    }
    Ok(())
}

pub fn validate(address: Ipv4Addr, port: u16, players: u8) -> Result<()> {
    if (!address.is_loopback() && !address.is_private())
        || port < 1024
        || !(2..=16).contains(&players)
    {
        return Err(conflict(
            "Выберите локальный адрес, порт 1024–65535 и 2–16 игроков.",
        ));
    }
    Ok(())
}

pub fn properties(mode: Mode, address: Ipv4Addr, port: u16, players: u8) -> Result<String> {
    validate(address, port, players)?;
    // Offline identity is restricted to the protected launcher's loopback backend.
    let identity = match mode {
        Mode::Microsoft => "online-mode=true",
        Mode::Offline if address == Ipv4Addr::LOCALHOST => {
            "online-mode=false\nenforce-secure-profile=false"
        }
        Mode::Offline => {
            return Err(conflict(
                "Офлайн-сервер доступен только на этом компьютере. Для друзей используйте приглашения.",
            ));
        }
    };
    Ok(format!(
        "server-ip={address}\nserver-port={port}\nmax-players={players}\nlevel-name=world\n{identity}\nenable-rcon=false\nenable-query=false\nmanagement-server-enabled=false\nmotd=Chelauncher Together\nview-distance=8\nsimulation-distance=6\n"
    ))
}
pub fn configure(dir: &Path, properties: &str, accepted: bool) -> Result<()> {
    if !accepted {
        return Err(conflict(
            "Для первого запуска прочитайте и примите EULA Minecraft.",
        ));
    }
    ensure_dir(dir)?;
    let file = dir.join("server.properties");
    if file.exists() {
        let previous = read_bounded(&file, 256 * 1024)?;
        if previous != properties.as_bytes() {
            write_atomic(&dir.join("server.properties.previous"), &previous)?;
        }
    }
    write_atomic(&file, properties.as_bytes())?;
    write_atomic(
        &dir.join("eula.txt"),
        b"# Accepted via the Chelauncher Together dialog\neula=true\n",
    )?;
    Ok(())
}
fn digest(file: &Path, token: &CancellationToken) -> Result<String> {
    let meta = fs::symlink_metadata(file).map_err(io)?;
    if !meta.is_file() || !regular(&meta) {
        return Err(conflict("Неизвестный тип файла в каталоге сервера."));
    }
    let mut sha = Sha256::new();
    let mut reader = fs::File::open(file).map_err(io)?;
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        if token.is_cancelled() {
            return Err(conflict("Подготовка отменена."));
        }
        let n = reader.read(&mut buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(hex::encode(sha.finalize()))
}

type Index = BTreeMap<String, String>;
fn previous(mods: &Path, token: &CancellationToken) -> Result<Index> {
    let mut expected = Index::new();
    if mods.exists() {
        ensure_dir(mods)?;
        if mods.join(INDEX).exists() {
            expected = serde_json::from_slice(&read_bounded(&mods.join(INDEX), 4 * 1024 * 1024)?)
                .map_err(|_| conflict("Список модов сервера повреждён."))?;
        }
        let mut actual = Index::new();
        for entry in fs::read_dir(mods).map_err(io)? {
            let entry = entry.map_err(io)?;
            if entry.file_name() == INDEX {
                continue;
            }
            let key = entry
                .file_name()
                .into_string()
                .map_err(|_| conflict("Неизвестное имя файла."))?;
            actual.insert(key, digest(&entry.path(), token)?);
        }
        if actual != expected {
            return Err(conflict(
                "В папке mods сервера есть изменения вручную. Перенесите её в безопасное место и повторите подготовку. Файлы оставлены на месте.",
            ));
        }
    }
    Ok(expected)
}
/// Only swap managed JARs after every replacement has been copied and verified.
/// User data and the server world are outside of both directories.
pub fn sync_mods(
    src: &Path,
    dir: &Path,
    plan: &ServerPlan,
    token: &CancellationToken,
) -> Result<()> {
    ensure_dir(dir)?;
    let mods = dir.join("mods");
    let old = previous(&mods, token)?;
    let mut files = Index::new();
    for row in plan.files.iter().filter(|r| r.included) {
        let key = &row.filename;
        if Path::new(key).file_name().and_then(|s| s.to_str()) != Some(key.as_str())
            || !key.to_ascii_lowercase().ends_with(".jar")
        {
            return Err(conflict("Недопустимый путь к моду сервера."));
        }
        files.insert(key.clone(), digest(&src.join(key), token)?);
    }
    if files == old && mods.is_dir() {
        return Ok(());
    }
    let stage = tempfile::Builder::new()
        .prefix(".sync-")
        .tempdir_in(dir)
        .map_err(io)?;
    let next = stage.path().join("next");
    let saved = stage.path().join("previous");
    fs::create_dir(&next).map_err(io)?;
    for (name, expected) in &files {
        let target = next.join(name);
        fs::copy(src.join(name), &target).map_err(io)?;
        if &digest(&target, token)? != expected {
            return Err(conflict("Мод изменился во время подготовки."));
        }
    }
    write_atomic(
        &next.join(INDEX),
        &serde_json::to_vec(&files).map_err(conflict)?,
    )?;
    if token.is_cancelled() {
        return Err(conflict("Подготовка отменена."));
    }
    if files != old {
        super::backup::before_change(dir, token).map_err(|e| conflict(format!(
            "Не удалось создать резервную копию мира. Состав модов сервера оставлен без изменений. {e}"
        )))?;
    }
    if token.is_cancelled() {
        return Err(conflict("Подготовка отменена."));
    }
    let backup = mods.exists();
    if backup {
        fs::rename(&mods, &saved).map_err(io)?;
    }
    if let Err(e) = fs::rename(&next, &mods) {
        if backup && fs::rename(&saved, &mods).is_err() {
            let recovery = stage.keep();
            return Err(conflict(format!(
                "Восстановите папку previous из {}",
                recovery.display()
            )));
        }
        return Err(io(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_public_listener_or_implicit_eula() {
        assert!(properties(Mode::Microsoft, Ipv4Addr::UNSPECIFIED, 25565, 5).is_err());
        assert!(properties(Mode::Microsoft, Ipv4Addr::new(1, 2, 3, 4), 25565, 5).is_err());
        let props = properties(Mode::Microsoft, Ipv4Addr::new(192, 168, 0, 32), 25565, 5).unwrap();
        assert!(props.contains("online-mode=true\n"));
        assert!(!props.contains("enforce-secure-profile=false"));
        for ip in [
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::new(192, 168, 0, 32),
            Ipv4Addr::new(127, 0, 0, 2),
        ] {
            assert!(properties(Mode::Offline, ip, 25565, 5).is_err());
        }
        let private = properties(Mode::default(), Ipv4Addr::LOCALHOST, 49155, 4).unwrap();
        for line in [
            "server-ip=127.0.0.1",
            "server-port=49155",
            "online-mode=false",
            "enforce-secure-profile=false",
            "enable-rcon=false",
            "enable-query=false",
            "management-server-enabled=false",
        ] {
            assert!(private.lines().any(|entry| entry == line), "{line}");
        }
        let root = tempfile::tempdir().unwrap();
        assert!(configure(root.path(), &props, false).is_err());
        assert!(!root.path().join("eula.txt").exists());
    }
    #[test]
    fn preserves_external_mods_and_world_files() {
        let source = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let file = source.path().join("only.jar");
        fs::write(file, b"jar").unwrap();
        let plan = ServerPlan {
            files: vec![chelauncher_content::ServerMod {
                filename: "only.jar".into(),
                included: true,
                excluded: None,
                name: "only".into(),
                size: 3,
                modified: 0,
            }],
            issues: vec![],
        };
        let token = CancellationToken::new();
        let run = |plan: &ServerPlan| sync_mods(source.path(), target.path(), plan, &token);
        run(&plan).unwrap();
        let manual = target.path().join("mods/my.jar");
        let world = target.path().join("world");
        fs::write(&manual, b"added by user").unwrap();
        fs::write(&world, b"world").unwrap();
        assert!(run(&ServerPlan::default()).is_err());
        assert_eq!(fs::read(manual).unwrap(), b"added by user");
        assert_eq!(fs::read(world).unwrap(), b"world");
        assert!(target.path().join("mods/only.jar").exists());
    }
}
