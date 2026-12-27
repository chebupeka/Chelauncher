use super::{AppState, CommandError};
use chelauncher_domain::{
    DomainError, Result as DomainResult,
    instance::{InstanceManifest, LoaderType},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::Write,
    path::{Path, PathBuf},
};
use tauri::State;
use uuid::Uuid;

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum Target {
    Pack {
        instance_id: Uuid,
    },
    Quick {
        minecraft_version: String,
        loader_type: LoaderType,
    },
}
impl Target {
    pub fn id(&self) -> Option<Uuid> {
        match self {
            Self::Pack { instance_id } => Some(*instance_id),
            Self::Quick { .. } => None,
        }
    }
    pub async fn directory(&self, state: &AppState) -> DomainResult<PathBuf> {
        match self {
            Self::Pack { instance_id } => state.launch.instance_game_directory(*instance_id).await,
            Self::Quick {
                minecraft_version,
                loader_type,
            } => state
                .launch
                .version_game_directory(minecraft_version.clone(), *loader_type),
        }
    }
    pub async fn version(&self, state: &AppState) -> DomainResult<String> {
        match self {
            Self::Pack { instance_id } => {
                Ok(state.instances.get(*instance_id).await?.minecraft_version)
            }
            Self::Quick {
                minecraft_version, ..
            } => Ok(minecraft_version.clone()),
        }
    }
}
#[expect(
    clippy::needless_pass_by_value,
    reason = "Direct map_err adapter for I/O results"
)]
pub fn io(e: std::io::Error) -> DomainError {
    DomainError::Io(e.to_string())
}
#[expect(
    clippy::needless_pass_by_value,
    reason = "Common map_err adapter for owned errors and messages"
)]
pub fn conflict(reason: impl ToString) -> DomainError {
    DomainError::Conflict(reason.to_string())
}
pub fn write_atomic(path: &Path, bytes: &[u8]) -> DomainResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| conflict("Нет родительской папки."))?;
    std::fs::create_dir_all(parent).map_err(io)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(io)?;
    temp.write_all(bytes).map_err(io)?;
    temp.as_file().sync_all().map_err(io)?;
    temp.persist(path).map_err(|e| io(e.error))?;
    Ok(())
}
pub fn regular(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}
pub fn read_bounded(path: &Path, limit: u64) -> DomainResult<Vec<u8>> {
    use std::io::Read;
    let info = std::fs::symlink_metadata(path).map_err(io)?;
    if !regular(&info) || !info.is_file() || info.len() > limit {
        return Err(conflict("Недопустимый размер или тип файла."));
    }
    let mut data = Vec::new();
    std::fs::File::open(path)
        .map_err(io)?
        .take(limit + 1)
        .read_to_end(&mut data)
        .map_err(io)?;
    if data.len() as u64 > limit {
        return Err(conflict("Файл слишком большой."));
    }
    Ok(data)
}

#[tauri::command]
pub async fn hardware_profile() -> Result<serde_json::Value, CommandError> {
    #[cfg(windows)]
    {
        let windows = std::env::var_os("SystemRoot")
            .map(PathBuf::from)
            .filter(|root| root.is_absolute())
            .ok_or_else(|| conflict("Windows не сообщила путь к системному каталогу."))?;
        let mut cmd = tokio::process::Command::new(
            windows.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"),
        );
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("hardware.ps1"),
        ])
        .creation_flags(0x0800_0000)
        .kill_on_drop(true);
        let output = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
            .await
            .map_err(|_| conflict("Данные компьютера не получены за 30 с."))?
            .map_err(io)?;
        Ok(serde_json::from_slice(&output.stdout)
            .map_err(|_| conflict("Windows не вернула характеристики ПК."))?)
    }
    #[cfg(not(windows))]
    {
        Err(conflict("Определение видеокарты доступно в Windows.").into())
    }
}

#[tauri::command]
pub async fn choose_runtime() -> Option<String> {
    rfd::AsyncFileDialog::new()
        .set_title("Выберите java.exe или javaw.exe")
        .add_filter("Java", &["exe"])
        .pick_file()
        .await
        .map(|p| p.path().to_string_lossy().to_string())
}

#[tauri::command]
pub async fn set_pack_runtime(
    state: State<'_, AppState>,
    instance_id: Uuid,
    memory: Option<u32>,
    java: Option<String>,
    args: Vec<String>,
) -> Result<InstanceManifest, CommandError> {
    let _guard = state.operations.change(instance_id)?;
    Ok(state
        .instances
        .set_runtime(
            instance_id,
            memory,
            java,
            args,
            state.physical_memory_mib.get().copied(),
        )
        .await?)
}

// Updating only existing, typed keys keeps old releases and mod-defined settings intact.
pub(super) type Options = BTreeMap<String, String>;
#[derive(Debug, Serialize, Deserialize)]
struct Change {
    before: Options,
    after: Options,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoState {
    current: Options,
    can_restore: bool,
}
fn accepts(key: &str, value: &str) -> bool {
    let number = value.parse::<u32>().ok();
    match key {
        "renderDistance" => number.is_some_and(|x| (2..=32).contains(&x)),
        "simulationDistance" => number.is_some_and(|x| (5..=32).contains(&x)),
        "maxFps" => number.is_some_and(|x| (10..=260).contains(&x)),
        "particles" | "graphicsMode" => matches!(value, "0" | "1" | "2"),
        "graphicsPreset" => matches!(
            value,
            "\"fast\"" | "\"fancy\"" | "\"fabulous\"" | "\"custom\""
        ),
        "biomeBlendRadius" => number.is_some_and(|x| x <= 7),
        "clouds"
        | "fancyGraphics"
        | "cutoutLeaves"
        | "improvedTransparency"
        | "entityShadows"
        | "ao"
        | "enableVsync" => {
            matches!(value, "true" | "false")
        }
        "renderClouds" => matches!(value, "\"false\"" | "\"fast\"" | "\"true\""),
        _ => false,
    }
}
pub(super) fn parse_video(text: &str) -> Options {
    // Older clients (including 1.5.2) encode renderDistance as an enum.
    // The values 2 and 3 overlap with modern chunk counts but mean different things.
    let old_limit = text.lines().any(|line| line.starts_with("fpsLimit:"));
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .filter(|(k, v)| {
            accepts(k, v)
                && !(old_limit && matches!(*k, "renderDistance" | "simulationDistance" | "maxFps"))
        })
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}
fn replace_video(text: &str, changes: &Options) -> String {
    let mut result = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches(['\n', '\r']);
        if let Some((key, _)) = body.split_once(':')
            && let Some(v) = changes.get(key)
        {
            result.push_str(key);
            result.push(':');
            result.push_str(v);
            result.push_str(&line[body.len()..]);
        } else {
            result.push_str(line);
        }
    }
    result
}
fn video(
    dir: &Path,
    desired: Option<Options>,
    restore: bool,
    expected: Option<&Options>,
) -> DomainResult<VideoState> {
    let path = dir.join("options.txt");
    let archive = dir
        .parent()
        .ok_or_else(|| conflict("Папка игры недоступна."))?
        .join("chelauncher-video.json");
    if !path.exists() && desired.is_none() && !restore {
        return Ok(VideoState {
            current: Options::new(),
            can_restore: false,
        });
    }
    let text = String::from_utf8(read_bounded(&path, 1024 * 1024)?)
        .map_err(|_| conflict("Неизвестная кодировка options.txt."))?;
    let current = parse_video(&text);
    let next = if restore {
        let saved: Change = serde_json::from_slice(&read_bounded(&archive, 65536)?)
            .map_err(|_| conflict("Копия настроек повреждена."))?;
        if saved.before.keys().ne(saved.after.keys())
            || saved.after.iter().any(|(k, v)| current.get(k) != Some(v))
        {
            return Err(conflict(
                "После оптимизации параметры изменились в игре. Автовосстановление отменено, чтобы сохранить ваши правки.",
            ));
        }
        saved.before
    } else if let Some(desired) = desired {
        if expected != Some(&current) {
            return Err(conflict(
                "Настройки изменились после предпросмотра. Снова откройте оптимизатор и проверьте значения.",
            ));
        }
        desired
    } else {
        return Ok(VideoState {
            current,
            can_restore: archive.is_file(),
        });
    };
    if next
        .iter()
        .any(|(k, v)| !current.contains_key(k) || !accepts(k, v))
    {
        return Err(conflict(
            "Некоторые параметры не поддерживаются этой версией Minecraft.",
        ));
    }
    let changed: Options = next
        .into_iter()
        .filter(|(k, v)| current.get(k) != Some(v))
        .collect();
    if !changed.is_empty() {
        let new_text = replace_video(&text, &changed);
        let previous = if !restore && archive.try_exists().map_err(io)? {
            Some(read_bounded(&archive, 65536)?)
        } else {
            None
        };
        if !restore {
            let before = current
                .iter()
                .filter(|(k, _)| changed.contains_key(*k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            let backup = serde_json::to_vec(&Change {
                before,
                after: changed,
            })
            .map_err(conflict)?;
            write_atomic(&archive, &backup)?;
        }
        if let Err(error) = write_atomic(&path, new_text.as_bytes()) {
            if !restore {
                if let Some(bytes) = previous {
                    write_atomic(&archive, &bytes)?;
                } else {
                    std::fs::remove_file(&archive).map_err(io)?;
                }
            }
            return Err(error);
        }
        if restore {
            std::fs::remove_file(&archive).map_err(io)?;
        }
        return Ok(VideoState {
            current: parse_video(&new_text),
            can_restore: !restore,
        });
    }
    Ok(VideoState {
        current,
        can_restore: archive.is_file(),
    })
}

#[tauri::command]
pub async fn video_options(
    state: State<'_, AppState>,
    target: Target,
    desired: Option<Options>,
    restore: bool,
    expected: Option<Options>,
) -> Result<VideoState, CommandError> {
    let _guard = state.operations.launch(target.id())?;
    let dir = target.directory(&state).await?;
    Ok(
        tokio::task::spawn_blocking(move || video(&dir, desired, restore, expected.as_ref()))
            .await
            .map_err(conflict)??,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn target_shapes_are_unambiguous_and_match_frontend() {
        let id = Uuid::new_v4();
        let pack = serde_json::from_value::<Target>(serde_json::json!({"instanceId":id})).unwrap();
        assert_eq!(pack.id(), Some(id));
        let quick = serde_json::from_value::<Target>(
            serde_json::json!({"minecraftVersion":"26.3","loaderType":"VANILLA"}),
        )
        .unwrap();
        assert!(quick.id().is_none());
        assert!(serde_json::from_value::<Target>(serde_json::json!({"instanceId":id,"minecraftVersion":"26.3","loaderType":"VANILLA"})).is_err());
    }

    #[test]
    fn old_distance_enum_is_never_replaced_with_chunks() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("game");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("options.txt");
        let text =
            "renderDistance:2\nfpsLimit:1\nfancyGraphics:true\nclouds:true\nao:2\nparticles:0\n";
        std::fs::write(&path, text).unwrap();
        let original = parse_video(text);
        assert!(!original.contains_key("renderDistance"));
        assert!(!original.contains_key("ao"));
        assert!(
            video(
                &dir,
                Some(Options::from([("renderDistance".into(), "8".into())])),
                false,
                Some(&original)
            )
            .is_err()
        );
        video(
            &dir,
            Some(Options::from([
                ("fancyGraphics".into(), "false".into()),
                ("clouds".into(), "false".into()),
            ])),
            false,
            Some(&original),
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            text.replace("true", "false")
        );
        video(&dir, None, true, None).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
    }

    #[test]
    fn accepts_installed_26_graphics_format_and_restores_it_exactly() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("minecraft");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("options.txt");
        let text = "graphicsPreset:\"fancy\"\ncutoutLeaves:true\nimprovedTransparency:false\nbiomeBlendRadius:2\nrenderClouds:\"true\"\nunknown:abc\n";
        std::fs::write(&path, text).unwrap();
        let current = video(&dir, None, false, None).unwrap().current;
        assert_eq!(current.len(), 5);
        let changed = parse_video(
            "graphicsPreset:\"custom\"\ncutoutLeaves:false\nbiomeBlendRadius:1\nrenderClouds:\"fast\"\n",
        );
        let update = video(&dir, Some(changed), false, Some(&current)).unwrap();
        assert_eq!(update.current["graphicsPreset"], "\"custom\"");
        assert!(update.can_restore);
        video(&dir, None, true, None).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), text);
    }
    #[test]
    fn options_and_undo_preserve_unrelated_keys_and_line_endings() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("minecraft");
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("options.txt");
        let text = "version:123\r\nrenderDistance:12\r\nmod:one:two\r\nao:true";
        std::fs::write(&path, text).unwrap();
        let original = parse_video(text);
        let apply = || {
            video(
                &dir,
                Some(Options::from([("renderDistance".into(), "8".into())])),
                false,
                Some(&original),
            )
        };
        assert!(apply().unwrap().can_restore);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            text.replace(":12\r", ":8\r")
        );
        assert!(!video(&dir, None, true, None).unwrap().can_restore);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        apply().unwrap();
        std::fs::write(&path, text.replace(":12\r", ":10\r")).unwrap();
        assert!(video(&dir, None, true, None).is_err());
        assert!(apply().is_err());
        let modified = video(&dir, None, false, None).unwrap().current;
        assert_eq!(modified["renderDistance"], "10");
        assert!(
            video(
                &dir,
                Some(Options::from([(
                    "ao".into(),
                    "true\nsensitive:false".into()
                )])),
                false,
                Some(&modified)
            )
            .is_err()
        );
        assert!(
            video(
                &dir,
                Some(Options::from([("maxFps".into(), "60".into())])),
                false,
                Some(&modified)
            )
            .is_err()
        );
    }
}
