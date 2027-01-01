//! Synthetic launchers, loopback-only fake Java and real TLS/QUIC sockets.
//! Public relay tests are opt-in. No game processes or user files are used.
use super::*;
use crate::game::tests::login;
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

const GAME: &str = "1.21.1 / Fabric 0.16.14";

struct Fixture {
    portal: Service,
    backend: TcpListener,
    endpoint: SocketAddrV4,
}
fn attach(portal: &mut Service, server: TcpListener) {
    let sharing = Sharing::new(portal.room.clone(), Network::fixture(), server).unwrap();
    portal.share(sharing).unwrap();
    // Invitations never accept a loopback address, even in a test. Translate
    // this fixture endpoint immediately before opening the client socket.
    let Destination::Lan(addr, _) = &mut portal.admission.as_mut().unwrap().endpoint else {
        unreachable!()
    };
    addr.set_ip(Ipv4Addr::new(192, 168, 10, 5));
}

impl Fixture {
    async fn new() -> Self {
        let backend = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let server = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let port = local_port(&server).unwrap();
        let control = CancellationToken::new();
        let room = Arc::new(Room {
            owner: "Owner".into(),
            players: 4,
            version: GAME.into(),
            manifest: std::sync::OnceLock::new(),
            presence: presence::Presence::default(),
            port,
            backend: local_port(&backend).unwrap(),
        });
        let mut portal = Service {
            room,
            admission: None,
            _shutdown: control.drop_guard(),
        };
        attach(&mut portal, server);
        Self {
            portal,
            backend,
            endpoint: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        }
    }

    fn ticket(&self, code: &str, name: &str) -> Ticket {
        let mut t = Ticket::decode(code, name).unwrap();
        t.endpoint = self.endpoint;
        t
    }
    async fn enter(&self, code: &str, name: &str) -> Result<Guest> {
        Guest::connect(self.ticket(code, name), Network::fixture(), GAME).await
    }
}

async fn closed(client: &mut TcpStream) {
    let mut buf = [0; 32];
    assert!(!matches!(
        timeout(Duration::from_secs(5), client.read(&mut buf))
            .await
            .unwrap(),
        Ok(1..)
    ));
}

async fn roundtrip(address: SocketAddrV4, backend: &TcpListener, name: &str) -> TcpStream {
    let mut client = TcpStream::connect(address).await.unwrap();
    let hello = login(name);
    // Exercise both split frames and a payload larger than a TLS record.
    let payload: Vec<u8> = (0..=255).cycle().take(65_536).collect();
    client.write_all(&hello[..5]).await.unwrap();
    client.write_all(&hello[5..]).await.unwrap();
    client.write_all(&payload).await.unwrap();
    let (mut game, peer) = timeout(Duration::from_secs(8), backend.accept())
        .await
        .unwrap()
        .unwrap();
    assert!(peer.ip().is_loopback());
    let mut received = vec![0; hello.len() + payload.len()];
    game.read_exact(&mut received).await.unwrap();
    assert_eq!(received[..hello.len()], hello);
    assert_eq!(received[hello.len()..], payload);
    game.write_all(&payload).await.unwrap();
    let mut answer = vec![0; payload.len()];
    client.read_exact(&mut answer).await.unwrap();
    assert_eq!(answer, payload);
    // A read and write shutdown from the server ends this game connection
    // but leaves the separate guest control link usable for reconnection.
    drop(game);
    closed(&mut client).await;
    client
}

#[tokio::test]
async fn encrypted_guest_reconnect_and_immediate_revocation() {
    timeout(Duration::from_secs(45), async {
        let f = Fixture::new().await;
        f.portal.room.manifest.set(b"inventory".to_vec()).unwrap();
        let code = f.portal.invite("Friend").unwrap();
        let check = || {
            let ticket = f.ticket(&code, "Friend");
            let peer = Peer {
                endpoint: ticket.endpoint,
                source: Ipv4Addr::LOCALHOST,
                pin: ticket.pin,
            };
            transport::inspect_lan(peer, ticket.key, "Friend", GAME)
        };
        assert_eq!(check().await.unwrap(), b"inventory");
        assert!(!f.portal.participants()[0].connected);
        assert!(f.portal.invite("OWNER").is_err());
        let mut wrong_pin = f.ticket(&code, "Friend");
        wrong_pin.pin[3] ^= 1;
        assert!(
            Guest::connect(wrong_pin, Network::fixture(), GAME)
                .await
                .is_err()
        );
        let err = Guest::connect(
            f.ticket(&code, "Friend"),
            Network::fixture(),
            "1.20.1 / Fabric 0.16.14",
        )
        .await
        .unwrap_err();
        assert!(err.to_string().contains(GAME));
        assert!(!f.portal.participants()[0].connected);
        let guest = f.enter(&code, "Friend").await.unwrap();
        let address = guest.address();
        let meter = guest.monitor().unwrap();
        let task = tokio::spawn(guest.run(CancellationToken::new()));
        assert!(check().await.is_err());
        timeout(Duration::from_secs(8), async {
            while meter.link().is_none() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert!(meter.link().unwrap().rtt_ms > 0);
        assert!(f.portal.participants()[0].connected);
        assert!(f.enter(&code, "Friend").await.is_err());
        let mut rejected = TcpStream::connect(address).await.unwrap();
        rejected.write_all(&login("Owner")).await.unwrap();
        closed(&mut rejected).await;
        assert!(
            timeout(Duration::from_millis(100), f.backend.accept())
                .await
                .is_err()
        );
        for _ in 0..2 {
            roundtrip(address, &f.backend, "Friend").await;
        }
        let mut playing = TcpStream::connect(address).await.unwrap();
        playing.write_all(&login("Friend")).await.unwrap();
        let (mut backend, _) = f.backend.accept().await.unwrap();
        let mut buffer = vec![0; login("Friend").len()];
        backend.read_exact(&mut buffer).await.unwrap();
        assert!(f.portal.visits().is_empty());
        assert!(f.portal.revoke("Friend"));
        closed(&mut playing).await;
        closed(&mut backend).await;
        assert!(task.await.unwrap().is_err());
        assert!(f.portal.participants().is_empty());
        assert!(f.enter(&code, "Friend").await.is_err());
    })
    .await
    .expect("TLS roundtrip timed out");
}

#[tokio::test]
async fn two_players_have_independent_grants() {
    timeout(Duration::from_secs(40), async {
        let f = Fixture::new().await;
        let a = f.portal.invite("Alice").unwrap();
        let b = f.portal.invite("Bob").unwrap();
        let first = f.enter(&a, "Alice").await.unwrap();
        let second = f.enter(&b, "Bob").await.unwrap();
        let address = second.address();
        let leave = CancellationToken::new();
        let one = tokio::spawn(first.run(leave.clone()));
        let two = tokio::spawn(second.run(CancellationToken::new()));
        leave.cancel();
        one.await.unwrap().unwrap();
        timeout(Duration::from_secs(5), async {
            while f.portal.participants().len() != 1 {
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(f.portal.participants()[0].nickname, "Bob");
        roundtrip(address, &f.backend, "Bob").await;
        drop(f.portal);
        assert!(two.await.unwrap().is_err());
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn host_alone_is_local_and_bound_to_the_selected_name() {
    timeout(Duration::from_secs(20), async {
        let temp = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let port = local_port(&temp).unwrap();
        assert!(
            Host::prepare("Owner", GAME, Ipv4Addr::LOCALHOST, port, 4)
                .await
                .is_err()
        );
        drop(temp);
        assert!(
            Host::prepare("Owner", GAME, Ipv4Addr::UNSPECIFIED, port, 4)
                .await
                .is_err()
        );
        let host = Host::prepare("Owner", GAME, Ipv4Addr::LOCALHOST, port, 4)
            .await
            .unwrap();
        let backend_port = host.game_port();
        assert_ne!(backend_port, port);
        let service = host.activate();
        let backend = listener(Ipv4Addr::LOCALHOST, backend_port).await.unwrap();
        assert!(service.invite("Alice").is_err());
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        roundtrip(address, &backend, "Owner").await;
        let mut wrong = TcpStream::connect(address).await.unwrap();
        wrong.write_all(&login("Friend")).await.unwrap();
        closed(&mut wrong).await;
        assert!(
            timeout(Duration::from_millis(100), backend.accept())
                .await
                .is_err()
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn host_keeps_playing_while_lan_is_closed_and_reopened() {
    timeout(Duration::from_secs(30), async {
        let local = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let port = local_port(&local).unwrap();
        drop(local);
        let host = Host::prepare("Owner", GAME, Ipv4Addr::LOCALHOST, port, 4)
            .await
            .unwrap();
        let backend_port = host.game_port();
        let mut service = host.activate();
        let backend = listener(Ipv4Addr::LOCALHOST, backend_port).await.unwrap();
        let mut local = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let opening = login("Owner");
        local.write_all(&opening).await.unwrap();
        let (mut owner, _) = backend.accept().await.unwrap();
        let mut received = vec![0; opening.len()];
        owner.read_exact(&mut received).await.unwrap();
        assert_eq!(opening, received);
        assert!(
            service
                .prepare_sharing(Ipv4Addr::UNSPECIFIED)
                .await
                .is_err()
        );
        assert!(service.prepare_sharing(Ipv4Addr::LOCALHOST).await.is_err());
        assert!(service.invite("Friend").is_err());

        let mut old = String::new();
        for turn in 1..=2_u8 {
            let socket = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
            let endpoint = SocketAddrV4::new(Ipv4Addr::LOCALHOST, local_port(&socket).unwrap());
            attach(&mut service, socket);
            if !old.is_empty() {
                let mut stale = Ticket::decode(&old, "Later").unwrap();
                stale.endpoint = endpoint;
                assert!(
                    Guest::connect(stale, Network::fixture(), GAME)
                        .await
                        .is_err()
                );
            }
            let one = service.invite("Friend").unwrap();
            let mut ticket = Ticket::decode(&one, "Friend").unwrap();
            ticket.endpoint = endpoint;
            let guest = Guest::connect(ticket, Network::fixture(), GAME)
                .await
                .unwrap();
            let address = guest.address();
            let task = tokio::spawn(guest.run(CancellationToken::new()));
            roundtrip(address, &backend, "Friend").await;
            assert_eq!(service.visits().len(), 1);
            assert_eq!(service.visits()[0].nickname, "Friend");
            old = service.invite("Later").unwrap();
            service.make_private();
            assert!(service.participants().is_empty());
            assert!(service.invite("Friend").is_err());
            assert!(task.await.unwrap().is_err());
            local.write_u8(turn).await.unwrap();
            assert_eq!(owner.read_u8().await.unwrap(), turn);
            owner.write_u8(turn).await.unwrap();
            assert_eq!(local.read_u8().await.unwrap(), turn);
        }
        drop(service);
        closed(&mut local).await;
    })
    .await
    .expect("Switching access timed out");
}

#[tokio::test]
async fn sharing_must_belong_to_current_host() {
    let a = Fixture::new().await;
    let mut b = Fixture::new().await;
    b.portal.make_private();
    let socket = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
    let stale = Sharing::new(a.portal.room.clone(), Network::fixture(), socket).unwrap();
    assert!(b.portal.share(stale).is_err());
    assert!(b.portal.invite("Friend").is_err());
}

async fn internet_fixture() -> (Service, TcpListener) {
    let local = listener(Ipv4Addr::LOCALHOST, 0).await.unwrap();
    let port = local_port(&local).unwrap();
    drop(local);
    let host = Host::prepare("Owner", GAME, Ipv4Addr::LOCALHOST, port, 4)
        .await
        .unwrap();
    let backend_port = host.game_port();
    let service = host.activate();
    let backend = listener(Ipv4Addr::LOCALHOST, backend_port).await.unwrap();
    (service, backend)
}

// Use a single deterministic address for isolated tests. ep.addr() on
// wildcard binds includes live VPN/virtual interfaces and changes mid-test.
// Only the public integration test uses real interface discovery.
fn local_quic(host: bool) -> iroh::endpoint::Builder {
    internet::builder(iroh::RelayMode::Disabled, host)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
}

async fn quic_guest(
    ep: &iroh::Endpoint,
    ticket: InternetTicket,
    game: &str,
    relay_only: bool,
) -> Result<Guest> {
    let local = listener(Ipv4Addr::LOCALHOST, 0).await?;
    let port = local_port(&local)?;
    let (builder, destination) = if relay_only {
        let relay = ep.addr().relay_urls().next().unwrap().clone();
        (
            internet::builder(internet::relays()?, false).clear_ip_transports(),
            iroh::EndpointAddr::new(ticket.id).with_relay_url(relay),
        )
    } else {
        let sockets = ep.bound_sockets();
        assert_eq!(sockets.len(), 1);
        assert!(sockets[0].ip().is_loopback());
        (
            local_quic(false),
            iroh::EndpointAddr::new(ticket.id).with_ip_addr(sockets[0]),
        )
    };
    let client = internet::Client::dial(builder, destination, ticket, game).await?;
    Ok(Guest {
        local,
        port,
        link: GuestLink::Internet(client),
    })
}

#[tokio::test]
async fn quic_direct_authentication_game_and_revocation() {
    timeout(Duration::from_secs(50), async {
        let (mut service, backend) = internet_fixture().await;
        let endpoint = local_quic(true).bind().await.unwrap();
        service
            .share(Sharing {
                room: service.room.clone(),
                listener: Entrance::Internet(endpoint.clone()),
            })
            .unwrap();
        assert!(!service.relay_online());
        assert!(service.invite("Friend").is_err());
        let access = service.admission.as_ref().unwrap();
        let code = InternetTicket {
            id: endpoint.id(),
            relay: [0; 4],
            name: "Friend".into(),
            key: access.roster.issue("Friend").unwrap(),
        }
        .encode();
        let ticket = || InternetTicket::decode(&code, "Friend").unwrap();
        assert!(InternetTicket::decode(&code, "friend").is_err());
        service.room.manifest.set(b"test-data".to_vec()).unwrap();
        let destination =
            iroh::EndpointAddr::new(endpoint.id()).with_ip_addr(endpoint.bound_sockets()[0]);
        let inventory = internet::inspect_at(local_quic(false), destination, ticket(), GAME)
            .await
            .unwrap();
        assert_eq!(inventory, b"test-data");
        assert!(!service.participants()[0].connected);
        assert!(
            Guest::join(&code, "Friend", GAME)
                .await
                .unwrap_err()
                .to_string()
                .contains("ретранслятор")
        );
        let err = quic_guest(&endpoint, ticket(), "different", false)
            .await
            .unwrap_err();
        assert!(err.to_string().contains(GAME), "{err}");
        let mut bad = ticket();
        bad.key[0] ^= 1;
        assert!(quic_guest(&endpoint, bad, GAME, false).await.is_err());
        let guest = quic_guest(&endpoint, ticket(), GAME, false).await.unwrap();
        let monitor = guest.monitor().unwrap();
        let addr = guest.address();
        let task = tokio::spawn(guest.run(CancellationToken::new()));
        assert!(quic_guest(&endpoint, ticket(), GAME, false).await.is_err());
        assert!(monitor.link().unwrap().direct);
        assert!(service.participants()[0].link.as_ref().unwrap().direct);
        let mut impostor = TcpStream::connect(addr).await.unwrap();
        impostor.write_all(&login("Owner")).await.unwrap();
        closed(&mut impostor).await;
        assert!(
            timeout(Duration::from_millis(100), backend.accept())
                .await
                .is_err()
        );
        for _ in 0..2 {
            roundtrip(addr, &backend, "Friend").await;
        }
        let mut playing = TcpStream::connect(addr).await.unwrap();
        playing.write_all(&login("Friend")).await.unwrap();
        let (mut server, _) = backend.accept().await.unwrap();
        let mut opened = vec![0; login("Friend").len()];
        server.read_exact(&mut opened).await.unwrap();
        assert!(service.revoke("Friend"));
        closed(&mut playing).await;
        closed(&mut server).await;
        assert!(task.await.unwrap().is_err());
        assert!(service.participants().is_empty());
        service.make_private();
        roundtrip(
            SocketAddrV4::new(Ipv4Addr::LOCALHOST, service.room.port),
            &backend,
            "Owner",
        )
        .await;
    })
    .await
    .expect("QUIC session timed out");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "opens two real endpoints through the configured internet relays"]
async fn public_relay_and_automatic_path() {
    timeout(Duration::from_secs(120), async {
        let (mut service, backend) = internet_fixture().await;
        let pending = service.prepare_internet().await.unwrap();
        service.share(pending).unwrap();
        assert!(service.relay_online());
        let Destination::Internet(ep) = &service.admission.as_ref().unwrap().endpoint else {
            unreachable!()
        };
        for url in ep.addr().relay_urls() {
            if let Some(region) = url
                .host_str()
                .and_then(|host| host.strip_suffix(".relay.n0.iroh.link."))
            {
                eprintln!("region={region}");
            }
        }
        for relay_only in [true, false] {
            let code = service.invite("Friend").unwrap();
            let guest = if relay_only {
                quic_guest(
                    ep,
                    InternetTicket::decode(&code, "Friend").unwrap(),
                    GAME,
                    true,
                )
                .await
                .unwrap()
            } else {
                Guest::join(&code, "Friend", GAME).await.unwrap()
            };
            let monitor = guest.monitor().unwrap();
            let addr = guest.address();
            let task = tokio::spawn(guest.run(CancellationToken::new()));
            roundtrip(addr, &backend, "Friend").await;
            tokio::time::sleep(Duration::from_secs(3)).await;
            roundtrip(addr, &backend, "Friend").await;
            let mut client = TcpStream::connect(addr).await.unwrap();
            client.set_nodelay(true).unwrap();
            let hello = login("Friend");
            client.write_all(&hello).await.unwrap();
            let (mut game, _) = backend.accept().await.unwrap();
            game.set_nodelay(true).unwrap();
            let mut buffer = vec![0; hello.len()];
            game.read_exact(&mut buffer).await.unwrap();
            assert_eq!(hello, buffer);
            let mut samples = vec![];
            for n in 0..21 {
                if n == 10 {
                    // Trigger a network recheck with a Java stream already active.
                    ep.network_change().await;
                }
                let sent = std::time::Instant::now();
                client.write_u8(n).await.unwrap();
                assert_eq!(game.read_u8().await.unwrap(), n);
                game.write_u8(n).await.unwrap();
                assert_eq!(client.read_u8().await.unwrap(), n);
                samples.push(sent.elapsed().as_micros());
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            samples.sort_unstable();
            eprintln!("echo p50={} us p95={} us", samples[10], samples[19]);
            let link = monitor.link().unwrap();
            eprintln!("relay_only={relay_only} {link:?}");
            if relay_only {
                assert!(!link.direct);
            }
            assert!(service.revoke("Friend"));
            assert!(task.await.unwrap().is_err());
        }
        service.make_private();
    })
    .await
    .expect("internet test timed out");
}

/// Suspend one guest's entire network runtime, including QUIC ACKs. During
/// the pause, another guest must still be able to play and leave independently.
#[tokio::test]
async fn quic_paused_guest_recovers_without_blocking_others() {
    timeout(Duration::from_secs(60), async {
        let (mut service, backend) = internet_fixture().await;
        let endpoint = local_quic(true).bind().await.unwrap();
        service
            .share(Sharing {
                room: service.room.clone(),
                listener: Entrance::Internet(endpoint.clone()),
            })
            .unwrap();
        let roster = service.admission.as_ref().unwrap().roster.clone();
        let ticket = |name: &str| InternetTicket {
            id: endpoint.id(),
            relay: [0; 4],
            name: name.into(),
            key: roster.issue(name).unwrap(),
        };
        let first = ticket("Alice");
        let remote = endpoint.clone();
        let (ready, address) = tokio::sync::oneshot::channel();
        let (pause, requested) = tokio::sync::oneshot::channel();
        let (blocked, paused) = tokio::sync::oneshot::channel();
        let (resume, permit) = std::sync::mpsc::channel();
        let visitor = tokio::task::spawn_blocking(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let guest = runtime
                .block_on(quic_guest(&remote, first, GAME, false))
                .unwrap();
            ready.send(guest.address()).unwrap();
            let task = runtime.spawn(guest.run(CancellationToken::new()));
            runtime.block_on(requested).unwrap();
            blocked.send(()).unwrap();
            permit.recv_timeout(Duration::from_secs(12)).unwrap();
            runtime.block_on(task).unwrap()
        });
        let mut client = TcpStream::connect(address.await.unwrap()).await.unwrap();
        let hello = login("Alice");
        client.write_all(&hello).await.unwrap();
        let (mut game, _) = backend.accept().await.unwrap();
        game.read_exact(&mut vec![0; hello.len()]).await.unwrap();
        let bob = quic_guest(&endpoint, ticket("Bob"), GAME, false)
            .await
            .unwrap();
        let bob_addr = bob.address();
        let bob_task = tokio::spawn(bob.run(CancellationToken::new()));
        pause.send(()).unwrap();
        paused.await.unwrap();
        let data: Vec<u8> = (0..=255).cycle().take(6 << 20).collect();
        let mut received = vec![0; data.len()];
        let transfer = tokio::spawn(async move {
            game.write_all(&data).await.unwrap();
            assert_eq!(game.read_u8().await.unwrap(), 42);
            data
        });
        let (_, ()) = tokio::join!(
            roundtrip(bob_addr, &backend, "Bob"),
            tokio::time::sleep(Duration::from_secs(2))
        );
        assert!(service.revoke("Bob"));
        assert!(bob_task.await.unwrap().is_err());
        assert_eq!(service.participants().len(), 1);
        resume.send(()).unwrap();
        client.read_exact(&mut received).await.unwrap();
        client.write_u8(42).await.unwrap();
        assert!(received == transfer.await.unwrap());
        service.make_private();
        assert!(visitor.await.unwrap().is_err());
    })
    .await
    .expect("paused guest did not recover");
}
