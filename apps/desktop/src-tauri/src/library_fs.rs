//! Filesystem boundaries shared by storage migration, snapshots and maintenance.
//! The *configured* root may itself live behind a user's junction (e.g. on E:).
//! Below that root, never traverse links, device files or NTFS reparse points.
use crate::tuning::{conflict, io, regular};
use chelauncher_domain::Result;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

pub(crate) const MAX_FILES: usize = 300_000;

pub(crate) fn component(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    !name.is_empty()
        && name.len() <= 255
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && !matches!(
            base.as_str(),
            "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            base.strip_prefix(prefix)
                .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
        })
}

/// Check each ancestor before creating anything. Missing parents are allowed on a read.
pub(crate) fn directory(root: &Path, path: &Path, create: bool) -> Result<bool> {
    let mut current = root.to_path_buf();
    let relative = path.strip_prefix(root).map_err(conflict)?;
    for item in relative.components() {
        let Component::Normal(name) = item else {
            return Err(conflict("Неверная папка."));
        };
        if !name.to_str().is_some_and(component) {
            return Err(conflict("Недопустимое имя папки."));
        }
        current.push(name);
        let mut meta = fs::symlink_metadata(&current);
        if meta
            .as_ref()
            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            if !create {
                return Ok(false);
            }
            if let Err(e) = fs::create_dir(&current)
                && e.kind() != std::io::ErrorKind::AlreadyExists
            {
                return Err(io(e));
            }
            meta = fs::symlink_metadata(&current);
        }
        let m = meta.map_err(io)?;
        if !regular(&m) || !m.is_dir() {
            return Err(conflict("Здесь есть ссылка или файл вместо папки."));
        }
    }
    Ok(true)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub name: PathBuf,
    pub size: u64,
    pub changed: SystemTime,
    pub folder: bool,
}

pub(crate) fn walk(root: &Path) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    visit(root, Path::new(""), 0, &mut entries)?;
    entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(entries)
}

fn visit(root: &Path, relative: &Path, depth: u16, out: &mut Vec<Entry>) -> Result<()> {
    let path = root.join(relative);
    let meta = fs::symlink_metadata(&path).map_err(io)?;
    if !regular(&meta) || !meta.is_dir() || depth > 70 {
        return Err(conflict(
            "Слишком много вложенных папок или обнаружена ссылка.",
        ));
    }
    for child in fs::read_dir(path).map_err(io)? {
        let child = child.map_err(io)?;
        let part = child.file_name();
        let name = relative.join(&part);
        if !part.to_str().is_some_and(component)
            || name.as_os_str().len() > 8192
            || out.len() >= MAX_FILES
        {
            return Err(conflict(
                "Слишком много файлов или неподдерживаемое имя файла.",
            ));
        }
        let meta = fs::symlink_metadata(child.path()).map_err(io)?;
        if !regular(&meta) || (!meta.is_dir() && !meta.is_file()) {
            return Err(conflict("Внутри папки обнаружена ссылка или устройство."));
        }
        out.push(Entry {
            name: name.clone(),
            size: meta.len(),
            changed: meta.modified().map_err(io)?,
            folder: meta.is_dir(),
        });
        if meta.is_dir() {
            visit(root, &name, depth + 1, out)?;
        }
    }
    Ok(())
}

pub(crate) fn hash_reader(input: &mut impl Read) -> Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut buffer).map_err(io)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hex::encode(hash.finalize()))
}

pub(crate) fn hash_file(path: &Path) -> Result<String> {
    let meta = fs::symlink_metadata(path).map_err(io)?;
    if !regular(&meta) || !meta.is_file() {
        return Err(conflict("Не удалось проверить файл."));
    }
    hash_reader(&mut File::open(path).map_err(io)?)
}

/// A missing disk or an unsupported volume must not be reported as zero free space.
pub(crate) fn free_bytes(path: &Path) -> Option<u64> {
    fs2::available_space(fs::canonicalize(path).ok()?).ok()
}
