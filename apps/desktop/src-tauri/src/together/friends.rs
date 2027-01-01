mod key;
use super::{
    AppState, CommandError, DomainResult, conflict, managed::ensure_dir, rooms::game_label,
};
use crate::tuning::{io, read_bounded, write_atomic};
use chelauncher_together::contacts::{Contact, Friend, Friends};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tauri::State;
use tokio::sync::Mutex;
use uuid::Uuid;

#[derive(Default, Serialize, Deserialize)]
struct Book {
    enabled: bool,
    cards: Vec<String>,
}

impl Book {
    fn load(dir: &Path) -> DomainResult<Self> {
        if !dir.try_exists().map_err(io)? {
            return Ok(Self::default());
        }
        ensure_dir(dir)?;
        let path = dir.join("contacts.json");
        if !path.try_exists().map_err(io)? {
            return Ok(Self::default());
        }
        let book: Self = serde_json::from_slice(&read_bounded(&path, 8192)?)
            .map_err(|_| conflict("Не удалось прочитать список друзей."))?;
        if book.cards.len() > 32 {
            return Err(conflict("Список друзей слишком большой."));
        }
        for text in &book.cards {
            Contact::parse(text)?;
        }
        Ok(book)
    }
    fn save(&self, dir: &Path) -> DomainResult<()> {
        ensure_dir(dir)?;
        write_atomic(
            &dir.join("contacts.json"),
            &serde_json::to_vec(self).map_err(conflict)?,
        )
    }
}

#[derive(Default)]
pub(crate) struct Contacts(Mutex<Option<(Uuid, Friends)>>);

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    enabled: bool,
    card: Option<String>,
    friends: Vec<Friend>,
}
impl View {
    fn from(service: &Friends) -> Self {
        Self {
            enabled: true,
            card: service.card(),
            friends: service.list(),
        }
    }
}
fn path(state: &AppState, id: Uuid) -> DomainResult<PathBuf> {
    if state.maintenance.busy() {
        return Err(conflict("Дождитесь переноса данных."));
    }
    let base = state.paths.profiles.join("friends");
    if base.try_exists().map_err(io)? {
        ensure_dir(&base)?;
    }
    Ok(base.join(id.to_string()))
}

#[tauri::command]
pub(crate) async fn friends_open(
    state: State<'_, AppState>,
    profile_id: Option<Uuid>,
    enabled: Option<bool>,
) -> Result<View, CommandError> {
    let _library = state.operations.access()?;
    let mut active = state.friends.0.lock().await;
    let Some(id) = profile_id else {
        *active = None;
        return Ok(View::default());
    };
    if let Some((current, friends)) = active.as_ref()
        && id == *current
        && enabled != Some(false)
    {
        return Ok(View::from(friends));
    }
    *active = None;
    let dir = path(&state, id)?;
    let mut book = Book::load(&dir)?;
    if let Some(allow) = enabled {
        book.enabled = allow;
    }
    if !book.enabled {
        if enabled.is_some() {
            book.save(&dir)?;
        }
        return Ok(View::default());
    }
    let name = state.profiles.get(id).await?.nickname;
    ensure_dir(&dir)?;
    let friends = Friends::start(key::load(&dir).await?, name, &book.cards).await?;
    if enabled.is_some() {
        book.save(&dir)?;
    }
    let response = View::from(&friends);
    *active = Some((id, friends));
    Ok(response)
}

#[tauri::command]
pub(crate) async fn friends_status(
    state: State<'_, AppState>,
    profile_id: Uuid,
) -> Result<View, CommandError> {
    let active = state.friends.0.lock().await;
    Ok(active
        .as_ref()
        .filter(|(id, _)| *id == profile_id)
        .map_or_else(View::default, |(_, service)| View::from(service)))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Action {
    Add,
    Remove,
    Dismiss,
    Ask,
    Invite,
}

#[tauri::command]
pub(crate) async fn friends_action(
    state: State<'_, AppState>,
    profile_id: Uuid,
    action: Action,
    value: String,
    session_id: Option<Uuid>,
) -> Result<View, CommandError> {
    let _library = state.operations.access()?;
    if value.len() > 128 {
        return Err(conflict("Проверьте код или ник друга.").into());
    }
    let active = state.friends.0.lock().await;
    let (_, service) = active
        .as_ref()
        .filter(|(id, _)| *id == profile_id)
        .ok_or_else(|| conflict("Сначала подключите друзей."))?;
    match action {
        Action::Add => {
            let dir = path(&state, profile_id)?;
            let card = Contact::parse(&value)?;
            service.add(&value)?;
            if let Err(e) = (Book {
                enabled: true,
                cards: service.cards(),
            })
            .save(&dir)
            {
                service.remove(&card.nickname);
                return Err(e.into());
            }
        }
        Action::Remove => {
            let dir = path(&state, profile_id)?;
            let mut book = Book {
                enabled: true,
                cards: service.cards(),
            };
            book.cards
                .retain(|c| Contact::parse(c).is_ok_and(|x| x.nickname != value));
            book.save(&dir)?;
            service.remove(&value);
        }
        Action::Dismiss => service.dismiss(&value),
        Action::Ask => service.notify(&value, None).await?,
        Action::Invite => {
            let session = session_id.ok_or_else(|| conflict("Сначала создайте комнату."))?;
            let instance = state.together.friend_room(session, profile_id)?;
            let game = game_label(&state.instances.get(instance).await?);
            if !service
                .list()
                .iter()
                .any(|f| f.nickname == value && f.online)
            {
                return Err(conflict("Друг сейчас не в сети.").into());
            }
            let code = state.together.with_service(session, |s| s.invite(&value))?;
            if let Err(e) = service.notify(&value, Some((&code, &game))).await {
                let _ = state
                    .together
                    .with_service(session, |s| Ok(s.revoke_unused(&value, &code)));
                return Err(e.into());
            }
        }
    }
    Ok(View::from(service))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_cards_never_bootstrap_contacts() {
        let dir = tempfile::tempdir().unwrap();
        let mut book = Book::load(dir.path()).unwrap();
        assert!(!book.enabled);
        book.cards.push("CT2-not-a-friend".into());
        book.save(dir.path()).unwrap();
        assert!(Book::load(dir.path()).is_err());
    }
}
