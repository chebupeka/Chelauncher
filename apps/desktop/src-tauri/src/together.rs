//! One host or guest session. Offline rooms have their own world and a
//! loopback-only Java process. The Microsoft mode keeps its original server.
mod backup;
pub(super) mod friends;
mod managed;
pub(super) mod rooms;
mod rules;
pub(super) mod runtime;
pub(super) mod sync;

use super::{
    AppState, CommandError,
    tuning::{conflict, io},
};
use chelauncher_content::{ServerPlan, server_plan};
use chelauncher_domain::{Result as DomainResult, instance::InstanceManifest};
use chelauncher_together::{Host, LanChoice, Participant, Service, addresses, network_choices};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    net::{Ipv4Addr, SocketAddr, UdpSocket},
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard},
};
use tauri::State;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Offline,
    Microsoft,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum Role {
    #[default]
    Host,
    Guest,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
enum Internet {
    Opening,
    Online,
    Reconnecting,
}

#[derive(Default, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    active: bool,
    ready: bool,
    stopping: bool,
    instance_id: Option<Uuid>,
    session_id: Option<Uuid>,
    mode: Mode,
    role: Role,
    lan: Option<Ipv4Addr>,
    internet: Option<Internet>,
    link: Option<chelauncher_together::Link>,
    sharing_error: Option<String>,
    nickname: Option<String>,
    profile_id: Option<Uuid>,
    participants: Vec<Participant>,
    visits: Vec<chelauncher_together::Visit>,
    address: String,
    phase: String,
    log: VecDeque<String>,
    error: Option<String>,
}
#[derive(Default)]
struct Active {
    status: Status,
    service: Option<Service>,
    share_request: Option<tokio_util::sync::DropGuard>,
    monitor: Option<chelauncher_together::Monitor>,
    cancel: CancellationToken,
}
#[derive(Default)]
pub struct Session(Mutex<Active>);
impl Session {
    fn lock(&self) -> MutexGuard<'_, Active> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub fn hosting(&self, id: Uuid) -> bool {
        let s = self.lock();
        s.status.active && s.status.instance_id == Some(id)
    }
    pub fn running(&self) -> bool {
        self.lock().status.active
    }
    fn phase(&self, next: &str) {
        let mut current = self.lock();
        if !current.status.stopping {
            next.clone_into(&mut current.status.phase);
        }
    }
    fn begin(&self, opening: Status) -> DomainResult<CancellationToken> {
        let mut current = self.lock();
        if current.status.active {
            return Err(conflict("Сначала завершите текущий сеанс Together."));
        }
        current.status = Status {
            active: true,
            session_id: Some(Uuid::new_v4()),
            ..opening
        };
        current.share_request = None;
        current.monitor = None;
        current.cancel = CancellationToken::new();
        Ok(current.cancel.clone())
    }
    fn finish(&self, result: DomainResult<()>) {
        let mut current = self.lock();
        if let Some(service) = current.service.take() {
            current.status.visits = service.visits();
        }
        current.share_request = None;
        current.monitor = None;
        if current.status.role == Role::Host {
            current.status.internet = None;
        }
        current.status.active = false;
        current.status.stopping = false;
        current.status.ready = false;
        let guest = current.status.role == Role::Guest;
        current.status.phase = if guest {
            "Вы вышли из комнаты"
        } else {
            "Сервер остановлен"
        }
        .into();
        if !current.cancel.is_cancelled()
            && let Err(e) = result
        {
            let description = e.to_string();
            current.status.error = Some(
                description
                    .strip_prefix("conflict: ")
                    .unwrap_or(&description)
                    .to_owned(),
            );
            current.status.phase = if guest {
                "Сеанс завершён"
            } else {
                "Запуск завершился с ошибкой"
            }
            .into();
        }
    }
    fn line(&self, bytes: &[u8]) {
        let mut current = self.lock();
        let status = &mut current.status;
        let line: String = String::from_utf8_lossy(bytes)
            .chars()
            .filter(|c| !c.is_control())
            .take(480)
            .collect();
        if line.contains("Done (") && !status.stopping {
            status.phase = "Сервер работает".into();
            status.ready = true;
        }
        if !line.is_empty() {
            // Chat echoed by a server or mod is untrusted. Do not copy
            // invitations into the session status or the UI log.
            let line = if line.contains("CT1-") || line.contains("CT2-") {
                "[Сообщение с кодом скрыто]".into()
            } else {
                line
            };
            if status.log.len() >= 60 {
                status.log.pop_front();
            }
            status.log.push_back(line);
        }
    }
    fn stop(&self) {
        let mut current = self.lock();
        if current.status.active {
            current.status.stopping = true;
            current.status.ready = false;
            current.service = None;
            current.share_request = None;
            current.status.phase = if current.status.role == Role::Guest {
                "Выход из комнаты"
            } else {
                "Сохраняем мир…"
            }
            .into();
            current.cancel.cancel();
        }
    }
}

fn lan_address() -> Option<Ipv4Addr> {
    // UDP connect only selects a route. No datagram is transmitted.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    if let SocketAddr::V4(address) = socket.local_addr().ok()?
        && address.ip().is_private()
    {
        Some(*address.ip())
    } else {
        None
    }
}

#[tauri::command]
pub fn together_networks() -> Vec<LanChoice> {
    network_choices(lan_address())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    plan: ServerPlan,
    lan: Option<Ipv4Addr>,
    networks: Vec<LanChoice>,
    stamp: String,
}
async fn preview(
    state: &AppState,
    id: Uuid,
    omit: Vec<String>,
) -> DomainResult<(Preview, InstanceManifest, PathBuf)> {
    let pack = state.instances.get(id).await?;
    runtime::supported(&pack.minecraft_version, &pack.loader)?;
    let dir = state.launch.instance_game_directory(id).await?.join("mods");
    let loader = pack.loader.clone();
    let version = pack.minecraft_version.clone();
    let path = dir.clone();
    let plan = tokio::task::spawn_blocking(move || server_plan(&path, &loader, &version, &omit))
        .await
        .map_err(conflict)??;
    let data = serde_json::to_vec(&(id, &pack.minecraft_version, &pack.loader, &plan))
        .map_err(conflict)?;
    let stamp = hex::encode(Sha256::digest(data));
    let networks = together_networks();
    let lan = networks.first().map(|network| network.address);
    Ok((
        Preview {
            plan,
            lan,
            networks,
            stamp,
        },
        pack,
        dir,
    ))
}

#[tauri::command]
pub async fn together_preview(
    state: State<'_, AppState>,
    instance_id: Uuid,
    omit: Vec<String>,
) -> Result<Preview, CommandError> {
    let _guard = state.operations.download(Some(instance_id))?;
    let (info, _, _) = preview(&state, instance_id, omit).await?;
    Ok(info)
}

#[tauri::command]
pub async fn together_folder(
    state: State<'_, AppState>,
    instance_id: Uuid,
    mode: Mode,
) -> Result<(), CommandError> {
    let _library = state.operations.access()?;
    let pack = state.instances.get(instance_id).await?;
    let dir = runtime::directory(&state, &pack, mode)?;
    managed::ensure_dir(&dir)?;
    super::open_directory(&dir).await
}

#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub fn together_status(state: State<'_, AppState>) -> Status {
    let s = state.together.lock();
    let mut status = s.status.clone();
    if let Some(portal) = s.service.as_ref() {
        status.participants = portal.participants();
        status.visits = portal.visits();
        if status.internet == Some(Internet::Online) && !portal.relay_online() {
            status.internet = Some(Internet::Reconnecting);
        }
    }
    status.link = s
        .monitor
        .as_ref()
        .and_then(chelauncher_together::Monitor::link);
    status
}
#[tauri::command]
#[expect(
    clippy::needless_pass_by_value,
    reason = "Tauri injects State by value"
)]
pub fn stop_together(state: State<'_, AppState>) {
    state.together.stop();
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    instance_id: Uuid,
    #[serde(default)]
    mode: Mode,
    profile_id: Option<Uuid>,
    stamp: String,
    omit: Vec<String>,
    address: Ipv4Addr,
    #[serde(default)]
    internet: bool,
    port: u16,
    players: u8,
    #[serde(default)]
    rules: rules::Rules,
    memory_mib: u32,
    accept_eula: bool,
}
#[tauri::command]
pub async fn start_together(
    state: State<'_, AppState>,
    options: Options,
) -> Result<(), CommandError> {
    let _library = state.operations.access()?;
    if !options.accept_eula {
        return Err(conflict("Ознакомьтесь с EULA Minecraft и подтвердите согласие.").into());
    }
    if options.internet && (options.mode != Mode::Offline || options.address != Ipv4Addr::LOCALHOST)
    {
        return Err(conflict(
            "Для приглашений через интернет выберите офлайн-профиль и локальный адрес игры.",
        )
        .into());
    }
    if options.address != Ipv4Addr::LOCALHOST && !addresses().contains(&options.address) {
        return Err(conflict("Сменился адрес сети. Обновите список.").into());
    }
    options.rules.validate()?;
    managed::validate(options.address, options.port, options.players)?;
    let owner = if options.mode == Mode::Offline {
        let id = options
            .profile_id
            .ok_or_else(|| conflict("Для офлайн-комнаты выберите профиль."))?;
        Some(state.profiles.get(id).await?)
    } else {
        None
    };
    if state
        .physical_memory_mib
        .get()
        .is_some_and(|&n| u64::from(options.memory_mib) + 1024 > n)
    {
        return Err(
            conflict("Уменьшите память сервера, чтобы оставить системе не менее 1024 МБ.").into(),
        );
    }
    if !(1024..=8192).contains(&options.memory_mib) {
        return Err(conflict("Выберите от 1 до 8 ГиБ памяти для сервера.").into());
    }
    let state = state.inner().clone();
    let client_ip = if options.mode == Mode::Offline {
        Ipv4Addr::LOCALHOST
    } else {
        options.address
    };
    let cancel = state.together.begin(Status {
        instance_id: Some(options.instance_id),
        mode: options.mode,
        address: format!("{client_ip}:{}", options.port),
        lan: options.address.is_private().then_some(options.address),
        profile_id: owner.as_ref().map(|p| p.profile_id),
        nickname: owner.as_ref().map(|p| p.nickname.clone()),
        phase: "Проверяем сборку…".into(),
        ..Status::default()
    })?;
    let session = state.together.clone();
    tauri::async_runtime::spawn(async move {
        let result = run(&state, options, owner.map(|p| p.nickname), cancel).await;
        session.finish(result);
    });
    Ok(())
}

async fn read_output(mut reader: impl AsyncRead + Unpin, session: Arc<Session>) {
    let mut buffer = [0u8; 4096];
    let mut line = Vec::new();
    while let Ok(n) = reader.read(&mut buffer).await {
        if n == 0 {
            break;
        }
        for &b in &buffer[..n] {
            if b == b'\n' {
                session.line(&line);
                line.clear();
            } else if line.len() < 2048 {
                line.push(b);
            }
        }
    }
    if !line.is_empty() {
        session.line(&line);
    }
}
async fn run(
    state: &AppState,
    options: Options,
    owner: Option<String>,
    cancel: CancellationToken,
) -> DomainResult<()> {
    let guard = state.operations.launch(Some(options.instance_id))?;
    let (info, pack, source) = preview(state, options.instance_id, options.omit).await?;
    if info.stamp != options.stamp {
        return Err(conflict("Состав сборки изменился. Обновите список модов."));
    }
    if !info.plan.issues.is_empty() {
        return Err(conflict(info.plan.issues.join("\n")));
    }
    let dir = runtime::directory(state, &pack, options.mode)?;
    let (java, args) = runtime::prepare(state, &pack, &dir, &cancel).await?;
    if cancel.is_cancelled() {
        return Ok(());
    }
    let host = if let Some(owner) = owner.as_deref() {
        Some(
            Host::prepare(
                owner,
                &rooms::game_label(&pack),
                options.address,
                options.port,
                options.players,
            )
            .await?,
        )
    } else {
        None
    };
    let (bind, port) = host.as_ref().map_or((options.address, options.port), |h| {
        (Ipv4Addr::LOCALHOST, h.game_port())
    });
    let mut props = managed::properties(options.mode, bind, port, options.players)?;
    props.push_str(&options.rules.properties()?);
    state.together.phase("Сохраняем мир…");
    let worlds = crate::worlds::Worlds::from_room(
        &state.paths.root,
        &dir,
        pack.id,
        options.mode == Mode::Offline,
    );
    crate::worlds::automatic(state, worlds.clone(), cancel.clone()).await?;
    state.together.phase("Проверяем моды…");
    let location = dir.clone();
    let token = cancel.clone();
    let client_pack = pack.clone();
    let inventory = tokio::task::spawn_blocking(move || {
        managed::sync_mods(&source, &location, &info.plan, &token)?;
        managed::configure(&location, &props, options.accept_eula)?;
        owner
            .as_deref()
            .map(|name| sync::publish(&location, &source, &client_pack, name))
            .transpose()
    })
    .await
    .map_err(conflict)??;
    if let (Some(host), Some(data)) = (&host, inventory) {
        host.set_manifest(data)?;
    }
    drop(guard);
    if cancel.is_cancelled() {
        return Ok(());
    }
    state.together.phase("Открываем мир…");
    if let Some(host) = host {
        let mut current = state.together.lock();
        if cancel.is_cancelled() {
            return Ok(());
        }
        current.service = Some(host.activate());
        if options.internet {
            state.together.open_internet(&mut current)?;
        }
    }
    let child = runtime::command(&java, &dir)
        .args(["-Xms512M", &format!("-Xmx{}M", options.memory_mib)])
        .args(args)
        .arg("nogui")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(io)?;
    supervise(child, state.together.clone(), &cancel).await?;
    crate::worlds::automatic(state, worlds, CancellationToken::new()).await
}

async fn supervise(
    mut child: tokio::process::Child,
    session: Arc<Session>,
    cancel: &CancellationToken,
) -> DomainResult<()> {
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| conflict("Сервер не принимает команды."))?;
    let output = child
        .stdout
        .take()
        .ok_or_else(|| conflict("Нет журнала сервера."))?;
    let errors = child
        .stderr
        .take()
        .ok_or_else(|| conflict("Нет журнала ошибок."))?;
    let mut stdout = tokio::spawn(read_output(output, session.clone()));
    let mut stderr = tokio::spawn(read_output(errors, session.clone()));
    let exit = tokio::select! {
        result=child.wait()=>result.map_err(io)?,
        ()=cancel.cancelled()=>{
            // Minecraft flushes the world on stop. Never terminate it just because saving is slow.
            if stdin.write_all(b"stop\n").await.is_err() || stdin.flush().await.is_err() {
                session.line("Не удалось передать команду stop. Ожидаем выхода процесса.".as_bytes());
            }
            drop(stdin);
            child.wait().await.map_err(io)?
        }
    };
    // Drain both streams after exit, including the final save or failure message.
    // A mod may leave a pipe open in a descendant, so bound only this drain.
    if tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let _ = tokio::join!(&mut stdout, &mut stderr);
    })
    .await
    .is_err()
    {
        stdout.abort();
        stderr.abort();
    }
    if !exit.success() {
        let message = format!(
            "Процесс сервера завершился ({exit}). Проверьте последние сообщения и logs/latest.log в папке сервера."
        );
        if cancel.is_cancelled() {
            session.lock().status.error = Some(message.clone());
        }
        return Err(conflict(message));
    }
    if !cancel.is_cancelled() && !session.lock().status.ready {
        return Err(conflict(
            "Сервер остановился до сообщения о готовности. Проверьте журнал запуска.",
        ));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "subprocess fixture invoked by server_lifecycle"]
    fn server_fixture() {
        use std::io::Write;
        if std::env::var("CHELAUNCHER_MOCK_SERVER").as_deref() != Ok("test") {
            return;
        }
        println!("[Server thread/INFO] Done (1.0s)! For help, type help");
        std::io::stdout().flush().unwrap();
        let mut line = String::new();
        std::io::stdin().read_line(&mut line).unwrap();
        assert_eq!(line.trim(), "stop");
        eprintln!("saving world");
        println!("save complete");
    }

    #[tokio::test]
    async fn server_lifecycle() {
        let root = tempfile::tempdir().unwrap();
        let session = Arc::new(Session::default());
        let cancel = session
            .begin(Status {
                instance_id: Some(Uuid::new_v4()),
                address: "127.0.0.1:25565".into(),
                ..Status::default()
            })
            .unwrap();
        let child = runtime::command(&std::env::current_exe().unwrap(), root.path())
            .env("CHELAUNCHER_MOCK_SERVER", "test")
            .args([
                "--exact",
                "together::tests::server_fixture",
                "--ignored",
                "--nocapture",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stop = session.clone();
        let result=tokio::time::timeout(std::time::Duration::from_secs(45),async {
            let process=supervise(child,session.clone(),&cancel);
            tokio::pin!(process);
            tokio::select! {
                early=&mut process => panic!("Fixture ended too soon: {early:?}"),
                ()=async {
                    while !stop.lock().status.ready { tokio::time::sleep(std::time::Duration::from_millis(25)).await; }
                } => {stop.stop(); process.await}
            }
        }).await.expect("test process timed out");
        assert!(result.is_ok(), "{result:?}");
        session.finish(result);
        assert!(!session.running());
        let current = session.lock();
        assert!(
            current
                .status
                .log
                .iter()
                .any(|s| s.contains("saving world"))
        );
        assert!(
            current
                .status
                .log
                .iter()
                .any(|s| s.contains("save complete"))
        );
        assert!(current.status.error.is_none());
    }

    #[test]
    fn unique_session_cancellation_and_ring_buffer() {
        let s = Session::default();
        let id = Uuid::new_v4();
        let cancel = s
            .begin(Status {
                instance_id: Some(id),
                address: "127.0.0.1:25565".into(),
                ..Status::default()
            })
            .unwrap();
        assert!(s.begin(Status::default()).is_err());
        for _ in 0..87 {
            s.line(b"progress");
        }
        s.line(b"CT2-hidden");
        s.line(b"CT1-hidden");
        assert!(
            !serde_json::to_string(&s.lock().status)
                .unwrap()
                .contains("hidden")
        );
        s.line(b"Done (4s)!");
        assert!(s.lock().status.ready);
        assert_eq!(s.lock().status.log.len(), 60);
        s.stop();
        assert!(cancel.is_cancelled());
        s.finish(Ok(()));
        assert!(!s.running());
    }
}
