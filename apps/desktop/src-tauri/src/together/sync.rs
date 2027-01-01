//! The invitation grants a read of one immutable mod list. The frontend only
//! sees names and sizes and may approve that exact plan for ten minutes.
use super::{
    AppState, CommandError, DomainResult, InstanceManifest, conflict, rooms::game_label, runtime,
};
use chelauncher_content::{RoomMod, room_inventory, room_missing, validate_room};
use chelauncher_domain::profile::validate_nickname;
use chelauncher_together::Guest;
use serde::{Deserialize, Serialize};
use std::{
    path::Path,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant},
};
use tauri::State;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    owner: String,
    mods: Vec<RoomMod>,
}

pub(super) fn publish(
    path: &Path,
    library: &Path,
    pack: &InstanceManifest,
    owner: &str,
) -> DomainResult<Vec<u8>> {
    let mods = room_inventory(&path.join("mods"), library, pack)?;
    serde_json::to_vec(&Inventory {
        owner: owner.to_owned(),
        mods,
    })
    .map_err(conflict)
}

#[derive(Debug)]
struct Plan {
    instance: Uuid,
    profile: Uuid,
    id: Uuid,
    files: Vec<RoomMod>,
    start: Instant,
    game: String,
}

#[derive(Debug, Default)]
pub(crate) struct Pending(Mutex<Option<Plan>>);

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Match {
    id: Uuid,
    owner: String,
    names: Vec<String>,
    bytes: u64,
    elapsed_ms: u64,
}

#[tauri::command]
pub(crate) async fn together_inspect(
    state: State<'_, AppState>,
    instance_id: Uuid,
    profile_id: Uuid,
    code: String,
) -> Result<Match, CommandError> {
    if code.len() > 160 {
        return Err(conflict("Проверьте код приглашения.").into());
    }
    let _guard = state.operations.download(Some(instance_id))?;
    let pack = state.instances.get(instance_id).await?;
    runtime::supported(&pack.minecraft_version, &pack.loader)?;
    let game = game_label(&pack);
    let name = state.profiles.get(profile_id).await?.nickname;
    let start = Instant::now();
    let payload = Guest::inspect(&code, &name, &game).await?;
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or_default();
    let info: Inventory = serde_json::from_slice(&payload)
        .map_err(|_| conflict("Обновите оба лаунчера, чтобы сверить моды."))?;
    validate_nickname(&info.owner)?;
    validate_room(&info.mods)?;
    let path = state
        .launch
        .instance_game_directory(instance_id)
        .await?
        .join("mods");
    let files = info.mods;
    let (missing, files) = tokio::task::spawn_blocking(move || {
        room_missing(&path, &files).map(|missing| (missing, files))
    })
    .await
    .map_err(conflict)??;
    let id = Uuid::new_v4();
    let result = Match {
        id,
        owner: info.owner,
        names: missing.iter().map(|m| m.name.clone()).collect(),
        bytes: missing.iter().map(|m| m.size).sum(),
        elapsed_ms,
    };
    *state
        .pending_room
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(Plan {
        instance: instance_id,
        profile: profile_id,
        id,
        files,
        start,
        game,
    });
    Ok(result)
}

#[tauri::command]
pub(crate) async fn together_sync(
    state: State<'_, AppState>,
    instance_id: Uuid,
    profile_id: Uuid,
    id: Uuid,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    let plan = state
        .pending_room
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take()
        .filter(|p| {
            p.id == id
                && p.instance == instance_id
                && p.profile == profile_id
                && p.start.elapsed() < Duration::from_secs(600)
        })
        .ok_or_else(|| conflict("Сначала проверьте приглашение ещё раз."))?;
    let pack = state.instances.get(instance_id).await?;
    if plan.game != game_label(&pack) {
        return Err(conflict("Версия сборки изменилась. Проверьте код заново.").into());
    }
    let curse = state.curseforge.provider().ok();
    Ok(state
        .content_installer
        .install_room_copy(&state.modrinth, curse.as_deref(), &pack, plan.files)
        .await?)
}
