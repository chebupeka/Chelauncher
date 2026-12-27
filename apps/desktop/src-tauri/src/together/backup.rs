//! One rolling recovery point for the private Together server. Only a change
//! to the set of managed JARs triggers a backup. Never touch single-player saves.
use super::{
    super::tuning::{conflict, io, regular},
    managed::ensure_dir,
};
use chelauncher_domain::Result;
use std::{
    fs,
    io::{Read, Write},
    path::Path,
};
use tokio_util::sync::CancellationToken;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

const NAME: &str = "chelauncher-before-mod-change.zip";

fn check(cancel: &CancellationToken) -> Result<()> {
    if cancel.is_cancelled() {
        Err(conflict("Копирование мира отменено."))
    } else {
        Ok(())
    }
}

fn save(
    writer: &mut ZipWriter<tempfile::NamedTempFile>,
    source: &Path,
    name: &str,
    depth: usize,
    buffer: &mut [u8],
    cancel: &CancellationToken,
) -> Result<()> {
    check(cancel)?;
    let meta = fs::symlink_metadata(source).map_err(io)?;
    if !regular(&meta) || depth > 64 || name.len() > 8192 {
        return Err(conflict(
            "Не удалось безопасно скопировать каталог сервера. Проверьте вложенность и ссылки.",
        ));
    }
    if meta.is_dir() {
        for entry in fs::read_dir(source).map_err(io)? {
            let item = entry.map_err(io)?;
            let child = item
                .file_name()
                .into_string()
                .map_err(|_| conflict("Имя файла мира не поддерживается."))?;
            if child == "session.lock" && name == "world" {
                continue;
            }
            if child.contains(['\\', '/', ':']) {
                return Err(conflict("Недопустимый путь в папке сервера."));
            }
            save(
                writer,
                &item.path(),
                &format!("{name}/{child}"),
                depth + 1,
                buffer,
                cancel,
            )?;
        }
        return Ok(());
    }
    if !meta.is_file() {
        return Err(conflict("Неизвестный тип файла в каталоге сервера."));
    }
    // Region files and JARs already contain compressed data.
    let compression = if Path::new(name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mca") || ext.eq_ignore_ascii_case("jar"))
    {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    writer
        .start_file(
            name,
            SimpleFileOptions::default()
                .compression_method(compression)
                .large_file(meta.len() >= 4_000_000_000),
        )
        .map_err(conflict)?;
    let mut input = fs::File::open(source).map_err(io)?;
    let mut count = 0;
    loop {
        check(cancel)?;
        let n = input.read(buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        writer.write_all(&buffer[..n]).map_err(io)?;
    }
    if count != meta.len() || input.metadata().map_err(io)?.modified().ok() != meta.modified().ok()
    {
        return Err(conflict(
            "Пока создавалась копия, файлы сервера изменились. Закройте другие серверы и повторите.",
        ));
    }
    Ok(())
}

pub(super) fn before_change(dir: &Path, cancel: &CancellationToken) -> Result<()> {
    let world = dir.join("world");
    if !world.try_exists().map_err(io)? {
        return Ok(());
    }
    ensure_dir(&world)?;
    if !world.join("level.dat").try_exists().map_err(io)?
        && !world.join("level.dat_old").try_exists().map_err(io)?
    {
        return Ok(());
    }
    check(cancel)?;
    let backups = dir.join("backups");
    ensure_dir(&backups)?;
    let target = backups.join(NAME);
    if target.try_exists().map_err(io)? {
        let meta = fs::symlink_metadata(&target).map_err(io)?;
        if !regular(&meta) || !meta.is_file() {
            return Err(conflict("Путь к резервной копии уже занят."));
        }
    }
    let mut writer = ZipWriter::new(tempfile::NamedTempFile::new_in(&backups).map_err(io)?);
    let mut buffer = vec![0; 128 * 1024];
    for folder in ["world", "mods", "server.properties"] {
        let path = dir.join(folder);
        if path.try_exists().map_err(io)? {
            save(&mut writer, &path, folder, 0, &mut buffer, cancel)?;
        }
    }
    let file = writer.finish().map_err(conflict)?;
    file.as_file().sync_all().map_err(io)?;
    // Read through each CRC before replacing the previous recovery point.
    let mut archive = ZipArchive::new(file.reopen().map_err(io)?).map_err(conflict)?;
    for index in 0..archive.len() {
        let mut item = archive.by_index(index).map_err(conflict)?;
        loop {
            check(cancel)?;
            if item.read(&mut buffer).map_err(io)? == 0 {
                break;
            }
        }
    }
    drop(archive);
    check(cancel)?;
    file.persist(&target).map_err(|e| io(e.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backup_contains_previous_server_only_and_survives_cancellation() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        for folder in ["world/region", "mods", "saves"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for (file, data) in [
            ("world/level.dat", "world"),
            ("world/region/r.0.0.mca", "terrain"),
            ("world/session.lock", "busy"),
            ("mods/old.jar", "old mod"),
            ("saves/private", "private"),
        ] {
            fs::write(dir.join(file), data).unwrap();
        }
        let cancel = CancellationToken::new();
        before_change(dir, &cancel).unwrap();
        let backup = dir.join("backups").join(NAME);
        let mut archive = ZipArchive::new(fs::File::open(&backup).unwrap()).unwrap();
        assert_eq!(archive.len(), 3);
        let mut content = String::new();
        archive
            .by_name("world/region/r.0.0.mca")
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, "terrain");
        assert!(archive.by_name("mods/old.jar").is_ok());
        drop(archive);
        let previous = fs::read(&backup).unwrap();
        fs::write(dir.join("world/level.dat"), "new terrain").unwrap();
        cancel.cancel();
        assert!(before_change(dir, &cancel).is_err());
        assert_eq!(fs::read(&backup).unwrap(), previous);
        before_change(dir, &CancellationToken::new()).unwrap();
        assert_ne!(fs::read(backup).unwrap(), previous);
        assert_eq!(fs::read_dir(dir.join("backups")).unwrap().count(), 1);
    }
}
