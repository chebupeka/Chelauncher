use super::Maintenance;
use crate::{
    library_fs::{Entry, directory, free_bytes, hash_file, walk},
    tuning::{conflict, io, read_bounded, regular, write_atomic},
};
use chelauncher_domain::Result;
use chelauncher_platform::AppPaths;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};
use uuid::Uuid;

const POINTER: &str = ".chelauncher-location.json";
const RECEIPT: &str = ".chelauncher-library";
pub(super) const LOCK: &str = ".chelauncher-session";
pub(super) const NAME: &str = "ChelauncherData";

#[derive(Serialize, Deserialize)]
struct Location {
    path: PathBuf,
    key: Uuid,
}

pub(crate) fn resolve(anchor: &Path) -> Result<AppPaths> {
    let pointer = anchor.join(POINTER);
    if !pointer.try_exists().map_err(io)? {
        return Ok(AppPaths::from_root(anchor));
    }
    let location: Location =
        serde_json::from_slice(&read_bounded(&pointer, 32 * 1024)?).map_err(conflict)?;
    let path = location.path;
    if !path.is_absolute()
        || path.file_name().is_none_or(|f| f != NAME)
        || !fs::symlink_metadata(&path).is_ok_and(|m| regular(&m) && m.is_dir())
        || !fs::symlink_metadata(path.join("state.db")).is_ok_and(|m| regular(&m) && m.is_file())
        || read_bounded(&path.join(RECEIPT), 128)? != location.key.to_string().as_bytes()
    {
        return Err(conflict(
            "Диск со сборками недоступен. Подключите его и откройте лаунчер снова.",
        ));
    }
    Ok(AppPaths::from_root(path))
}

pub(crate) fn display(path: &Path) -> String {
    let value = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = value.to_string_lossy();
    if let Some(rest) = name.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}");
    }
    name.trim_start_matches(r"\\?\").to_string()
}

fn stable(path: &Path) -> Result<PathBuf> {
    let abs = fs::canonicalize(path).map_err(io)?;
    #[cfg(windows)]
    {
        let path = PathBuf::from(display(&abs));
        if !matches!(path.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))
        {
            return Err(conflict("Выберите папку на локальном диске."));
        }
        Ok(path)
    }
    #[cfg(not(windows))]
    Ok(abs)
}

pub(super) fn target(anchor: &Path, source: &Path, parent: &Path) -> Result<PathBuf> {
    let source = stable(source)?;
    let parent = stable(parent)?;
    let next = parent.join(NAME);
    for root in [&source, &stable(anchor)?] {
        if next.starts_with(root) || root.starts_with(&next) {
            return Err(conflict(
                "Выберите другую папку за пределами текущей библиотеки.",
            ));
        }
    }
    if fs::symlink_metadata(&next).is_ok() {
        return Err(conflict(
            "Здесь уже есть папка ChelauncherData. Выберите другое место.",
        ));
    }
    Ok(next)
}

/// Only the launcher's own mutable data belongs in a migration. Never carry the
/// bootstrapper, another copy of the running executable or the location pointer.
fn owned(item: &Entry) -> bool {
    let Some(head) = item.name.iter().next().and_then(|v| v.to_str()) else {
        return false;
    };
    matches!(
        head,
        "instances"
            | "minecraft"
            | "java"
            | "profiles"
            | "logs"
            | "cache"
            | "temp"
            | "runtime"
            | "together"
            | "together-offline"
            | "backups"
            | "friends"
            | "cjava"
            | "state.db"
            | "world-copies.json"
            | "launcher-preferences.json"
    )
}

fn inventory(root: &Path) -> Result<Vec<Entry>> {
    let mut list = walk(root)?;
    // Each database call opens and closes its own SQLite connection. While
    // the library writer is held there must be no uncheckpointed pages.
    if list.iter().any(|e| {
        e.size > 0
            && (e.name == Path::new("state.db-wal") || e.name == Path::new("state.db-journal"))
    }) {
        return Err(conflict(
            "База профилей ещё занята. Закройте другие окна и повторите.",
        ));
    }
    list.retain(owned);
    if !list
        .iter()
        .any(|entry| entry.name == Path::new("state.db") && !entry.folder)
    {
        return Err(conflict("База данных недоступна."));
    }
    Ok(list)
}

fn copy_checked(
    source: &Path,
    destination: &Path,
    entry: &Entry,
    status: &Maintenance,
) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut input = File::open(source).map_err(io)?;
    let mut output = File::create_new(destination).map_err(io)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut bytes = 0;
    loop {
        status.check()?;
        let n = input.read(&mut buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n]).map_err(io)?;
        hash.update(&buffer[..n]);
        bytes += n as u64;
        status.done.fetch_add(n as u64, Ordering::Relaxed);
    }
    if bytes != entry.size {
        return Err(conflict("Файл изменился. Повторите перенос."));
    }
    output.set_modified(entry.changed).map_err(io)?;
    output.sync_all().map_err(io)?;
    drop(output);
    let digest = hex::encode(hash.finalize());
    if hash_file(destination)? != digest {
        return Err(conflict(
            "Файл скопирован с ошибкой. Исходная папка осталась на месте.",
        ));
    }
    Ok(digest)
}

pub(super) fn migrate(
    anchor: &Path,
    source: &Path,
    chosen: &Path,
    cleanup: bool,
    status: &Maintenance,
) -> Result<()> {
    let parent = chosen.parent().ok_or_else(|| conflict("Выберите папку."))?;
    let destination = target(anchor, source, parent)?;
    if destination != chosen {
        return Err(conflict("Папка изменилась. Выберите её ещё раз."));
    }
    if stable(&resolve(anchor)?.root)? != stable(source)? {
        return Err(conflict(
            "Библиотека уже перемещена. Перезапустите лаунчер.",
        ));
    }
    let entries = inventory(source)?;
    let bytes = entries
        .iter()
        .map(|e| e.size)
        .fold(0_u64, u64::saturating_add);
    status.total.store(bytes, Ordering::Relaxed);
    if free_bytes(parent).is_some_and(|free| free < bytes.saturating_add(512 * 1024 * 1024)) {
        return Err(conflict("На выбранном диске мало места."));
    }
    let staging = tempfile::Builder::new()
        .prefix(".chelauncher-move-")
        .tempdir_in(parent)
        .map_err(io)?;
    let mut hashes = Vec::new();
    for entry in &entries {
        status.check()?;
        let new = staging.path().join(&entry.name);
        let old = source.join(&entry.name);
        if entry.folder {
            directory(staging.path(), &new, true)?;
        } else {
            let parent = old.parent().ok_or_else(|| conflict("Нет папки."))?;
            if !directory(source, parent, false)?
                || !fs::symlink_metadata(&old).is_ok_and(|m| regular(&m) && m.is_file())
            {
                return Err(conflict("Файлы изменились во время переноса."));
            }
            hashes.push((&entry.name, copy_checked(&old, &new, entry, status)?));
        }
    }
    chelauncher_storage::SqliteStore::check_transfer(&staging.path().join("state.db")).map_err(
        |_| conflict("Копия базы профилей не прошла проверку. Исходная папка осталась на месте."),
    )?;
    if inventory(source)? != entries {
        return Err(conflict(
            "Библиотека изменилась. Завершите загрузки и повторите.",
        ));
    }
    status.check()?;
    let location = Location {
        path: destination.clone(),
        key: Uuid::new_v4(),
    };
    write_atomic(
        &staging.path().join(RECEIPT),
        location.key.to_string().as_bytes(),
    )?;
    if fs::symlink_metadata(&destination).is_ok() {
        return Err(conflict("Папка уже занята."));
    }
    fs::rename(staging.path(), &destination).map_err(io)?;
    // The atomic pointer is the sole commit point. There is no partially
    // populated location visible to the next start of the launcher.
    write_atomic(
        &anchor.join(POINTER),
        &serde_json::to_vec(&location).map_err(conflict)?,
    )?;
    if cleanup && resolve(anchor).is_ok_and(|p| p.root == destination) {
        for (name, expected) in hashes {
            let old = source.join(name);
            let Some(parent) = old.parent() else { continue };
            if directory(source, parent, false).unwrap_or(false)
                && hash_file(&old).is_ok_and(|digest| digest == expected)
                && hash_file(&destination.join(name)).is_ok_and(|digest| digest == expected)
            {
                let _ = fs::remove_file(old);
            }
        }
        for item in entries.iter().rev().filter(|e| e.folder) {
            let path = source.join(&item.name);
            if directory(source, &path, false).unwrap_or(false) {
                let _ = fs::remove_dir(path);
            }
        }
    }
    Ok(())
}
