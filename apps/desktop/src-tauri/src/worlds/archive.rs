//! Snapshot one complete, stopped Minecraft world. Imports never write through
//! paths from an archive. Only move a fully checked temporary directory into place.
use crate::{
    library_fs::{self, Entry, MAX_FILES, component, hash_file, walk},
    tuning::{conflict, io, regular},
};
use chelauncher_domain::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};
use tokio_util::sync::CancellationToken;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const MAX_BYTES: u64 = 64 * 1024 * 1024 * 1024;
const RESERVE: u64 = 256 * 1024 * 1024;

pub(super) fn check(cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(conflict("Копирование отменено."));
    }
    Ok(())
}

pub(super) fn lock(world: &Path) -> Result<Option<File>> {
    let path = world.join("session.lock");
    let metadata = match fs::symlink_metadata(&path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(io(e)),
    };
    if !regular(&metadata) || !metadata.is_file() {
        return Err(conflict("Проверьте папку мира."));
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(io)?;
    file.try_lock()
        .map_err(|_| conflict("Сначала выйдите из этого мира."))?;
    Ok(Some(file))
}

fn files(world: &Path) -> Result<Vec<Entry>> {
    let mut list = walk(world)?;
    list.retain(|file| file.name != Path::new("session.lock"));
    if !list
        .iter()
        .any(|entry| entry.name == Path::new("level.dat") && !entry.folder && entry.size > 0)
    {
        return Err(conflict(
            "Мир повреждён или ещё не сохранён. Прежние копии не изменены.",
        ));
    }
    Ok(list)
}

pub(super) fn fingerprint(world: &Path) -> Result<(Vec<Entry>, String)> {
    let entries = files(world)?;
    let mut hash = Sha256::new();
    for file in &entries {
        hash.update(file.name.as_os_str().as_encoded_bytes());
        hash.update([0, u8::from(file.folder)]);
        hash.update(file.size.to_le_bytes());
        hash.update(
            file.changed
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .to_le_bytes(),
        );
    }
    hash.update(hash_file(&world.join("level.dat"))?);
    Ok((entries, hex::encode(hash.finalize())))
}

fn ensure_space(at: &Path, bytes: u64) -> Result<()> {
    if bytes > MAX_BYTES {
        return Err(conflict("Мир больше 64 ГБ. Сохраните его отдельно."));
    }
    if library_fs::free_bytes(at).is_some_and(|free| free < bytes.saturating_add(RESERVE)) {
        return Err(conflict(
            "Мало места для копии мира. Освободите место в настройках.",
        ));
    }
    Ok(())
}

/// A portable save may contain player state, but no launchers, plug-ins or links.
fn portable(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map_or("", |(_, ext)| ext);
    !matches!(
        ext,
        "jar"
            | "exe"
            | "com"
            | "scr"
            | "msi"
            | "ps1"
            | "vbs"
            | "js"
            | "cjs"
            | "mjs"
            | "cmd"
            | "bat"
            | "dll"
            | "so"
            | "dylib"
            | "class"
            | "lnk"
            | "url"
            | "hta"
            | "reg"
            | "sh"
            | "py"
            | "jse"
            | "wsf"
            | "psm1"
    ) && !matches!(
        lower.as_str(),
        "server.properties"
            | "eula.txt"
            | "session.lock"
            | "ops.json"
            | "whitelist.json"
            | "usercache.json"
    )
}

pub(super) fn pack(
    world: &Path,
    entries: &[Entry],
    archive: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let bytes = entries
        .iter()
        .map(|file| file.size)
        .fold(0_u64, u64::saturating_add);
    ensure_space(world, bytes)?;
    let mut writer = ZipWriter::new(File::create_new(archive).map_err(io)?);
    let mut buf = vec![0; 128 * 1024];
    for file in entries {
        check(cancel)?;
        let name = format!("world/{}", file.name.to_string_lossy().replace('\\', "/"));
        let opts = SimpleFileOptions::default();
        if file.folder {
            writer.add_directory(name, opts).map_err(conflict)?;
            continue;
        }
        let path = world.join(&file.name);
        let info = fs::symlink_metadata(&path).map_err(io)?;
        if !regular(&info) || !info.is_file() {
            return Err(conflict("Мир изменился. Повторите ещё раз."));
        }
        let mut input = File::open(path).map_err(io)?;
        let method =
            if file.name.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("mca") || ext.eq_ignore_ascii_case("zip")
            }) {
                CompressionMethod::Stored
            } else {
                CompressionMethod::Deflated
            };
        writer
            .start_file(
                name,
                opts.compression_method(method)
                    .large_file(file.size >= 4_000_000_000),
            )
            .map_err(conflict)?;
        let mut written = 0;
        loop {
            check(cancel)?;
            let n = input.read(&mut buf).map_err(io)?;
            if n == 0 {
                break;
            }
            written += n as u64;
            if written > file.size {
                return Err(conflict("Мир изменился во время копирования."));
            }
            writer.write_all(&buf[..n]).map_err(io)?;
        }
        if written != file.size {
            return Err(conflict("Сохранение изменилось при копировании."));
        }
    }
    writer.finish().map_err(conflict)?.sync_all().map_err(io)?;
    if files(world)? != entries {
        return Err(conflict("Файлы мира изменились во время копирования."));
    }
    Ok(())
}

fn relative(input: &str, external: bool) -> Result<PathBuf> {
    let Some(relative) = input.strip_prefix("world/") else {
        return Err(conflict("Нужен архив мира из Chelauncher."));
    };
    let text = relative.strip_suffix('/').unwrap_or(relative);
    if text.is_empty()
        || text.len() > 8192
        || text.split('/').count() > 70
        || text
            .split('/')
            .any(|p| !component(p) || (external && !portable(p)))
        || text.eq_ignore_ascii_case("session.lock")
    {
        return Err(conflict("В архиве есть недопустимое имя файла."));
    }
    Ok(PathBuf::from(text))
}

fn inspect<R: Read + Seek>(zip: &mut ZipArchive<R>, external: bool) -> Result<(Vec<PathBuf>, u64)> {
    if zip.len() > MAX_FILES {
        return Err(conflict("В архиве слишком много файлов."));
    }
    let mut names = HashSet::new();
    let mut paths = Vec::new();
    let mut total = 0_u64;
    let mut level = false;
    for i in 0..zip.len() {
        let item = zip.by_index(i).map_err(conflict)?;
        let path = relative(item.name(), external)?;
        if item.encrypted()
            || item.is_symlink()
            || item.enclosed_name().is_none()
            || !names.insert(path.to_string_lossy().to_lowercase())
            || item.is_dir() && item.size() != 0
        {
            return Err(conflict(
                "В архиве мира есть ссылка, повтор или защищённый файл.",
            ));
        }
        if path == Path::new("level.dat") && item.is_file() && item.size() > 0 {
            level = true;
        }
        total = total.saturating_add(item.size());
        if total > MAX_BYTES {
            return Err(conflict("Мир слишком большой."));
        }
        paths.push(path);
    }
    if !level {
        return Err(conflict("В архиве нет сохранённого мира."));
    }
    Ok((paths, total))
}

fn archive(path: &Path) -> Result<ZipArchive<File>> {
    let meta = fs::symlink_metadata(path).map_err(io)?;
    if !regular(&meta) || !meta.is_file() || meta.len() > MAX_BYTES + 1024 * 1024 * 1024 {
        return Err(conflict("Проверьте файл архива."));
    }
    ZipArchive::new(File::open(path).map_err(io)?).map_err(conflict)
}

pub(super) fn verify_portable(path: &Path) -> Result<()> {
    inspect(&mut archive(path)?, true)?;
    Ok(())
}

pub(super) fn unpack(source: &Path, at: &Path, external: bool) -> Result<tempfile::TempDir> {
    let mut zip = archive(source)?;
    let (paths, total) = inspect(&mut zip, external)?;
    ensure_space(at, total)?;
    let tmp = tempfile::Builder::new()
        .prefix(".world-")
        .tempdir_in(at)
        .map_err(io)?;
    for (i, path) in paths.iter().enumerate() {
        let mut entry = zip.by_index(i).map_err(conflict)?;
        let out = tmp.path().join(path);
        if entry.is_dir() {
            fs::create_dir_all(out).map_err(io)?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(io)?;
        }
        let mut target = File::create_new(out).map_err(io)?;
        let declared = entry.size();
        if std::io::copy(&mut (&mut entry).take(declared + 1), &mut target).map_err(io)? != declared
        {
            return Err(conflict("Файл мира повреждён."));
        }
    }
    Ok(tmp)
}
