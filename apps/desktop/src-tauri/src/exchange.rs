use super::{AppState, CommandError};
use chelauncher_content::{ExportReport, modrinth::ExportLookup};
use chelauncher_domain::{DomainError, instance::InstanceManifest};
use tauri::State;
use uuid::Uuid;

#[tauri::command]
pub async fn import_mrpack(
    state: State<'_, AppState>,
    optional: bool,
) -> Result<Option<InstanceManifest>, CommandError> {
    let _library = state.operations.access()?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Импорт сборки")
        .add_filter("Modrinth", &["mrpack"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("mrpack"))
    {
        return Err(DomainError::Conflict("Выберите архив .mrpack.".into()).into());
    }
    Ok(Some(
        state
            .content_installer
            .import_mrpack(path, optional)
            .await?,
    ))
}

#[tauri::command]
pub async fn install_modrinth_pack(
    state: State<'_, AppState>,
    project_id: String,
    file_id: String,
) -> Result<InstanceManifest, CommandError> {
    let _library = state.operations.access()?;
    Ok(state
        .content_installer
        .install_modrinth_pack(&state.modrinth, &project_id, &file_id, true)
        .await?)
}

#[tauri::command]
pub async fn export_mrpack(
    state: State<'_, AppState>,
    instance_id: Uuid,
    include_local: bool,
    settings: bool,
    lookup: ExportLookup,
) -> Result<Option<ExportReport>, CommandError> {
    let _library = state.operations.access()?;
    let instance = state.instances.get(instance_id).await?;
    let name: String = instance
        .display_name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        .take(65)
        .collect();
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Экспорт сборки")
        .add_filter("Modrinth", &["mrpack"])
        .set_file_name(format!("Chelauncher-{}.mrpack", name.trim()))
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let _guard = state.operations.change(instance_id)?;
    Ok(Some(
        state
            .content_installer
            .export_mrpack(
                &state.modrinth,
                instance_id,
                file.path().to_owned(),
                include_local,
                settings,
                lookup,
            )
            .await?,
    ))
}
