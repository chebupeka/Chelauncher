//! Chelauncher Together for local networks and internet invitations. The Java server only
//! sees loopback connections. Public addresses, DNS names and unauthenticated
//! game sockets are never accepted by the LAN listener.
mod adapters;
pub mod contacts;
mod game;
mod internet;
mod invites;
mod network;
mod presence;
mod tls;
mod transport;

pub use adapters::{LanChoice, network_choices};
pub use internet::{Link, Monitor};
pub use invites::Participant;
pub use network::addresses;
pub use presence::Visit;

use chelauncher_domain::{DomainError, Result, profile::validate_nickname};
use invites::{InternetTicket, Roster, Ticket};
use network::Network;
use std::{
    fmt,
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
};
use tls::{Identity, Peer};
use tokio::net::TcpListener;
use tokio_rustls::client::TlsStream;
use tokio_util::sync::{CancellationToken, DropGuard};
use transport::{Gateway, Remote, heartbeat, serve};

fn problem(msg: impl Into<String>) -> DomainError {
    DomainError::Conflict(msg.into())
}

fn validate(name: &str, game: &str) -> Result<()> {
    validate_nickname(name).map_err(|_| problem("Выберите офлайн-профиль с допустимым ником."))?;
    if game.is_empty()
        || game.len() > 140
        || !game.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
    {
        return Err(problem("Не удалось определить версию сборки."));
    }
    Ok(())
}

async fn listener(ip: Ipv4Addr, port: u16) -> Result<TcpListener> {
    TcpListener::bind(SocketAddrV4::new(ip, port))
        .await
        .map_err(|_| {
            if port == 0 {
                problem("Нет свободного локального порта для игры.")
            } else {
                problem(format!(
                    "Порт {port} занят или недоступен. Выберите другой порт."
                ))
            }
        })
}

fn local_port(socket: &TcpListener) -> Result<u16> {
    Ok(socket
        .local_addr()
        .map_err(|_| problem("Не удалось получить порт комнаты."))?
        .port())
}

/// The local game and profile live for the whole session. Each new period
/// of sharing has an independent certificate, guest list and cancellation.
struct Room {
    owner: String,
    version: String,
    port: u16,
    players: u8,
    backend: u16,
    manifest: std::sync::OnceLock<Vec<u8>>,
    presence: presence::Presence,
}

/// A reservation belongs to one host. No invitations until committed.
pub struct Sharing {
    room: Arc<Room>,
    listener: Entrance,
}
enum Entrance {
    Lan(Network, TcpListener, Identity),
    Internet(iroh::Endpoint),
}
impl fmt::Debug for Sharing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sharing").finish_non_exhaustive()
    }
}
impl Sharing {
    async fn reserve(room: Arc<Room>, network: Network) -> Result<Self> {
        let socket = listener(network.ip, room.port).await?;
        Self::new(room, network, socket)
    }

    fn new(room: Arc<Room>, network: Network, socket: TcpListener) -> Result<Self> {
        Ok(Self {
            room,
            listener: Entrance::Lan(network, socket, Identity::new()?),
        })
    }

    fn start(self) -> Admission {
        let room = self.room;
        let stop = CancellationToken::new();
        let roster = Arc::new(Roster::new(&room.owner, room.players, stop.clone()));
        let endpoint = match self.listener {
            Entrance::Lan(network, socket, identity) => {
                let pin = identity.pin();
                let gate = Arc::new(Gateway {
                    identity,
                    roster: roster.clone(),
                    room: room.clone(),
                });
                tokio::spawn(serve(socket, Some(network), stop.clone(), move |s| {
                    gate.clone().handle(s)
                }));
                Destination::Lan(SocketAddrV4::new(network.ip, room.port), pin)
            }
            Entrance::Internet(endpoint) => {
                tokio::spawn(internet::serve(
                    endpoint.clone(),
                    room,
                    roster.clone(),
                    stop.clone(),
                ));
                Destination::Internet(endpoint)
            }
        };
        Admission {
            endpoint,
            roster,
            _shutdown: stop.drop_guard(),
        }
    }
}
enum Destination {
    Lan(SocketAddrV4, tls::Pin),
    Internet(iroh::Endpoint),
}
struct Admission {
    endpoint: Destination,
    roster: Arc<Roster>,
    _shutdown: DropGuard,
}

/// The game port stays reserved until immediately before spawning the Java process.
pub struct Host {
    room: Arc<Room>,
    local: TcpListener,
    backend: TcpListener,
    remote: Option<Sharing>,
}

impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Host")
            .field("sharing", &self.remote.is_some())
            .finish_non_exhaustive()
    }
}

impl Host {
    /// Reserve a loopback entrance for the owner and optionally a single LAN interface.
    pub async fn prepare(
        owner: &str,
        game: &str,
        ip: Ipv4Addr,
        port: u16,
        players: u8,
    ) -> Result<Self> {
        validate(owner, game)?;
        if port < 1024 || !(2..=16).contains(&players) {
            return Err(problem("Проверьте порт и число мест."));
        }
        let local = listener(Ipv4Addr::LOCALHOST, port).await?;
        let backend = listener(Ipv4Addr::LOCALHOST, 0).await?;
        let room = Arc::new(Room {
            owner: owner.to_owned(),
            version: game.to_owned(),
            port,
            players,
            backend: local_port(&backend)?,
            manifest: std::sync::OnceLock::new(),
            presence: presence::Presence::default(),
        });
        let remote = if ip == Ipv4Addr::LOCALHOST {
            None
        } else {
            Some(Sharing::reserve(room.clone(), network::host(ip)?).await?)
        };
        Ok(Self {
            room,
            local,
            backend,
            remote,
        })
    }

    /// Accessible only to a valid, unconsumed nickname-bound invitation.
    /// The server may not change this list during an active session.
    pub fn set_manifest(&self, data: Vec<u8>) -> Result<()> {
        if data.len() > transport::MAX_MANIFEST {
            return Err(problem("Слишком большой список модов."));
        }
        self.room
            .manifest
            .set(data)
            .map_err(|_| problem("Список уже задан."))
    }

    /// The caller must bind the game server to 127.0.0.1 and this port.
    pub fn game_port(&self) -> u16 {
        self.room.backend
    }

    /// Release the game port, leaving both entrance sockets reserved and supervised.
    pub fn activate(self) -> Service {
        let stop = CancellationToken::new();
        let room = self.room.clone();
        tokio::spawn(serve(self.local, None, stop.clone(), move |stream| {
            let room = room.clone();
            async move { game::forward(stream, &room, &room.owner).await }
        }));
        let admission = self.remote.map(Sharing::start);
        drop(self.backend);
        Service {
            room: self.room,
            admission,
            _shutdown: stop.drop_guard(),
        }
    }
}

/// Dropping this handle terminates the listeners and any existing guest sessions.
pub struct Service {
    room: Arc<Room>,
    admission: Option<Admission>,
    _shutdown: DropGuard,
}
impl fmt::Debug for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Service")
            .field("sharing", &self.admission.is_some())
            .finish_non_exhaustive()
    }
}
impl Service {
    /// Reserve the listener without holding the desktop session lock across an await.
    pub fn prepare_sharing(
        &self,
        ip: Ipv4Addr,
    ) -> impl Future<Output = Result<Sharing>> + Send + use<> {
        let room = self.room.clone();
        async move { Sharing::reserve(room, network::host(ip)?).await }
    }

    pub fn prepare_internet(&self) -> impl Future<Output = Result<Sharing>> + Send + use<> {
        let room = self.room.clone();
        async move {
            Ok(Sharing {
                room,
                listener: Entrance::Internet(internet::host().await?),
            })
        }
    }

    pub fn relay_online(&self) -> bool {
        matches!(&self.admission, Some(Admission {endpoint: Destination::Internet(ep), ..}) if internet::relay(ep).is_some())
    }

    pub fn share(&mut self, pending: Sharing) -> Result<()> {
        if self.admission.is_some() || !Arc::ptr_eq(&self.room, &pending.room) {
            return Err(problem("Комната изменилась. Откройте её заново."));
        }
        self.admission = Some(pending.start());
        Ok(())
    }

    /// Drop the entire guest side, including pending invitations. The owner's
    /// already connected game and the Java server keep running.
    pub fn make_private(&mut self) {
        self.admission = None;
    }

    pub fn invite(&self, name: &str) -> Result<String> {
        let access = self
            .admission
            .as_ref()
            .ok_or_else(|| problem("Сначала откройте вход по коду."))?;
        let name = name.trim();
        match &access.endpoint {
            Destination::Lan(endpoint, pin) => Ok(Ticket {
                endpoint: *endpoint,
                pin: *pin,
                key: access.roster.issue(name)?,
                name: name.into(),
            }
            .encode()),
            Destination::Internet(endpoint) => internet::invite(endpoint, &access.roster, name),
        }
    }
    /// A failed notification can only cancel its own unclaimed ticket.
    pub fn revoke_unused(&self, name: &str, code: &str) -> bool {
        let Ok(key) = InternetTicket::decode(code, name)
            .map(|t| t.key)
            .or_else(|_| Ticket::decode(code, name).map(|t| t.key))
        else {
            return false;
        };
        self.admission
            .as_ref()
            .is_some_and(|a| a.roster.revoke_unused(name, &key))
    }
    pub fn revoke(&self, name: &str) -> bool {
        self.admission
            .as_ref()
            .is_some_and(|access| access.roster.revoke(name))
    }
    pub fn visits(&self) -> Vec<Visit> {
        self.room.presence.visits()
    }
    pub fn participants(&self) -> Vec<Participant> {
        self.admission
            .as_ref()
            .map(|access| access.roster.participants())
            .unwrap_or_default()
    }
}

/// A guest has a loopback address, a control connection and no Java server process.
pub struct Guest {
    local: TcpListener,
    port: u16,
    link: GuestLink,
}
enum GuestLink {
    Lan(Box<TlsStream<tokio::net::TcpStream>>, Arc<Remote>, Monitor),
    Internet(internet::Client),
}
impl fmt::Debug for Guest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Guest")
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}
impl Guest {
    /// Compare a host's mod list without spending the one-time invitation.
    pub async fn inspect(code: &str, name: &str, game: &str) -> Result<Vec<u8>> {
        validate(name, game)?;
        if code.trim().starts_with("CT2-") {
            return internet::inspect(InternetTicket::decode(code, name)?, game).await;
        }
        let ticket = Ticket::decode(code, name)?;
        let source = network::client(*ticket.endpoint.ip())?.ip;
        let peer = Peer {
            endpoint: ticket.endpoint,
            source,
            pin: ticket.pin,
        };
        transport::inspect_lan(peer, ticket.key, &ticket.name, game).await
    }

    pub async fn join(code: &str, name: &str, game: &str) -> Result<Self> {
        validate(name, game)?;
        if code.trim().starts_with("CT2-") {
            let ticket = InternetTicket::decode(code, name)?;
            let local = listener(Ipv4Addr::LOCALHOST, 0).await?;
            let port = local_port(&local)?;
            let client = internet::Client::connect(ticket, game).await?;
            return Ok(Self {
                local,
                port,
                link: GuestLink::Internet(client),
            });
        }
        let ticket = Ticket::decode(code, name)?;
        let net = network::client(*ticket.endpoint.ip())?;
        Self::connect(ticket, net, game).await
    }

    async fn connect(ticket: Ticket, net: Network, game: &str) -> Result<Self> {
        let local = listener(Ipv4Addr::LOCALHOST, 0).await?;
        let port = local_port(&local)?;
        let peer = Peer {
            endpoint: ticket.endpoint,
            source: net.ip,
            pin: ticket.pin,
        };
        let (socket, remote) = Remote::redeem(peer, ticket.key, &ticket.name, game).await?;
        Ok(Self {
            local,
            port,
            link: GuestLink::Lan(Box::new(socket), remote, Monitor::lan()),
        })
    }

    pub fn address(&self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, self.port)
    }

    pub fn monitor(&self) -> Option<Monitor> {
        match &self.link {
            GuestLink::Lan(_, _, meter) => Some(meter.clone()),
            GuestLink::Internet(client) => Some(client.monitor()),
        }
    }

    pub async fn run(self, stop: CancellationToken) -> Result<()> {
        match self.link {
            GuestLink::Internet(client) => client.run(self.local, stop).await,
            GuestLink::Lan(socket, remote, meter) => {
                let serving = serve(self.local, None, stop, move |s| remote.clone().handle(s));
                tokio::select! {
                    ()=serving=>Ok(()),
                    result=heartbeat(*socket,&meter)=>result,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
