//! Offline skins: stored next to profiles and handed to `CustomSkinLoader` in the game folder.

use std::path::{Path, PathBuf};

use chelauncher_domain::{
    DomainError, Result,
    profile::{Profile, SkinModel},
};
use serde_json::Value;
use uuid::Uuid;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const MAX_SKIN_BYTES: usize = 1024 * 1024;
const LOCAL_SKIN: &str = "LocalSkin/skins/{USERNAME}.png";
/// The launcher's source in the mod's load list. The mod's own `LocalSkin` source comes after
/// Mojang and skin sites, so a nickname taken there would show someone else's skin.
const LOAD_LIST_ENTRY: &str = "Chelauncher";

/// Accepts classic 64×32, modern 64×64 and their HD multiples up to 1024 pixels wide.
pub fn validate(png: &[u8]) -> Result<()> {
    let invalid = |reason: &str| DomainError::InvalidInput {
        field: "skin",
        reason: reason.into(),
    };
    if png.len() > MAX_SKIN_BYTES {
        return Err(invalid("скин должен быть не больше 1 МБ"));
    }
    // IHDR is always the first chunk: width and height follow its 8-byte header.
    if png.len() < 24 || !png.starts_with(PNG_SIGNATURE) || &png[12..16] != b"IHDR" {
        return Err(invalid("нужен файл PNG"));
    }
    let width = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let height = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    let width_ok = matches!(width, 64 | 128 | 256 | 512 | 1024);
    if !width_ok || !(height == width || height == width / 2) {
        return Err(invalid("скин должен быть 64×64 или 64×32 пикселя"));
    }
    let mut reader =
        image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(16 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| invalid("PNG повреждён или слишком сложный"))?;
    Ok(())
}

pub fn path(directory: &Path, skin_id: Uuid) -> PathBuf {
    directory.join(format!("{skin_id}.png"))
}

pub async fn save(directory: &Path, png: &[u8]) -> Result<Uuid> {
    validate(png)?;
    tokio::fs::create_dir_all(directory)
        .await
        .map_err(io_error)?;
    let skin_id = Uuid::new_v4();
    tokio::fs::write(path(directory, skin_id), png)
        .await
        .map_err(io_error)?;
    Ok(skin_id)
}

pub async fn load(directory: &Path, skin_id: Uuid) -> Result<Option<Vec<u8>>> {
    match tokio::fs::read(path(directory, skin_id)).await {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io_error(error)),
    }
}

/// Puts the profile skin where the `LocalSkin` source of `CustomSkinLoader` looks for it.
pub async fn place_for_game(
    directory: &Path,
    profile: &Profile,
    game_directory: &Path,
) -> Result<()> {
    let data = game_directory.join("CustomSkinLoader");
    let target = data.join(LOCAL_SKIN.replace("{USERNAME}", &profile.nickname));
    match profile.skin_id {
        Some(skin_id) => {
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await.map_err(io_error)?;
            }
            tokio::fs::copy(path(directory, skin_id), &target)
                .await
                .map_err(io_error)?;
            put_first_in_load_list(&data, profile.skin_model).await
        }
        // A removed skin must not keep showing from an earlier launch.
        None => match tokio::fs::remove_file(&target).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io_error(error)),
            _ => Ok(()),
        },
    }
}

/// Makes the launcher skin win over skin sites and wears it with the profile's arm model.
async fn put_first_in_load_list(data: &Path, model: SkinModel) -> Result<()> {
    let entry = load_list_entry(model);
    let config = match tokio::fs::read_to_string(data.join("CustomSkinLoader.json")).await {
        Ok(config) => config,
        // Before its first start the mod has no list yet; it puts extra sources in front of its defaults.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            let extra = data.join("ExtraList");
            tokio::fs::create_dir_all(&extra).await.map_err(io_error)?;
            return tokio::fs::write(
                extra.join(format!("{LOAD_LIST_ENTRY}.json")),
                entry.to_string(),
            )
            .await
            .map_err(io_error);
        }
        Err(error) => return Err(io_error(error)),
    };
    // The mod replaces an unreadable config with its defaults by itself.
    let Ok(config) = serde_json::from_str::<Value>(&config) else {
        return Ok(());
    };
    match with_entry_first(config, entry) {
        Some(config) => tokio::fs::write(
            data.join("CustomSkinLoader.json"),
            serde_json::to_string_pretty(&config).unwrap_or_default(),
        )
        .await
        .map_err(io_error),
        None => Ok(()),
    }
}

fn load_list_entry(model: SkinModel) -> Value {
    serde_json::json!({
        "name": LOAD_LIST_ENTRY,
        "type": "Legacy",
        "checkPNG": false,
        "skin": LOCAL_SKIN,
        "model": match model {
            SkinModel::Classic => "default",
            SkinModel::Slim => "slim",
        },
    })
}

/// The config with the launcher entry first, or `None` when it already is.
fn with_entry_first(mut config: Value, entry: Value) -> Option<Value> {
    let is_ours = |item: &Value| item.get("name").and_then(Value::as_str) == Some(LOAD_LIST_ENTRY);
    let list = config.get_mut("loadlist")?.as_array_mut()?;
    // The mod writes the list back with fields of its own, so only ours are compared.
    let current = list.first().is_some_and(|first| {
        entry.as_object().is_some_and(|fields| {
            fields
                .iter()
                .all(|(key, value)| first.get(key) == Some(value))
        })
    });
    if current && list.iter().filter(|item| is_ours(item)).count() == 1 {
        return None;
    }
    list.retain(|item| !is_ours(item));
    list.insert(0, entry);
    Some(config)
}

#[allow(clippy::needless_pass_by_value)] // Shaped for `map_err`.
fn io_error(error: std::io::Error) -> DomainError {
    DomainError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut data = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgba8(width, height)
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        data.into_inner()
    }

    #[test]
    fn accepts_only_minecraft_skin_sizes() {
        assert!(validate(&png(64, 64)).is_ok());
        assert!(validate(&png(64, 32)).is_ok());
        assert!(validate(&png(128, 128)).is_ok());
        assert!(validate(&png(100, 100)).is_err());
        let mut malformed = png(64, 64);
        assert!(validate(&malformed[..24]).is_err());
        malformed[20..24].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(validate(&malformed).is_err());
        assert!(validate(&png(64, 48)).is_err());
        assert!(validate(b"GIF89a not a png at all!").is_err());
    }

    #[test]
    fn launcher_skin_goes_ahead_of_skin_sites() {
        let config = serde_json::json!({
            "version": "15.1",
            "loadlist": [
                { "name": "Mojang", "type": "MojangAPI" },
                { "name": LOAD_LIST_ENTRY, "type": "Legacy", "model": "default" },
                { "name": "LocalSkin", "type": "Legacy", "skin": LOCAL_SKIN },
            ],
        });
        let config = with_entry_first(config, load_list_entry(SkinModel::Slim)).unwrap();
        let names = config["loadlist"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, [LOAD_LIST_ENTRY, "Mojang", "LocalSkin"]);
        assert_eq!(config["loadlist"][0]["model"], "slim");
        assert_eq!(config["version"], "15.1");

        // The mod's rewrite adds fields; an entry already in place is left alone.
        let mut rewritten = config.clone();
        rewritten["loadlist"][0]["cape"] = Value::Null;
        assert!(with_entry_first(rewritten, load_list_entry(SkinModel::Slim)).is_none());
        assert!(with_entry_first(config, load_list_entry(SkinModel::Classic)).is_some());
    }
}
