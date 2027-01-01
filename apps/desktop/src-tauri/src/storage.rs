//! Disk settings. A picker grants one destination, never a renderer-supplied path.
mod location;
mod scan;
#[cfg(test)]
mod tests;

use crate::{
    AppState, CommandError,
    tuning::{conflict, io},
};
use chelauncher_domain::Result as CoreResult;
use chelauncher_platform::AppPaths;
use serde::Serialize;
use std::{
    fs::{self, File, OpenOptions},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tauri::State;

#[derive(Debug, Default)]
pub(crate) struct Maintenance {
    anchor: PathBuf,
    lock: Option<File>,
    chosen: Mutex<Option<PathBuf>>,
    busy: AtomicBool,
    cancelled: AtomicBool,
    total: AtomicU64,
    done: AtomicU64,
}
impl Maintenance {
    fn check(&self) -> CoreResult<()> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(conflict("Перенос отменён. Исходная папка не изменилась."));
        }
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }
    fn exclusive(&self) -> CoreResult<()> {
        if let Some(lock) = &self.lock {
            lock.unlock().map_err(io)?;
            if lock.try_lock().is_err() {
                lock.try_lock_shared().map_err(conflict)?;
                return Err(conflict("Закройте второе окно Chelauncher и повторите."));
            }
        }
        Ok(())
    }
    fn shared(&self) {
        if let Some(lock) = &self.lock {
            let _ = lock.unlock();
            let _ = lock.try_lock_shared();
        }
    }
}

pub(crate) fn open(anchor: &Path) -> CoreResult<(AppPaths, Arc<Maintenance>)> {
    fs::create_dir_all(anchor).map_err(io)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(anchor.join(location::LOCK))
        .map_err(io)?;
    file.try_lock_shared()
        .map_err(|_| conflict("Дождитесь окончания переноса в другом окне лаунчера."))?;
    let paths = location::resolve(anchor)?;
    Ok((
        paths,
        Arc::new(Maintenance {
            anchor: anchor.to_owned(),
            lock: Some(file),
            ..Maintenance::default()
        }),
    ))
}

pub(crate) fn idle(state: &AppState) -> CoreResult<()> {
    if state.maintenance.busy()
        || state.operations.busy()
        || state.together.running()
        || state.server_downloads.center().snapshot().count > 0
    {
        return Err(conflict("Закройте игру и дождитесь завершения загрузок."));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn storage_usage(
    state: State<'_, AppState>,
    clean: bool,
    logs: bool,
) -> Result<scan::Usage, CommandError> {
    if clean {
        idle(&state)?;
    }
    let _guard = clean.then(|| state.operations.exclusive()).transpose()?;
    let root = state.paths.root.clone();
    Ok(
        tokio::task::spawn_blocking(move || scan::usage(&root, clean, logs))
            .await
            .map_err(conflict)??,
    )
}

#[tauri::command]
pub(crate) async fn storage_choose(
    state: State<'_, AppState>,
) -> Result<Option<String>, CommandError> {
    idle(&state)?;
    let selected = rfd::AsyncFileDialog::new()
        .set_title("Где хранить игру и сборки?")
        .pick_folder()
        .await;
    let Some(folder) = selected else {
        return Ok(None);
    };
    let next = location::target(&state.maintenance.anchor, &state.paths.root, folder.path())?;
    let display = next.to_string_lossy().to_string();
    *state
        .maintenance
        .chosen
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(next);
    Ok(Some(display))
}

#[derive(Debug, Serialize)]
pub(crate) struct Progress {
    total: u64,
    done: u64,
}
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub(crate) fn storage_progress(state: State<'_, AppState>, cancel: bool) -> Progress {
    let job = &state.maintenance;
    if cancel {
        job.cancelled.store(true, Ordering::Release);
    }
    Progress {
        total: job.total.load(Ordering::Relaxed),
        done: job.done.load(Ordering::Relaxed),
    }
}

#[tauri::command]
pub(crate) async fn storage_move(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    cleanup: bool,
) -> Result<(), CommandError> {
    idle(&state)?;
    let guard = state.operations.exclusive()?;
    let _update = state
        .update_lock
        .try_lock()
        .map_err(|_| conflict("Дождитесь окончания проверки обновлений."))?;
    let job = state.maintenance.clone();
    let next = job
        .chosen
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .ok_or_else(|| conflict("Сначала выберите папку."))?;
    if job.busy.swap(true, Ordering::AcqRel) {
        return Err(conflict("Перенос уже идёт.").into());
    }
    job.done.store(0, Ordering::Release);
    job.total.store(0, Ordering::Release);
    job.cancelled.store(false, Ordering::Release);
    let source = state.paths.root.clone();
    let result = tokio::task::spawn_blocking(move || {
        job.exclusive()?;
        location::migrate(&job.anchor, &source, &next, cleanup, &job)
    })
    .await
    .map_err(conflict)
    .and_then(|r| r);
    if let Err(e) = result {
        state.maintenance.shared();
        state.maintenance.busy.store(false, Ordering::Release);
        return Err(e.into());
    }
    state.operations.close_library(guard);
    state.maintenance.shared();
    state.maintenance.busy.store(false, Ordering::Release);
    app.request_restart();
    Ok(())
}
