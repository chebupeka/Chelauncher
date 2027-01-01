//! Public channel. Manual checks do not install anything. Automatic updates
//! are fully downloaded first, then applied on the following clean start.
mod install;
mod manifest;

use crate::{
    AppState, BUNDLED_CURSEFORGE_API_KEY, BUNDLED_OPENROUTER_API_KEY, CommandError, storage,
    tuning::{conflict, io, read_bounded, write_atomic},
};
use chelauncher_domain::Result as CoreResult;
use install::Install;
use manifest::{ASSET, Release, VERSION};
use serde::{Deserialize, Serialize};
use std::fs;
use tauri::State;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Status,
    Automatic,
    Check,
    Download,
    Local,
    Enable,
    Disable,
    Apply,
    Rollback,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    version: &'static str,
    automatic: bool,
    local_services: bool,
    ready: Option<String>,
    previous: Option<String>,
    available: Option<String>,
    message: String,
}

fn private() -> bool {
    BUNDLED_CURSEFORGE_API_KEY.is_some() || BUNDLED_OPENROUTER_API_KEY.is_some()
}
fn automatic(install: &Install) -> bool {
    let file = install.dir.join("auto");
    if file.exists() {
        read_bounded(&file, 10).is_ok_and(|s| s == b"yes")
    } else {
        !private()
    }
}

fn view(install: &Install, available: Option<String>, message: String) -> View {
    let ready = Release::load(&install.dir.join("candidate.json"))
        .ok()
        .filter(|_| install.dir.join("candidate.exe").is_file())
        .map(|r| r.version);
    View {
        version: VERSION,
        automatic: automatic(install),
        local_services: private(),
        ready,
        previous: install.rollback_version(),
        available,
        message,
    }
}

async fn local(install: &Install) -> CoreResult<Option<Release>> {
    let file = rfd::AsyncFileDialog::new()
        .set_title("Подписанное обновление Chelauncher")
        .add_filter("Chelauncher-Update.json", &["json"])
        .pick_file()
        .await;
    let Some(file) = file else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    let dir = install.dir.clone();
    tokio::task::spawn_blocking(move || {
        let release = Release::load(&path)?;
        let source = path.with_file_name(ASSET);
        release.check(&source)?;
        let candidate = dir.join("candidate.exe");
        let mut copy = tempfile::NamedTempFile::new_in(&dir).map_err(io)?;
        std::io::copy(&mut fs::File::open(source).map_err(io)?, &mut copy).map_err(io)?;
        copy.as_file().sync_all().map_err(io)?;
        release.check(copy.path())?;
        copy.persist(candidate).map_err(|e| io(e.error))?;
        write_atomic(
            &dir.join("candidate.json"),
            &serde_json::to_vec(&release).map_err(conflict)?,
        )?;
        Ok(Some(release))
    })
    .await
    .map_err(conflict)?
}

#[tauri::command]
pub(crate) async fn launcher_update(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    which: Action,
    version: Option<String>,
) -> Result<View, CommandError> {
    let install = Install::current()?;
    if which == Action::Status {
        return Ok(view(&install, None, String::new()));
    }
    let _guard = state
        .update_lock
        .try_lock()
        .map_err(|_| conflict("Проверка обновлений уже идёт."))?;
    let mut available = None;
    let mut message = String::new();
    match which {
        Action::Enable | Action::Disable => {
            install.ensure()?;
            if which == Action::Disable {
                install.schedule(false)?;
            }
            write_atomic(
                &install.dir.join("auto"),
                if which == Action::Enable {
                    b"yes"
                } else {
                    b"no"
                },
            )?;
        }
        Action::Apply | Action::Rollback => {
            storage::idle(&state)?;
            let slot = state.operations.exclusive()?;
            let work = install.clone();
            tokio::task::spawn_blocking(move || work.prepare(which == Action::Rollback))
                .await
                .map_err(conflict)??;
            state.operations.close_library(slot);
            app.exit(0);
        }
        Action::Local => {
            install.ensure()?;
            if local(&install).await?.is_some() {
                message = "Подпись и файл проверены.".into();
            }
        }
        Action::Automatic | Action::Check | Action::Download => {
            let auto = which == Action::Automatic;
            if auto
                && (!automatic(&install)
                    || cfg!(debug_assertions)
                    || crate::startup_check::enabled())
            {
                return Ok(view(&install, None, message));
            }
            if let Some(release) = manifest::latest().await? {
                let skipped = read_bounded(&install.dir.join("skip-version"), 128)
                    .is_ok_and(|s| s == release.version.as_bytes());
                if auto && skipped {
                    return Ok(view(&install, None, message));
                }
                if which == Action::Check {
                    available = Some(release.version);
                } else {
                    if !auto && version.as_deref() != Some(release.version.as_str()) {
                        return Err(
                            conflict("Вышла ещё одна версия. Проверьте обновления снова.").into(),
                        );
                    }
                    install.ensure()?;
                    release
                        .download(&state, &install.dir, CancellationToken::new())
                        .await?;
                    install.schedule(auto)?;
                    message = if auto {
                        "Обновим Chelauncher при следующем запуске."
                    } else {
                        "Обновление проверено."
                    }
                    .into();
                }
            } else if !auto {
                message = "Новых подписанных версий нет.".into();
            }
        }
        Action::Status => {}
    }
    Ok(view(&install, available, message))
}

/// This runs before `SQLite`, game services or a user `WebView` are created.
pub(crate) fn startup() -> bool {
    if crate::startup_check::enabled() {
        return false;
    }
    let arg = std::env::args_os().nth(1);
    let command = arg.as_deref().and_then(std::ffi::OsStr::to_str);
    if matches!(command, Some("--finish-update" | "--finish-rollback")) {
        if let Err(e) = install::worker(command == Some("--finish-rollback")) {
            rfd::MessageDialog::new()
                .set_title("Chelauncher")
                .set_description(format!("Не удалось сменить версию. {e}"))
                .set_level(rfd::MessageLevel::Warning)
                .show();
        }
        return true;
    }
    if cfg!(debug_assertions) {
        return false;
    }
    let Ok(install) = Install::current() else {
        return false;
    };
    install.scheduled() && automatic(&install) && install.prepare(false).is_ok()
}
