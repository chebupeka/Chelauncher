//! A fresh iroh endpoint per sharing period. The ticket pins its public key.
//! One authenticated QUIC connection owns a slot. After the initial exchange
//! every bidirectional stream is a new Java socket, without another round trip.
use crate::{
    Result, Room, game,
    invites::{Control, InternetTicket, SharedRoster},
    problem, transport,
};
use iroh::{
    Endpoint, EndpointAddr, RelayMode, RelayUrl, Watcher,
    endpoint::{Builder, Connection, Incoming, QuicTransportConfig, WeakConnectionHandle, presets},
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional, join},
    net::{TcpListener, TcpStream},
    task::JoinSet,
    time::timeout,
};
use tokio_util::sync::CancellationToken;

const ALPN: &[u8] = b"chelauncher/together/2";
const CONNECT: Duration = Duration::from_secs(25);
const AUTH: Duration = Duration::from_secs(12);
const STREAMS: u32 = 8;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub direct: bool,
    pub rtt_ms: u64,
}

/// Status polling must not keep an abandoned connection alive.
#[derive(Clone, Debug)]
pub struct Monitor(PathMeter);
#[derive(Clone, Debug)]
enum PathMeter {
    Internet(WeakConnectionHandle),
    Lan(Arc<std::sync::atomic::AtomicU64>),
}
impl Monitor {
    pub(super) fn lan() -> Self {
        Self(PathMeter::Lan(Arc::default()))
    }
    pub(super) fn measure(&self, rtt: Duration) {
        if let PathMeter::Lan(value) = &self.0 {
            value.store(
                u64::try_from(rtt.as_micros().div_ceil(1000))
                    .unwrap_or(u64::MAX)
                    .max(1),
                std::sync::atomic::Ordering::Release,
            );
        }
    }
    pub fn link(&self) -> Option<Link> {
        let connection = match &self.0 {
            PathMeter::Internet(handle) => handle.upgrade()?,
            PathMeter::Lan(value) => {
                let rtt_ms = value.load(std::sync::atomic::Ordering::Acquire);
                return (rtt_ms != 0).then_some(Link {
                    direct: true,
                    rtt_ms,
                });
            }
        };
        let paths = connection.paths();
        let path = paths.iter().find(iroh::endpoint::Path::is_selected)?;
        Some(Link {
            direct: path.is_ip(),
            rtt_ms: u64::try_from(path.rtt().as_micros().div_ceil(1000)).ok()?,
        })
    }
}

pub(super) fn relays() -> Result<RelayMode> {
    relay_mode(option_env!("CHELAUNCHER_TOGETHER_RELAYS"))
}

fn relay_mode(list: Option<&str>) -> Result<RelayMode> {
    let Some(list) = list else {
        return Ok(RelayMode::Default);
    };
    let invalid = || problem("В сборке неверно указан ретранслятор Together.");
    let urls = list
        .split(',')
        .map(|value| {
            value
                .trim()
                .parse::<RelayUrl>()
                .ok()
                .filter(|url| {
                    url.scheme() == "https"
                        && url.host().is_some()
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.query().is_none()
                        && url.fragment().is_none()
                        && url.path() == "/"
                })
                .ok_or_else(invalid)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(RelayMode::custom(urls))
}

pub(super) fn tag(url: &RelayUrl) -> [u8; 4] {
    let hash = Sha256::digest(url.to_string().as_bytes());
    [hash[0], hash[1], hash[2], hash[3]]
}

pub(super) fn builder(mode: RelayMode, host: bool) -> Builder {
    // Keep iroh's NAT traversal, path probes and failover defaults. No DNS
    // publishing, UPnP or application datagrams. Bound per-peer buffering.
    let config = QuicTransportConfig::builder()
        .max_concurrent_uni_streams(0u32.into())
        .max_concurrent_bidi_streams(if host { STREAMS } else { 0 }.into())
        .stream_receive_window((2u32 << 20).into())
        .receive_window((4u32 << 20).into())
        .send_window(4 << 20)
        .datagram_receive_buffer_size(None)
        .build();
    let endpoint = Endpoint::builder(presets::Minimal)
        .relay_mode(mode)
        .transport_config(config);
    if host {
        endpoint.alpns(vec![ALPN.to_vec()])
    } else {
        endpoint
    }
}

fn unavailable() -> chelauncher_domain::DomainError {
    problem("Нет связи с ретранслятором Together. Проверьте интернет и повторите попытку.")
}

pub(super) async fn host() -> Result<Endpoint> {
    timeout(CONNECT, async {
        let endpoint = builder(relays()?, true)
            .bind()
            .await
            .map_err(|_| unavailable())?;
        endpoint.online().await;
        Ok(endpoint)
    })
    .await
    .map_err(|_| unavailable())?
}

pub(super) fn relay(endpoint: &Endpoint) -> Option<[u8; 4]> {
    endpoint
        .home_relay_status()
        .get()
        .into_iter()
        .find(iroh::endpoint::RelayStatus::is_connected)
        .map(|status| tag(status.url()))
}

pub(super) fn invite(endpoint: &Endpoint, roster: &SharedRoster, name: &str) -> Result<String> {
    Ok(InternetTicket {
        id: endpoint.id(),
        relay: relay(endpoint).ok_or_else(unavailable)?,
        key: roster.issue(name)?,
        name: name.into(),
    }
    .encode())
}

pub(super) async fn serve(
    endpoint: Endpoint,
    room: Arc<Room>,
    roster: SharedRoster,
    stop: CancellationToken,
) {
    let mut peers = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            () = stop.cancelled() => break,
            _ = peers.join_next(), if !peers.is_empty() => {},
            next = endpoint.accept() => {
                let Some(incoming) = next else { break };
                if peers.len() >= 32 {
                    incoming.refuse();
                    continue;
                }
                peers.spawn(handle(incoming, room.clone(), roster.clone()));
            }
        }
    }
    peers.shutdown().await;
    endpoint.close().await;
}

async fn authenticate(
    connection: &Connection,
    room: &Room,
    roster: &SharedRoster,
) -> io::Result<Option<Control>> {
    let (send, recv) = connection.accept_bi().await.map_err(io::Error::other)?;
    let mut tunnel = join(recv, send);
    let command = tunnel.read_u8().await?;
    if !matches!(command, transport::CLAIM | transport::PREVIEW) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut key = [0; 24];
    tunnel.read_exact(&mut key).await?;
    if command == transport::PREVIEW {
        let result = transport::preview(&mut tunnel, roster, room, &key).await;
        tunnel.shutdown().await?;
        let _ = tunnel.into_inner().1.stopped().await;
        result?;
        return Ok(None);
    }
    let result = transport::claim(
        &mut tunnel,
        roster,
        &room.version,
        key,
        Some(Monitor(PathMeter::Internet(connection.weak_handle()))),
    )
    .await;
    tunnel.shutdown().await?;
    if result.is_err() {
        // Give the peer time to receive a useful rejection before QUIC CLOSE.
        let _ = tunnel.into_inner().1.stopped().await;
    }
    result.map(Some)
}

async fn handle(incoming: Incoming, room: Arc<Room>, roster: SharedRoster) -> io::Result<()> {
    let connection = timeout(AUTH, std::future::IntoFuture::into_future(incoming))
        .await?
        .map_err(io::Error::other)?;
    let Some(control) = timeout(AUTH, authenticate(&connection, &room, &roster)).await?? else {
        return Ok(());
    };
    let mut games = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            () = control.0.cancel.cancelled() => break,
            _ = games.join_next(), if !games.is_empty() => {},
            next = connection.accept_bi() => {
                let Ok((send, recv)) = next else { break };
                if games.len() >= STREAMS as usize { continue; }
                let name = control.0.name.clone();
                let playing = room.clone();
                games.spawn(async move { game::forward(join(recv, send), &playing, &name).await });
            }
        }
    }
    connection.close(0u32.into(), b"closed");
    Ok(())
}

fn destination(ticket: &InternetTicket) -> Result<(RelayMode, EndpointAddr)> {
    let mode = relays()?;
    let relay = mode
        .relay_map()
        .urls::<Vec<_>>()
        .into_iter()
        .find(|url| tag(url) == ticket.relay)
        .ok_or_else(|| {
            problem("Неизвестный ретранслятор. Обновите оба лаунчера и запросите новый код.")
        })?;
    let destination = EndpointAddr::new(ticket.id).with_relay_url(relay);
    Ok((mode, destination))
}
pub(super) async fn inspect(ticket: InternetTicket, game: &str) -> Result<Vec<u8>> {
    let (mode, address) = destination(&ticket)?;
    inspect_at(builder(mode, false), address, ticket, game).await
}
pub(super) async fn inspect_at(
    config: Builder,
    address: EndpointAddr,
    ticket: InternetTicket,
    game: &str,
) -> Result<Vec<u8>> {
    timeout(CONNECT, async {
        let endpoint = config.bind().await.map_err(|_| unavailable())?;
        let connection = endpoint.connect(address, ALPN).await.map_err(|_| {
            problem("Хозяин не отвечает. Проверьте интернет и попросите открыть комнату.")
        })?;
        let (send, recv) = connection.open_bi().await.map_err(|_| transport::lost())?;
        let data = transport::inspect(&mut join(recv, send), ticket.key, &ticket.name, game).await;
        connection.close(0u32.into(), b"checked");
        endpoint.close().await;
        data
    })
    .await
    .map_err(|_| problem("Проверка заняла слишком долго. Попросите новый код."))?
}

pub(super) struct Client {
    endpoint: Endpoint,
    connection: Connection,
}

impl Client {
    pub fn monitor(&self) -> Monitor {
        Monitor(PathMeter::Internet(self.connection.weak_handle()))
    }

    pub async fn connect(ticket: InternetTicket, game: &str) -> Result<Self> {
        let (mode, destination) = destination(&ticket)?;
        Self::dial(builder(mode, false), destination, ticket, game).await
    }

    pub(super) async fn dial(
        builder: Builder,
        destination: EndpointAddr,
        ticket: InternetTicket,
        game: &str,
    ) -> Result<Self> {
        let unreachable = || {
            problem(
                "Не удалось связаться с хозяином через интернет. Убедитесь, что вход открыт, и запросите свежий код.",
            )
        };
        timeout(CONNECT, async {
            let endpoint = builder.bind().await.map_err(|_| unavailable())?;
            let connection = endpoint
                .connect(destination, ALPN)
                .await
                .map_err(|_| unreachable())?;
            let (send, recv) = connection.open_bi().await.map_err(|_| unreachable())?;
            let mut stream = join(recv, send);
            transport::redeem(&mut stream, ticket.key, &ticket.name, game).await?;
            Ok(Self {
                endpoint,
                connection,
            })
        })
        .await
        .map_err(|_| unreachable())?
    }

    pub async fn run(self, local: TcpListener, stop: CancellationToken) -> Result<()> {
        let result = tokio::select! {
            biased;
            () = transport::serve(local, None, stop, |tcp| forward(self.connection.clone(), tcp)) => Ok(()),
            _ = self.connection.closed() => Err(transport::lost()),
        };
        self.connection.close(0u32.into(), b"left");
        self.endpoint.close().await;
        result
    }
}

async fn forward(connection: Connection, mut local: TcpStream) -> io::Result<()> {
    let (send, recv) = timeout(AUTH, connection.open_bi())
        .await?
        .map_err(io::Error::other)?;
    copy_bidirectional(&mut local, &mut join(recv, send)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_https_origins_are_accepted() {
        let defaults = relay_mode(None).unwrap().relay_map().urls::<Vec<_>>();
        let mut ids = defaults.iter().map(tag).collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), defaults.len());
        assert!(!ids.is_empty());
        let custom =
            relay_mode(Some("https://eu.example.org, https://ap.example.org:8443")).unwrap();
        assert_eq!(custom.relay_map().urls::<Vec<_>>().len(), 2);
        for bad in [
            "",
            "http://host.example",
            "tcp://localhost",
            "https://user:pass@host.example",
            "https://host.example/path",
            "https://host.example/?key=x",
            "https://host.example/#fragment",
        ] {
            assert!(relay_mode(Some(bad)).is_err());
        }
    }
}
