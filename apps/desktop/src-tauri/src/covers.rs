use super::{
    AppState, CommandError,
    tuning::{conflict, io, read_bounded, write_atomic},
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::ImageFormat;
use tauri::State;
use uuid::Uuid;

async fn path(state: &AppState, id: Uuid) -> Result<std::path::PathBuf, CommandError> {
    let dir = state.launch.instance_game_directory(id).await?;
    Ok(dir
        .parent()
        .ok_or_else(|| conflict("Нет папки сборки."))?
        .join("chelauncher-cover.jpg"))
}

#[tauri::command]
pub async fn pack_cover(
    state: State<'_, AppState>,
    instance_id: Uuid,
) -> Result<Option<String>, CommandError> {
    let _library = state.operations.access()?;
    let file = path(&state, instance_id).await?;
    if !file.is_file() {
        return Ok(None);
    }
    Ok(Some(format!(
        "data:image/jpeg;base64,{}",
        STANDARD.encode(read_bounded(&file, 2 * 1024 * 1024)?)
    )))
}

#[tauri::command]
pub async fn select_cover(
    state: State<'_, AppState>,
    instance_id: Uuid,
    screenshot: bool,
) -> Result<Option<String>, CommandError> {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("Изображение обложки")
        .add_filter("Изображения", &["png", "jpg", "jpeg", "webp"]);
    if screenshot {
        let shots = state
            .launch
            .instance_game_directory(instance_id)
            .await?
            .join("screenshots");
        if !shots.is_dir() {
            return Err(conflict(
                "В этой сборке пока нет скриншотов. Сделайте снимок в игре клавишей F2.",
            )
            .into());
        }
        dialog = dialog.set_directory(shots);
    }
    let Some(file) = dialog.pick_file().await else {
        return Ok(None);
    };
    let path = file.path().to_owned();
    let data = tokio::task::spawn_blocking(move || {
        let bytes = read_bounded(&path, 32 * 1024 * 1024)?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(io)?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let image = reader.decode().map_err(|_| {
            conflict("Не удалось открыть изображение. Выберите PNG, JPEG или WebP до 8192 × 8192.")
        })?;
        let mut data = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 94)
            .encode_image(&image.thumbnail(2560, 2560).to_rgb8())
            .map_err(conflict)?;
        Ok::<_, chelauncher_domain::DomainError>(format!(
            "data:image/jpeg;base64,{}",
            STANDARD.encode(data)
        ))
    })
    .await
    .map_err(conflict)??;
    Ok(Some(data))
}

#[tauri::command]
pub async fn set_pack_cover(
    state: State<'_, AppState>,
    instance_id: Uuid,
    jpeg: Option<String>,
) -> Result<(), CommandError> {
    let _guard = state.operations.change(instance_id)?;
    let file = path(&state, instance_id).await?;
    if let Some(data) = jpeg {
        if data.len() > 2_700_000 {
            return Err(conflict("Обложка слишком большая.").into());
        }
        let bytes = STANDARD.decode(data).map_err(conflict)?;
        if image::ImageReader::with_format(std::io::Cursor::new(&bytes), ImageFormat::Jpeg)
            .into_dimensions()
            .map_err(conflict)?
            != (1280, 720)
        {
            return Err(conflict("Ожидалась обложка 1280 × 720.").into());
        }
        write_atomic(&file, &bytes)?;
    } else if file.is_file() {
        std::fs::remove_file(file).map_err(io)?;
    }
    Ok(())
}
