use super::archive;
use crate::{
    library_fs::{component, directory, hash_file},
    tuning::{conflict, io, read_bounded, regular, write_atomic},
};
use chelauncher_domain::Result;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const KEEP: usize = 3;
const ARCHIVE: &str = "world.zip";
const INFO: &str = "snapshot.json";

#[derive(Clone, Debug)]
pub(crate) struct Worlds {
    pub root: PathBuf,
    pub folder: PathBuf,
    pub scope: String,
    pub server: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    pub id: Uuid,
    scope: String,
    name: String,
    created: i64,
    pub(super) automatic: bool,
    bytes: u64,
    digest: String,
    fingerprint: String,
    #[serde(default)]
    verified_mtime_ns: Option<u64>,
}

fn mtime(archive: &Path) -> Option<u64> {
    let metadata = fs::symlink_metadata(archive).ok()?;
    if !regular(&metadata) || !metadata.is_file() {
        return None;
    }
    metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_nanos()
        .try_into()
        .ok()
}

impl Worlds {
    pub fn from_game(root: &Path, game: &Path, id: Option<Uuid>) -> Self {
        Self {
            root: root.to_owned(),
            folder: game.join("saves"),
            scope: id.map_or_else(|| "quick".to_owned(), |id| format!("pack-{id}")),
            server: false,
        }
    }
    pub fn from_room(root: &Path, server_dir: &Path, id: Uuid, offline: bool) -> Self {
        let mode = if offline { "offline" } else { "microsoft" };
        Self {
            root: root.to_owned(),
            folder: server_dir.to_owned(),
            scope: format!("{mode}-{id}"),
            server: true,
        }
    }
    fn vault(&self) -> PathBuf {
        self.root.join("backups").join("worlds")
    }

    pub fn list(&self) -> Result<Vec<Snapshot>> {
        let vault = self.vault();
        if !directory(&self.root, &vault, false)? {
            return Ok(Vec::new());
        }
        let mut list = Vec::new();
        for entry in fs::read_dir(vault).map_err(io)? {
            let entry = entry.map_err(io)?;
            let Ok(key) = entry.file_name().to_string_lossy().parse::<Uuid>() else {
                continue;
            };
            let path = entry.path();
            if !directory(&self.root, &path, false)? {
                continue;
            }
            let Ok(data) = read_bounded(&path.join(INFO), 8192) else {
                continue;
            };
            let Ok(record) = serde_json::from_slice::<Snapshot>(&data) else {
                continue;
            };
            if record.id != key || record.scope != self.scope || !component(&record.name) {
                continue;
            }
            if fs::symlink_metadata(path.join(ARCHIVE))
                .is_ok_and(|m| regular(&m) && m.is_file() && m.len() == record.bytes)
            {
                list.push(record);
            }
        }
        list.sort_by_key(|item| std::cmp::Reverse(item.created));
        Ok(list)
    }

    fn remove(&self, key: Uuid) -> Result<()> {
        let folder = self.vault().join(key.to_string());
        if !directory(&self.root, &folder, false)? {
            return Err(conflict("Копия не найдена."));
        }
        for name in [ARCHIVE, INFO] {
            let path = folder.join(name);
            let meta = fs::symlink_metadata(&path).map_err(io)?;
            if !meta.is_file() || !regular(&meta) {
                return Err(conflict("Папка копии изменилась."));
            }
        }
        fs::remove_file(folder.join(ARCHIVE)).map_err(io)?;
        fs::remove_file(folder.join(INFO)).map_err(io)?;
        fs::remove_dir(folder).map_err(io)
    }

    fn world_names(&self) -> Result<Vec<String>> {
        if !directory(&self.root, &self.folder, false)? {
            return Ok(Vec::new());
        }
        if self.server {
            return Ok(
                if directory(&self.root, &self.folder.join("world"), false)? {
                    vec!["world".into()]
                } else {
                    Vec::new()
                },
            );
        }
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.folder).map_err(io)? {
            let entry = entry.map_err(io)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| conflict("Проверьте имя мира."))?;
            if !component(&name)
                || name.starts_with(".world-")
                || !entry.file_type().map_err(io)?.is_dir()
            {
                continue;
            }
            if directory(&self.root, &entry.path(), false)?
                && entry.path().join("level.dat").try_exists().map_err(io)?
            {
                names.push(name);
            }
        }
        Ok(names)
    }

    pub fn capture(&self, automatic: bool, token: &CancellationToken) -> Result<usize> {
        let mut created = 0;
        let mut previous = self.list()?;
        for name in self.world_names()? {
            archive::check(token)?;
            let world = self.folder.join(&name);
            let _lock = archive::lock(&world)?;
            let (entries, fingerprint) = archive::fingerprint(&world)?;
            let matches = previous.iter().filter(|item| item.name == name);
            if automatic
                && let Some(latest) = matches.clone().next()
                && latest.fingerprint == fingerprint
            {
                let stored = self.vault().join(latest.id.to_string()).join(ARCHIVE);
                // Large, recently verified archives should not stall play on a slow disk.
                // Any rewrite, even at the same size, invalidates the shortcut.
                let known = latest.bytes > 16 * 1024 * 1024
                    && latest.verified_mtime_ns.is_some()
                    && mtime(&stored) == latest.verified_mtime_ns
                    && chrono::Utc::now()
                        .timestamp_millis()
                        .abs_diff(latest.created)
                        < 86_400_000;
                if known || hash_file(&stored).is_ok_and(|value| value == latest.digest) {
                    continue;
                }
            }
            let vault = self.vault();
            directory(&self.root, &vault, true)?;
            let tmp = tempfile::Builder::new()
                .prefix(".snapshot-")
                .tempdir_in(&vault)
                .map_err(io)?;
            let archive = tmp.path().join(ARCHIVE);
            archive::pack(&world, &entries, &archive, token)?;
            let record = Snapshot {
                id: Uuid::new_v4(),
                scope: self.scope.clone(),
                name: name.clone(),
                automatic,
                created: chrono::Utc::now().timestamp_millis(),
                digest: hash_file(&archive)?,
                verified_mtime_ns: mtime(&archive),
                bytes: fs::metadata(&archive).map_err(io)?.len(),
                fingerprint,
            };
            write_atomic(
                &tmp.path().join(INFO),
                &serde_json::to_vec(&record).map_err(conflict)?,
            )?;
            archive::check(token)?;
            fs::rename(tmp.path(), vault.join(record.id.to_string())).map_err(io)?;
            created += 1;
            // Publish first. A failed or interrupted copy can never evict a good one.
            if automatic {
                for old in matches.filter(|item| item.automatic).skip(KEEP - 1) {
                    self.remove(old.id)?;
                }
            }
            previous.retain(|item| item.name != name);
        }
        Ok(created)
    }

    pub fn find(&self, key: Uuid) -> Result<Snapshot> {
        self.list()?
            .into_iter()
            .find(|r| r.id == key)
            .ok_or_else(|| conflict("Копия не найдена."))
    }
    pub fn delete(&self, key: Uuid) -> Result<()> {
        self.find(key)?;
        self.remove(key)
    }
    fn verified(&self, key: Uuid) -> Result<PathBuf> {
        let info = self.find(key)?;
        let path = self.vault().join(key.to_string()).join(ARCHIVE);
        if hash_file(&path)? != info.digest {
            return Err(conflict("Копия повреждена. Попробуйте другую."));
        }
        Ok(path)
    }
    pub fn export(&self, key: Uuid, target: &Path) -> Result<()> {
        if !target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Err(conflict("Выберите имя с расширением .zip."));
        }
        let source = self.verified(key)?;
        archive::verify_portable(&source)?;
        let mut input = fs::File::open(source).map_err(io)?;
        let mut file = tempfile::NamedTempFile::new_in(
            target.parent().ok_or_else(|| conflict("Выберите папку."))?,
        )
        .map_err(io)?;
        std::io::copy(&mut input, &mut file).map_err(io)?;
        file.flush().map_err(io)?;
        file.as_file().sync_all().map_err(io)?;
        file.persist_noclobber(target).map_err(|e| io(e.error))?;
        Ok(())
    }
    pub fn restore(&self, key: Uuid) -> Result<String> {
        let record = self.find(key)?;
        self.install(&self.verified(key)?, false, &record.name)
    }
    pub fn install(&self, source: &Path, external: bool, name: &str) -> Result<String> {
        directory(&self.root, &self.folder, true)?;
        let temp = archive::unpack(source, &self.folder, external)?;
        let tag = Uuid::new_v4().simple().to_string();
        let short = &tag[..8];
        if !self.server {
            let name: String = name.chars().take(52).collect();
            let folder = format!("{name} - {short}");
            if !component(&folder) {
                return Err(conflict("Недопустимое имя мира."));
            }
            fs::rename(temp.path(), self.folder.join(&folder)).map_err(io)?;
            return Ok(folder);
        }
        let world = self.folder.join("world");
        if !directory(&self.root, &world, false)? {
            fs::rename(temp.path(), world).map_err(io)?;
            return Ok("world".into());
        }
        // Keep both a verified manual copy and the original directory until
        // replacement succeeds. The room must be stopped throughout.
        if self.capture(false, &CancellationToken::new())? != 1 {
            return Err(conflict("Не удалось сохранить прежний мир."));
        }
        let old = self.folder.join(format!("world-previous-{short}"));
        fs::rename(&world, &old).map_err(io)?;
        if let Err(e) = fs::rename(temp.path(), &world) {
            fs::rename(&old, &world)
                .map_err(|_| conflict(format!("Прежний мир в папке world-previous-{short}.")))?;
            return Err(io(e));
        }
        // Keep the original on disk, including session.lock and unknown data.
        Ok("world".into())
    }
}
