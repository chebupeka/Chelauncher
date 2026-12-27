//! Public `MineSkin` catalog. IPC accepts a search term, a cursor or a texture digest.
//! Untrusted responses cannot supply download URLs or file paths.
use super::{
    CommandError, skins,
    tuning::{conflict, write_atomic},
};
use chelauncher_domain::{DomainError, Result as DomainResult};
use serde::{Deserialize, Serialize};
use std::{sync::OnceLock, time::Duration};
use tokio::sync::Semaphore;

static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
static TRANSFERS: Semaphore = Semaphore::const_new(4);

fn hex(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.len()) && value.bytes().all(|c| c.is_ascii_hexdigit())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skin {
    uuid: String,
    name: Option<String>,
    texture: String,
}

#[derive(Serialize)]
pub struct Page {
    skins: Vec<Skin>,
    next: Option<String>,
}

async fn fetch(url: &str, limit: usize) -> DomainResult<Vec<u8>> {
    let _slot = TRANSFERS
        .acquire()
        .await
        .map_err(|_| conflict("Загрузка отменена."))?;
    let client = if let Some(value) = CLIENT.get() {
        value
    } else {
        let created = reqwest::Client::builder()
            .user_agent(concat!(
                "Chelauncher/",
                env!("CARGO_PKG_VERSION"),
                " (Minecraft desktop launcher)"
            ))
            .timeout(Duration::from_secs(18))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|e| conflict(format!("Ошибка сети. {e}")))?;
        CLIENT.get_or_init(|| created)
    };
    let mut response = client.get(url).send().await.map_err(|_| {
        conflict("Не удалось подключиться к каталогу скинов. Попробуйте позже или выберите локальный вариант.")
    })?;
    if response.status().as_u16() == 429 {
        return Err(conflict(
            "Достигнут лимит запросов MineSkin. Подождите перед повторной загрузкой.",
        ));
    }
    if !response.status().is_success() {
        return Err(conflict(format!(
            "Сервис скинов недоступен ({}).",
            response.status()
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| conflict("Не удалось загрузить скин."))?
    {
        if chunk.len() > limit.saturating_sub(bytes.len()) {
            return Err(conflict("Слишком большой ответ каталога."));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn parse_page(bytes: &[u8]) -> DomainResult<Page> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| conflict("Неизвестный ответ MineSkin."))?;
    let skins = value["skins"]
        .as_array()
        .ok_or_else(|| conflict("Не удалось прочитать список MineSkin."))?
        .iter()
        .take(18)
        .filter_map(|v| serde_json::from_value::<Skin>(v.clone()).ok())
        .filter(|s| hex(&s.uuid, 32, 32) && hex(&s.texture, 56, 64))
        .map(|mut s| {
            s.name = s
                .name
                .map(|n| n.chars().filter(|c| !c.is_control()).take(48).collect());
            s
        })
        .collect();
    let next = value
        .pointer("/pagination/next/after")
        .and_then(|v| v.as_str())
        .filter(|s| hex(s, 32, 32))
        .map(str::to_owned);
    Ok(Page { skins, next })
}

fn catalog_url(after: Option<&str>, filter: Option<&str>) -> DomainResult<reqwest::Url> {
    let mut url =
        reqwest::Url::parse("https://api.mineskin.org/v2/skins?size=18").map_err(conflict)?;
    if let Some(query) = filter.map(str::trim).filter(|s| !s.is_empty()) {
        if query.chars().count() > 48 || query.chars().any(char::is_control) {
            return Err(conflict("Поисковый запрос должен содержать до 48 знаков."));
        }
        url.query_pairs_mut().append_pair("filter", query);
    }
    if let Some(cursor) = after {
        if !hex(cursor, 32, 32) {
            return Err(conflict("Некорректная страница."));
        }
        url.query_pairs_mut().append_pair("after", cursor);
    }
    Ok(url)
}

#[tauri::command]
pub async fn wardrobe_page(
    after: Option<String>,
    filter: Option<String>,
) -> Result<Page, CommandError> {
    let url = catalog_url(after.as_deref(), filter.as_deref())?;
    let mut page = parse_page(&fetch(url.as_str(), 256 * 1024).await?)?;
    // Avoid a broken upstream cursor trapping the browser on the same page.
    if page.next == after {
        page.next = None;
    }
    Ok(page)
}

#[tauri::command]
pub async fn wardrobe_texture(texture: String) -> Result<tauri::ipc::Response, CommandError> {
    if !hex(&texture, 56, 64) {
        return Err(conflict("Некорректный адрес скина.").into());
    }
    let bytes = fetch(
        &format!("https://textures.minecraft.net/texture/{texture}"),
        1024 * 1024,
    )
    .await?;
    skins::validate(&bytes)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
pub async fn export_skin(png: Vec<u8>) -> Result<bool, CommandError> {
    skins::validate(&png)?;
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_title("Сохранить скин")
        .add_filter("PNG", &["png"])
        .set_file_name("chelauncher-skin.png")
        .save_file()
        .await
    else {
        return Ok(false);
    };
    if !file
        .path()
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err(DomainError::InvalidInput {
            field: "skin",
            reason: "Укажите расширение .png".into(),
        }
        .into());
    }
    write_atomic(file.path(), &png)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_terms_are_escaped_and_preserved_with_cursor() {
        let id = "e413dd0ab9104a418813c65018445229";
        let url = catalog_url(Some(id), Some(" рыцарь &size=1000 ")).unwrap();
        let pairs = url.query_pairs().collect::<Vec<_>>();
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0].1, "18");
        assert_eq!(pairs[1].1, "рыцарь &size=1000");
        assert_eq!(pairs[2].1, id);
        assert!(catalog_url(None, Some(&"x".repeat(49))).is_err());
        assert!(catalog_url(Some("bad/&after="), None).is_err());
    }

    #[test]
    fn only_accepts_valid_mineskin_cursors_and_textures() {
        let id = "e413dd0ab9104a418813c65018445229";
        let value = serde_json::json!({"skins":[{"uuid":id,"texture":id.repeat(2),"name":null},{"uuid":id,"texture":"../a"}],"pagination":{"next":{"after":id}}});
        let page = parse_page(&serde_json::to_vec(&value).unwrap()).unwrap();
        assert_eq!(page.next.as_deref(), Some(id));
        assert_eq!(page.skins.len(), 1);
        assert!(parse_page(b"{}").is_err());
        assert!(!hex(&format!("{}?x=3", id.repeat(2)), 56, 64));
    }
}
