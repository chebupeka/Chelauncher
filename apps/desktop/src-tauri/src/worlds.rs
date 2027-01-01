//! Manual and automatic snapshots for the quick game, individual packs and
//! dedicated Together worlds. Resolve all locations from the launcher database.
mod archive;
mod store;
#[cfg(test)]
mod tests;

use crate::{
    AppState, CommandError,
    together::{Mode, runtime},
    tuning::{conflict, read_bounded, write_atomic},
};
use chelauncher_domain::Result as CoreResult;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use store::Snapshot;
pub(super) use store::Worlds;
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const PREFERENCE: &str = "world-copies.json";
fn enabled(root: &Path) -> bool {
    read_bounded(&root.join(PREFERENCE), 32).map_or(true, |bytes| bytes != b"false")
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Target {
    instance_id: Option<Uuid>,
    room: Option<Mode>,
}

impl Target {
    async fn lookup(self, state: &AppState) -> CoreResult<Worlds> {
        let root = &state.paths.root;
        if let Some(mode) = self.room {
            let id = self
                .instance_id
                .ok_or_else(|| conflict("Выберите сборку."))?;
            let pack = state.instances.get(id).await?;
            let server_dir = runtime::directory(state, &pack, mode)?;
            return Ok(Worlds::from_room(
                root,
                &server_dir,
                id,
                mode == Mode::Offline,
            ));
        }
        let game = match self.instance_id {
            Some(id) => state.launch.instance_game_directory(id).await?,
            None => state.quick_launch_directory(),
        };
        Ok(Worlds::from_game(root, &game, self.instance_id))
    }
}

#[derive(Debug, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    List,
    Enable,
    Disable,
    Backup,
    Restore,
    Export,
    Import,
    Delete,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    enabled: bool,
    snapshots: Vec<Snapshot>,
    message: String,
    warning: Option<String>,
}

fn action(
    worlds: &Worlds,
    which: Action,
    id: Option<Uuid>,
    file: Option<&Path>,
) -> CoreResult<String> {
    let id = || id.ok_or_else(|| conflict("Выберите копию мира."));
    Ok(match which {
        Action::List => String::new(),
        Action::Disable | Action::Enable => {
            let value: &[u8] = if matches!(which, Action::Enable) {
                b"true"
            } else {
                b"false"
            };
            write_atomic(&worlds.root.join(PREFERENCE), value)?;
            String::new()
        }
        Action::Backup => match worlds.capture(false, &CancellationToken::new())? {
            0 => "Здесь ещё нет сохранённых миров.".into(),
            count => format!("Копии готовы · {count}"),
        },
        Action::Export => {
            let Some(file) = file else {
                return Ok(String::new());
            };
            worlds.export(id()?, file)?;
            "Архив готов. Отправьте его другу.".into()
        }
        Action::Delete => {
            worlds.delete(id()?)?;
            "Копия удалена".into()
        }
        Action::Restore | Action::Import => {
            let result = if matches!(which, Action::Restore) {
                worlds.restore(id()?)?
            } else {
                let Some(file) = file else {
                    return Ok(String::new());
                };
                worlds.install(file, true, "Мир друга")?
            };
            if worlds.server {
                "Мир готов. Теперь можно открыть комнату.".into()
            } else {
                format!("Новая копия в списке миров · {result}")
            }
        }
    })
}

async fn pick(which: Action) -> Option<PathBuf> {
    let dialog = || rfd::AsyncFileDialog::new().add_filter("Мир Chelauncher", &["zip"]);
    let selected = match which {
        Action::Import => dialog().set_title("Мир друга").pick_file().await,
        Action::Export => {
            dialog()
                .set_title("Передать мир")
                .set_file_name("Chelauncher-world.zip")
                .save_file()
                .await
        }
        _ => None,
    };
    selected.map(|file| file.path().to_owned())
}

#[tauri::command]
pub(crate) async fn world_copies(
    state: State<'_, AppState>,
    target: Target,
    which: Action,
    id: Option<Uuid>,
) -> Result<View, CommandError> {
    let _library = state.operations.access()?;
    let file = pick(which).await;
    let writing = matches!(
        which,
        Action::Backup | Action::Restore | Action::Import | Action::Delete | Action::Export
    );
    let _guard = writing
        .then(|| state.operations.launch(target.instance_id))
        .transpose()?;
    if writing && target.room.is_some() && state.together.running() {
        return Err(conflict("Сначала закройте комнату.").into());
    }
    let worlds = target.lookup(&state).await?;
    let warning = state
        .copy_warning
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    Ok(tokio::task::spawn_blocking(move || -> CoreResult<View> {
        let message = action(&worlds, which, id, file.as_deref())?;
        let snapshots = worlds.list()?;
        Ok(View {
            message,
            snapshots,
            enabled: enabled(&worlds.root),
            warning,
        })
    })
    .await
    .map_err(conflict)??)
}

/// Backup failures are visible in the launcher. They must never trap the player
/// in a game or turn a clean game exit into a crash.
pub(crate) async fn automatic(
    state: &AppState,
    worlds: Worlds,
    cancel: CancellationToken,
) -> CoreResult<()> {
    if !enabled(&worlds.root) {
        return Ok(());
    }
    let token = cancel.clone();
    let result = tokio::task::spawn_blocking(move || worlds.capture(true, &token))
        .await
        .map_err(conflict)
        .and_then(|r| r);
    archive::check(&cancel)?;
    let mut last = state
        .copy_warning
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match result {
        Err(e) => *last = Some(format!("Не удалось сохранить копию. {e}")),
        Ok(n) if n > 0 => *last = None,
        Ok(_) => {}
    }
    Ok(())
}

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub(crate) fn world_copy_warning(state: State<'_, AppState>) -> Option<String> {
    state
        .copy_warning
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}
