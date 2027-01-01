//! Session-scoped commands for a host, or a friend joining from a second PC.
use super::{
    AppState, CommandError, DomainResult, InstanceManifest, Internet, Mode, Role, Session, Status,
    conflict, runtime,
};
use chelauncher_together::{Guest, Service};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::Arc;
use tauri::State;
use uuid::Uuid;

pub(super) fn game_label(pack: &InstanceManifest) -> String {
    let base = format!("{} / {:?}", pack.minecraft_version, pack.loader.loader_type);
    pack.loader
        .version
        .as_deref()
        .map_or_else(|| base.clone(), |version| format!("{base} {version}"))
}

fn ready(s: &Status, id: Uuid) -> bool {
    s.active && s.ready && !s.stopping && s.mode == Mode::Offline && s.session_id == Some(id)
}

impl Session {
    /// Relay registration runs alongside Java startup. Failure leaves the
    /// owner playing locally. Dropping the reservation cancels any pending bind.
    pub(super) fn open_internet(self: &Arc<Self>, current: &mut super::Active) -> DomainResult<()> {
        let pending = current
            .service
            .as_ref()
            .ok_or_else(|| conflict("Комната закрыта."))?
            .prepare_internet();
        let cancel = current.cancel.child_token();
        current.share_request = Some(cancel.clone().drop_guard());
        current.status.internet = Some(Internet::Opening);
        current.status.sharing_error = None;
        let session = self.clone();
        tokio::spawn(async move {
            let result = tokio::select! {
                biased;
                () = cancel.cancelled() => return,
                result = pending => result,
            };
            let mut active = session.lock();
            if cancel.is_cancelled() {
                return;
            }
            active.share_request = None;
            let Some(service) = active.service.as_mut() else {
                return;
            };
            match result.and_then(|pending| service.share(pending)) {
                Ok(()) => active.status.internet = Some(Internet::Online),
                Err(error) => {
                    active.status.internet = None;
                    let message = error.to_string();
                    active.status.sharing_error =
                        Some(message.trim_start_matches("conflict: ").to_owned());
                }
            }
        });
        Ok(())
    }

    pub(super) fn friend_room(&self, id: Uuid, profile: Uuid) -> DomainResult<Uuid> {
        let current = self.lock();
        current
            .status
            .instance_id
            .filter(|_| {
                ready(&current.status, id)
                    && current.status.role == Role::Host
                    && current.status.profile_id == Some(profile)
            })
            .ok_or_else(|| conflict("Выберите профиль хозяина комнаты."))
    }
    pub(super) fn with_service<T>(
        &self,
        id: Uuid,
        apply: impl FnOnce(&Service) -> DomainResult<T>,
    ) -> DomainResult<T> {
        let current = self.lock();
        if ready(&current.status, id)
            && current.status.role == Role::Host
            && (current.status.lan.is_some() || current.status.internet == Some(Internet::Online))
            && let Some(s) = &current.service
        {
            return apply(s);
        }
        Err(conflict(
            "Запустите офлайн-комнату и откройте вход по коду.",
        ))
    }

    /// The `WebView` can only choose a running session, never an arbitrary game address.
    pub(crate) fn destination(
        &self,
        instance_id: Uuid,
        profile_id: Uuid,
        session_id: Uuid,
    ) -> DomainResult<SocketAddrV4> {
        let current = self.lock();
        let s = &current.status;
        if !ready(s, session_id) || s.instance_id != Some(instance_id) {
            return Err(conflict(
                "Комната уже закрыта или ещё не готова. Откройте Together заново.",
            ));
        }
        if s.profile_id != Some(profile_id) {
            return Err(conflict(
                "Вернитесь в профиль, с которым вы вошли в комнату.",
            ));
        }
        s.address
            .parse::<SocketAddrV4>()
            .ok()
            .filter(|a| *a.ip() == Ipv4Addr::LOCALHOST && a.port() >= 1024)
            .ok_or_else(|| conflict("Нет локального адреса комнаты."))
    }

    pub(crate) fn add_launch_args(
        &self,
        args: &mut Vec<String>,
        version: &str,
        instance_id: Uuid,
        profile_id: Uuid,
        session_id: Uuid,
    ) -> DomainResult<()> {
        let addr = self.destination(instance_id, profile_id, session_id)?;
        if args.iter().any(|a| {
            a.starts_with("--quickPlay")
                || matches!(a.split('=').next(), Some("--server" | "--port"))
        }) {
            return Err(conflict(
                "Эта сборка уже задаёт параметры входа. Запустите её обычным способом и используйте «Прямое подключение».",
            ));
        }
        // Quick Play replaced --server and --port in 1.20.
        if matches!(
            version.split('.').take(2).collect::<Vec<_>>().as_slice(),
            ["1", "18" | "19"]
        ) {
            args.extend([
                "--server".into(),
                addr.ip().to_string(),
                "--port".into(),
                addr.port().to_string(),
            ]);
        } else {
            args.extend(["--quickPlayMultiplayer".into(), addr.to_string()]);
        }
        Ok(())
    }
}

/// Only the owner of the selected offline room may change access. A second
/// command or a stopped room invalidates any in-flight listener reservation.
#[tauri::command]
pub async fn share_together(
    state: State<'_, AppState>,
    session_id: Uuid,
    address: Option<Ipv4Addr>,
    internet: Option<bool>,
) -> Result<(), CommandError> {
    set_sharing(
        &state.together,
        session_id,
        address,
        internet.unwrap_or(false),
    )
    .await
    .map_err(Into::into)
}

async fn set_sharing(
    session: &Arc<Session>,
    session_id: Uuid,
    address: Option<Ipv4Addr>,
    online: bool,
) -> DomainResult<()> {
    let invalid = || conflict("Откройте свою офлайн-комнату и дождитесь её готовности.");
    let (pending, cancel) = {
        let mut current = session.lock();
        if !ready(&current.status, session_id) || current.status.role != Role::Host {
            return Err(invalid());
        }
        if online && address.is_some() {
            return Err(conflict("Выберите один способ подключения."));
        }
        if !online && address.is_none() {
            current.share_request = None;
            current.service.as_mut().ok_or_else(invalid)?.make_private();
            current.status.lan = None;
            current.status.internet = None;
            current.status.sharing_error = None;
            return Ok(());
        }
        if current.status.lan.is_some()
            || current.status.internet.is_some()
            || current.share_request.is_some()
        {
            return Err(conflict("Вход по коду уже открыт или открывается."));
        }
        let Some(ip) = address else {
            return session.open_internet(&mut current);
        };
        let socket = current
            .service
            .as_ref()
            .ok_or_else(invalid)?
            .prepare_sharing(ip);
        let cancel = current.cancel.child_token();
        current.share_request = Some(cancel.clone().drop_guard());
        (socket, cancel)
    };
    let result = pending.await;
    let mut current = session.lock();
    if cancel.is_cancelled() || !ready(&current.status, session_id) {
        return Err(invalid());
    }
    current.share_request = None;
    let service = current.service.as_mut().ok_or_else(invalid)?;
    service.share(result?)?;
    current.status.sharing_error = None;
    current.status.lan = address;
    Ok(())
}

#[tauri::command]
pub async fn invite_together(
    state: State<'_, AppState>,
    session_id: Uuid,
    nickname: String,
) -> Result<String, CommandError> {
    state
        .together
        .with_service(session_id, |s| s.invite(&nickname))
        .map_err(Into::into)
}

#[tauri::command]
pub async fn revoke_together(
    state: State<'_, AppState>,
    session_id: Uuid,
    nickname: String,
) -> Result<(), CommandError> {
    state
        .together
        .with_service(session_id, |service| {
            service.revoke(&nickname);
            Ok(())
        })
        .map_err(Into::into)
}

#[tauri::command]
pub async fn join_together(
    state: State<'_, AppState>,
    instance_id: Uuid,
    profile_id: Uuid,
    code: String,
) -> Result<(), CommandError> {
    let internet = code.trim().starts_with("CT2-");
    if code.len() > 160 || !(internet || code.trim().starts_with("CT1-")) {
        return Err(
            conflict("Вставьте приглашение из Together целиком, начиная с CT2- или CT1-.").into(),
        );
    }
    let _guard = state.operations.download(Some(instance_id))?;
    let pack = state.instances.get(instance_id).await?;
    runtime::supported(&pack.minecraft_version, &pack.loader)?;
    let game = game_label(&pack);
    let name = state.profiles.get(profile_id).await?.nickname;
    let session = state.together.clone();
    let cancel = session.begin(Status {
        role: Role::Guest,
        instance_id: Some(instance_id),
        profile_id: Some(profile_id),
        nickname: Some(name.clone()),
        internet: internet.then_some(Internet::Opening),
        phase: if internet {
            "Подключаемся через интернет…"
        } else {
            "Проверка приглашения"
        }
        .into(),
        ..Status::default()
    })?;
    tauri::async_runtime::spawn(async move {
        let result = async {
            let guest = tokio::select! {
                ()=cancel.cancelled()=>return Ok(()),
                result=Guest::join(&code,&name,&game)=>result?,
            };
            drop(code);
            {
                let mut current = session.lock();
                if cancel.is_cancelled() {
                    return Ok(());
                }
                current.monitor = guest.monitor();
                current.status.internet = internet.then_some(Internet::Online);
                current.status.address = guest.address().to_string();
                current.status.ready = true;
                current.status.phase = "Вы в комнате".into();
            }
            guest.run(cancel).await
        }
        .await;
        session.finish(result);
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn private_room() -> (Arc<Session>, Uuid) {
        let local = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let port = local.local_addr().unwrap().port();
        drop(local);
        let host = chelauncher_together::Host::prepare(
            "Owner",
            "1.21.1 / Vanilla",
            Ipv4Addr::LOCALHOST,
            port,
            4,
        )
        .await
        .unwrap();
        let room = Arc::new(Session::default());
        room.begin(Status {
            ready: true,
            ..Status::default()
        })
        .unwrap();
        let id = room.lock().status.session_id.unwrap();
        room.lock().service = Some(host.activate());
        (room, id)
    }

    #[tokio::test]
    async fn cancelled_internet_access_never_opens_later() {
        let (room, id) = private_room().await;
        assert!(set_sharing(&room, Uuid::nil(), None, true).await.is_err());
        assert!(
            set_sharing(&room, id, Some(Ipv4Addr::LOCALHOST), true)
                .await
                .is_err()
        );
        room.lock().status.mode = Mode::Microsoft;
        assert!(set_sharing(&room, id, None, true).await.is_err());
        room.lock().status.mode = Mode::Offline;
        set_sharing(&room, id, None, true).await.unwrap();
        assert_eq!(room.lock().status.internet, Some(Internet::Opening));
        assert!(set_sharing(&room, id, None, true).await.is_err());
        assert!(room.with_service(id, |s| s.invite("Friend")).is_err());
        set_sharing(&room, id, None, false).await.unwrap();
        tokio::task::yield_now().await;
        assert!(room.lock().status.internet.is_none());
        assert!(room.lock().share_request.is_none());
        assert!(
            room.lock()
                .service
                .as_ref()
                .unwrap()
                .invite("Friend")
                .is_err()
        );
        set_sharing(&room, id, None, true).await.unwrap();
        room.stop();
        room.finish(Ok(()));
        tokio::task::yield_now().await;
        assert!(room.lock().status.internet.is_none());
        assert!(!room.running());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "uses the configured public relay with synthetic profiles"]
    async fn internet_session_from_desktop() {
        let (room, id) = private_room().await;
        set_sharing(&room, id, None, true).await.unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            while room.lock().status.internet == Some(Internet::Opening) {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(room.lock().status.internet, Some(Internet::Online));
        let code = room.with_service(id, |s| s.invite("Friend")).unwrap();
        assert!(code.starts_with("CT2-"));
        assert!(
            !serde_json::to_string(&room.lock().status)
                .unwrap()
                .contains(&code)
        );
        let guest = Guest::join(&code, "Friend", "1.21.1 / Vanilla")
            .await
            .unwrap();
        assert!(guest.address().ip().is_loopback());
        assert!(guest.monitor().is_some());
        assert!(
            room.with_service(id, |s| Ok(s.participants()[0].connected))
                .unwrap()
        );
        let visitor = tokio::spawn(guest.run(tokio_util::sync::CancellationToken::new()));
        set_sharing(&room, id, None, false).await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(40), visitor)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
        assert!(room.lock().status.ready);
        assert!(room.with_service(id, |s| s.invite("Other")).is_err());
    }

    #[test]
    fn only_a_current_ready_loopback_session_can_start_the_game() {
        let room = Session::default();
        let pack = Uuid::new_v4();
        let profile = Uuid::new_v4();
        room.begin(Status {
            instance_id: Some(pack),
            profile_id: Some(profile),
            address: "127.0.0.1:53123".to_owned(),
            ..Status::default()
        })
        .unwrap();
        let id = room.lock().status.session_id.unwrap();
        assert!(room.destination(pack, profile, id).is_err());
        room.line(b"Done (4s)!");
        assert!(room.destination(pack, profile, id).is_ok());
        assert!(room.with_service(id, |_| Ok(())).is_err());
        for (i, p, s) in [
            (Uuid::nil(), profile, id),
            (pack, Uuid::nil(), id),
            (pack, profile, Uuid::nil()),
        ] {
            assert!(room.destination(i, p, s).is_err());
        }
        for version in ["1.18.2", "1.19.4", "1.20", "1.20.1", "1.21.1", "26.3"] {
            let mut args = vec![];
            room.add_launch_args(&mut args, version, pack, profile, id)
                .unwrap();
            if version.starts_with("1.1") {
                assert_eq!(args, ["--server", "127.0.0.1", "--port", "53123"]);
            } else {
                assert_eq!(args, ["--quickPlayMultiplayer", "127.0.0.1:53123"]);
            }
            assert!(
                room.add_launch_args(&mut args, version, pack, profile, id)
                    .is_err()
            );
        }
        room.lock().status.mode = Mode::Microsoft;
        assert!(room.destination(pack, profile, id).is_err());
        room.lock().status.mode = Mode::Offline;
        room.lock().status.address = "192.168.10.5:25565".into();
        assert!(room.destination(pack, profile, id).is_err());
        room.stop();
        assert!(room.destination(pack, profile, id).is_err());
        room.finish(Ok(()));
        assert!(!room.running());
    }
}
