//! Two TLS roles. A persistent control connection redeems a one-time invitation
//! and owns the grant. Game connections are independent streams, so rejoining
//! the same world does not require the player to ask for a new code.
use crate::{
    Result, game,
    invites::{self, Control, Member, Secret, SharedRoster},
    network::Network,
    problem,
    tls::{Identity, Peer},
};
use sha2::{Digest, Sha256};
use std::{
    future::Future,
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::{sleep, timeout},
};
use tokio_rustls::{client::TlsStream as ClientStream, server::TlsStream as ServerStream};
use tokio_util::sync::CancellationToken;

pub(super) const CLAIM: u8 = 1;
pub(super) const PREVIEW: u8 = 3;
pub(super) const MAX_MANIFEST: usize = 512 * 1024;
const PLAY: u8 = 2;
const OK: u8 = 0;
const DENIED: u8 = 1;
const MISMATCH: u8 = 2;
const WAIT: Duration = Duration::from_secs(10);

pub(super) async fn serve<F, T>(
    listener: TcpListener,
    network: Option<Network>,
    cancel: CancellationToken,
    handler: F,
) where
    F: Fn(TcpStream) -> T,
    T: Future<Output = io::Result<()>> + Send + 'static,
{
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            ()=cancel.cancelled()=>return,
            _=connections.join_next(), if !connections.is_empty()=>{},
            next=listener.accept()=>{
                let Ok((stream,SocketAddr::V4(peer)))=next else{
                    sleep(Duration::from_millis(100)).await;
                    continue
                };
                if connections.len()>=64||!network.map_or_else(|| *peer.ip()==Ipv4Addr::LOCALHOST,|n|n.contains(*peer.ip())){continue;}
                let _=stream.set_nodelay(true);
                connections.spawn(handler(stream));
            }
        }
    }
}

fn rejected() -> io::Error {
    io::Error::from(ErrorKind::PermissionDenied)
}

pub(super) struct Gateway {
    pub identity: Identity,
    pub roster: SharedRoster,
    pub room: Arc<crate::Room>,
}

enum Route {
    Preview,
    Control(Control),
    Play(Member),
}

async fn validate_invitation<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    tunnel: &mut S,
    roster: &SharedRoster,
    game: &str,
    key: &Secret,
) -> io::Result<String> {
    let len = usize::from(tunnel.read_u8().await?);
    if !(3..=16).contains(&len) {
        return Err(rejected());
    }
    let mut nickname = [0; 16];
    tunnel.read_exact(&mut nickname[..len]).await?;
    let name = std::str::from_utf8(&nickname[..len]).map_err(|_| rejected())?;
    let mut game_id = [0; 32];
    tunnel.read_exact(&mut game_id).await?;
    if !roster.valid_invite(name, key) {
        tunnel.write_u8(DENIED).await?;
        tunnel.flush().await?;
        return Err(rejected());
    }
    if game_id != <[u8; 32]>::from(Sha256::digest(game.as_bytes())) {
        tunnel.write_u8(MISMATCH).await?;
        tunnel
            .write_u8(u8::try_from(game.len()).map_err(|_| rejected())?)
            .await?;
        tunnel.write_all(game.as_bytes()).await?;
        tunnel.flush().await?;
        return Err(rejected());
    }
    Ok(name.to_owned())
}

pub(super) async fn preview<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    socket: &mut S,
    roster: &SharedRoster,
    room: &crate::Room,
    key: &Secret,
) -> io::Result<()> {
    validate_invitation(socket, roster, &room.version, key).await?;
    let data = room.manifest.get().map_or(&[][..], Vec::as_slice);
    socket.write_u8(OK).await?;
    socket
        .write_u32(u32::try_from(data.len()).map_err(|_| rejected())?)
        .await?;
    socket.write_all(data).await?;
    socket.flush().await
}

/// LAN grants authorize new TLS sockets. For QUIC, authorization belongs
/// to the connection itself and no reusable grant crosses the wire.
pub(super) async fn claim<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    tunnel: &mut S,
    roster: &SharedRoster,
    game: &str,
    key: Secret,
    monitor: Option<crate::Monitor>,
) -> io::Result<Control> {
    let player = validate_invitation(tunnel, roster, game, &key).await?;
    let name = player.as_str();
    let grant = invites::secret().map_err(|_| rejected())?;
    let internet = monitor.is_some();
    let ctrl = if let Some(monitor) = monitor {
        roster.claim_with_monitor(name, &key, &grant, Some(monitor))
    } else {
        roster.claim(name, &key, &grant)
    }
    .ok_or_else(rejected)?;
    tunnel.write_u8(OK).await?;
    if !internet {
        tunnel.write_all(&grant).await?;
    }

    tunnel.flush().await?;
    Ok(ctrl)
}

pub(super) async fn redeem<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    socket: &mut S,
    key: Secret,
    nickname: &str,
    game: &str,
) -> Result<()> {
    hello(socket, key, nickname, game, CLAIM).await
}

pub(super) async fn inspect<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    socket: &mut S,
    key: Secret,
    nickname: &str,
    game: &str,
) -> Result<Vec<u8>> {
    hello(socket, key, nickname, game, PREVIEW).await?;
    let len = socket.read_u32().await.map_err(|_| lost())? as usize;
    if len > MAX_MANIFEST {
        return Err(problem("Неверный размер списка модов."));
    }
    let mut data = vec![0; len];
    socket.read_exact(&mut data).await.map_err(|_| lost())?;
    Ok(data)
}

pub(super) async fn inspect_lan(
    peer: Peer,
    key: Secret,
    nickname: &str,
    game: &str,
) -> Result<Vec<u8>> {
    timeout(WAIT, async {
        let mut connection = peer.connect().await?;
        inspect(&mut connection, key, nickname, game).await
    })
    .await
    .map_err(|_| problem("Хозяин не отвечает. Проверьте, что оба компьютера в одной сети."))?
}

async fn hello<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    socket: &mut S,
    key: Secret,
    nickname: &str,
    game: &str,
    command: u8,
) -> Result<()> {
    let mut hello = vec![command];
    hello.extend(key);
    hello.push(u8::try_from(nickname.len()).map_err(|_| lost())?);
    hello.extend(nickname.as_bytes());
    hello.extend(Sha256::digest(game.as_bytes()));
    socket.write_all(&hello).await.map_err(|_| lost())?;
    socket.flush().await.map_err(|_| lost())?;
    match socket.read_u8().await.map_err(|_| lost())? {
        OK => Ok(()),
        MISMATCH => {
            let len = usize::from(socket.read_u8().await.map_err(|_| lost())?);
            let mut expected = vec![0; len];
            socket.read_exact(&mut expected).await.map_err(|_| lost())?;
            let clean = String::from_utf8_lossy(&expected)
                .chars()
                .filter(|c| c.is_ascii_graphic() || *c == ' ')
                .take(140)
                .collect::<String>();
            Err(problem(format!(
                "У хозяина {clean}. Выберите сборку с той же версией игры и загрузчика. Код пока не использован."
            )))
        }
        _ => Err(problem(
            "Код уже использован, отозван или просрочен. Попросите друга создать новый.",
        )),
    }
}

impl Gateway {
    async fn request(&self, stream: TcpStream) -> io::Result<(ServerStream<TcpStream>, Route)> {
        let mut tunnel = self.identity.accept(stream).await?;
        let command = tunnel.read_u8().await?;
        let mut key = [0; 24];
        tunnel.read_exact(&mut key).await?;
        let route = match command {
            PREVIEW => {
                preview(&mut tunnel, &self.roster, &self.room, &key).await?;
                Route::Preview
            }
            CLAIM => Route::Control(
                claim(&mut tunnel, &self.roster, &self.room.version, key, None).await?,
            ),
            PLAY => {
                let member = self.roster.authorize(&key).ok_or_else(rejected)?;
                tunnel.write_u8(OK).await?;
                Route::Play(member)
            }
            _ => return Err(rejected()),
        };
        tunnel.flush().await?;
        Ok((tunnel, route))
    }

    pub async fn handle(self: Arc<Self>, stream: TcpStream) -> io::Result<()> {
        let (mut tunnel, route) = timeout(WAIT, self.request(stream)).await??;
        match route {
            Route::Preview => tunnel.shutdown().await,
            Route::Control(owner) => {
                // A TLS disconnect or missing heartbeat revokes all game sockets.
                loop {
                    tokio::select! {
                        ()=owner.0.cancel.cancelled()=>return Ok(()),
                        result=timeout(Duration::from_secs(25),tunnel.read_u8())=>{
                            if result??!=1{return Err(rejected());}
                            timeout(WAIT,async{
                                tunnel.write_u8(1).await?;
                                tunnel.flush().await
                            }).await??;
                        }
                    }
                }
            }
            Route::Play(member) => tokio::select! {
                biased;
                ()=member.cancel.cancelled()=>Ok(()),
                result=game::forward(tunnel,&self.room,&member.name)=>result,
            },
        }
    }
}

type Connection = ClientStream<TcpStream>;
pub(super) fn lost() -> chelauncher_domain::DomainError {
    problem("Соединение с хозяином прервано. Проверьте сеть и запросите новое приглашение.")
}

pub(super) struct Remote {
    peer: Peer,
    grant: Secret,
}

impl Remote {
    pub async fn redeem(
        peer: Peer,
        key: Secret,
        nickname: &str,
        game: &str,
    ) -> Result<(Connection, Arc<Self>)> {
        timeout(WAIT, async {
            let mut socket = peer.connect().await?;
            redeem(&mut socket, key, nickname, game).await?;
            let mut grant = [0; 24];
            socket.read_exact(&mut grant).await.map_err(|_| lost())?;
            Ok((socket, Arc::new(Self { peer, grant })))
        })
        .await
        .map_err(|_| {
            problem(
                "Время подключения истекло. Проверьте, что оба компьютера в одной локальной сети.",
            )
        })?
    }

    pub async fn handle(self: Arc<Self>, mut local: TcpStream) -> io::Result<()> {
        let mut tunnel = timeout(WAIT, async {
            let mut tunnel = self.peer.connect().await.map_err(io::Error::other)?;
            tunnel.write_u8(PLAY).await?;
            tunnel.write_all(&self.grant).await?;
            tunnel.flush().await?;
            if tunnel.read_u8().await? != OK {
                return Err(rejected());
            }
            Ok(tunnel)
        })
        .await??;
        tokio::io::copy_bidirectional(&mut local, &mut tunnel).await?;
        Ok(())
    }
}

pub(super) async fn heartbeat(mut socket: Connection, meter: &crate::Monitor) -> Result<()> {
    loop {
        let sent = std::time::Instant::now();
        socket.write_u8(1).await.map_err(|_| lost())?;
        socket.flush().await.map_err(|_| lost())?;
        if timeout(WAIT, socket.read_u8())
            .await
            .map_err(|_| lost())?
            .map_err(|_| lost())?
            != 1
        {
            return Err(lost());
        }
        meter.measure(sent.elapsed());
        // While idle detect a closed/revoked connection immediately.
        tokio::select! {
            _=socket.read_u8()=>return Err(lost()),
            ()=sleep(Duration::from_secs(5))=>{}
        }
    }
}
