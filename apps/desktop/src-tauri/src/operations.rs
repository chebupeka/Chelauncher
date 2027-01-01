//! A pack owns its files. Launches and repairs also share the game runtime and progress stream.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

use chelauncher_domain::{DomainError, Result};
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};
use uuid::Uuid;

type Lock = RwLock<()>;
type Read = OwnedRwLockReadGuard<()>;
type Write = OwnedRwLockWriteGuard<()>;
type Launch = (Read, Write, Write);

#[derive(Default)]
pub(super) struct Operations {
    // None represents the shared quick-play directory.
    targets: Mutex<HashMap<Option<Uuid>, Weak<Lock>>>,
    runtime: Arc<Lock>,
    library: Arc<Lock>,
    // Hold the writer across Tauri's asynchronous exit after a successful move.
    closing: std::sync::OnceLock<Write>,
}

impl Operations {
    // Independent pack writes and downloads share the library until a move,
    // cache cleanup or restart requires exclusive access across every pack.
    pub fn access(&self) -> Result<Read> {
        self.library
            .clone()
            .try_read_owned()
            .map_err(|_| DomainError::Conflict("Дождитесь окончания работы с файлами.".into()))
    }
    pub fn exclusive(&self) -> Result<Write> {
        self.library.clone().try_write_owned().map_err(|_| {
            DomainError::Conflict("Дождитесь завершения загрузок и сохранения файлов.".into())
        })
    }
    pub fn busy(&self) -> bool {
        self.library.try_write().is_err()
    }

    pub fn close_library(&self, guard: Write) {
        let _ = self.closing.set(guard);
    }

    fn target(&self, id: Option<Uuid>) -> Arc<Lock> {
        let mut targets = self
            .targets
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(lock) = targets.get(&id).and_then(Weak::upgrade) {
            return lock;
        }
        targets.retain(|_, entry| entry.strong_count() > 0);
        let lock = Arc::new(Lock::new(()));
        targets.insert(id, Arc::downgrade(&lock));
        lock
    }

    // Independent downloads can overlap. Their installer serializes the final manifest write.
    pub fn download(&self, id: Option<Uuid>) -> Result<(Read, Read)> {
        Ok((
            self.access()?,
            self.target(id).try_read_owned().map_err(|_| busy())?,
        ))
    }

    pub fn change(&self, id: Uuid) -> Result<(Read, Write)> {
        Ok((
            self.access()?,
            self.target(Some(id))
                .try_write_owned()
                .map_err(|_| busy())?,
        ))
    }

    pub fn launch(&self, id: Option<Uuid>) -> Result<Launch> {
        let access = self.access()?;
        let target = self.target(id).try_write_owned().map_err(|_| busy())?;
        let runtime = self.runtime.clone().try_write_owned().map_err(|_| {
            DomainError::Conflict("Дождитесь завершения игры или проверки файлов.".into())
        })?;
        Ok((access, target, runtime))
    }
}

fn busy() -> DomainError {
    DomainError::Conflict(
        "Файлы этой сборки сейчас используются. Дождитесь завершения операции.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maintenance_blocks_every_target_and_cannot_preempt_writes() {
        let ops = Operations::default();
        let data = ops.access().unwrap();
        assert!(ops.exclusive().is_err());
        drop(data);
        let pack = Uuid::new_v4();
        let download = ops.download(Some(pack)).unwrap();
        assert!(ops.exclusive().is_err());
        drop(download);
        let migration = ops.exclusive().unwrap();
        assert!(ops.download(None).is_err());
        assert!(ops.change(pack).is_err());
        assert!(ops.launch(Some(Uuid::new_v4())).is_err());
        assert!(ops.access().is_err());
        assert!(ops.exclusive().is_err());
        drop(migration);
        assert!(ops.launch(None).is_ok());
        ops.close_library(ops.exclusive().unwrap());
        assert!(ops.access().is_err());
    }

    #[test]
    fn downloads_block_only_their_own_pack_until_the_last_finishes() {
        let ops = Operations::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let first = ops.download(Some(a)).unwrap();
        let second = ops.download(Some(a)).unwrap();
        let other_game = ops.launch(Some(b)).unwrap();
        assert!(ops.download(Some(b)).is_err());
        assert!(ops.change(b).is_err());
        assert!(ops.change(a).is_err());
        drop(first);
        drop(other_game);
        assert!(ops.launch(Some(a)).is_err());
        drop(second);
        let boost = ops.change(a).unwrap();
        assert!(ops.change(a).is_err());
        assert!(ops.download(Some(a)).is_err());
        assert!(ops.launch(Some(a)).is_err());
        assert!(ops.launch(None).is_ok());
        drop(boost);
        assert!(ops.launch(Some(a)).is_ok());
    }

    #[test]
    fn quick_play_shares_the_runtime_but_not_pack_files() {
        let ops = Operations::default();
        let a = Uuid::new_v4();
        let game = ops.launch(None).unwrap();
        assert!(ops.download(None).is_err());
        assert!(ops.launch(Some(a)).is_err());
        assert!(ops.change(a).is_ok());
        drop(game);
        let asset = ops.download(None).unwrap();
        assert!(ops.launch(None).is_err());
        assert!(ops.launch(Some(a)).is_ok());
        drop(asset);
        assert!(ops.launch(None).is_ok());
    }
}
