use super::{AppState, CommandError};
use chelauncher_content::{ModUpdateReport, UpdateChoice, UpdatePreview};
use chelauncher_domain::instance::InstanceManifest;
use tauri::State;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[tauri::command]
pub async fn preview_mod_updates(
    state: State<'_, AppState>,
    instance_id: Uuid,
) -> Result<Vec<UpdatePreview>, CommandError> {
    let _guard = state.operations.download(Some(instance_id))?;
    Ok(state
        .content_installer
        .preview_updates(&state.sources, instance_id, CancellationToken::new())
        .await?)
}
#[tauri::command]
pub async fn update_selected_mods(
    state: State<'_, AppState>,
    instance_id: Uuid,
    choices: Vec<UpdateChoice>,
) -> Result<ModUpdateReport, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    Ok(state
        .content_installer
        .update_selected(
            &state.sources,
            instance_id,
            Some(&choices),
            CancellationToken::new(),
        )
        .await?)
}
#[tauri::command]
pub async fn pin_mod(
    state: State<'_, AppState>,
    instance_id: Uuid,
    mod_id: Uuid,
    pinned: bool,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    Ok(state
        .content_installer
        .pin_mod(instance_id, mod_id, pinned)
        .await?)
}
#[tauri::command]
pub async fn batch_mods(
    state: State<'_, AppState>,
    instance_id: Uuid,
    ids: Vec<Uuid>,
    remove: bool,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    Ok(if remove {
        state
            .content_installer
            .remove_mods(instance_id, &ids)
            .await?
    } else {
        state
            .content_installer
            .disable_mods(instance_id, &ids)
            .await?
    })
}
#[tauri::command]
pub async fn install_local_jars(
    state: State<'_, AppState>,
    instance_id: Uuid,
    files: Vec<std::path::PathBuf>,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    Ok(state
        .content_installer
        .install_local_jars(instance_id, files)
        .await?)
}
#[tauri::command]
pub async fn duplicate_jars(
    state: State<'_, AppState>,
    instance_id: Uuid,
) -> Result<Vec<Vec<String>>, CommandError> {
    let _guard = state.operations.download(Some(instance_id))?;
    Ok(state.content_installer.duplicate_jars(instance_id).await?)
}
