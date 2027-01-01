//! Explicit internet smoke test. Both endpoints live in this process and use
//! fresh identities. No user library, saved cards or Minecraft client is used.
use chelauncher_together::{Guest, Host, contacts::Friends};
use std::{net::Ipv4Addr, time::Duration};
use tokio::{
    net::TcpListener,
    time::{sleep, timeout},
};

const GAME: &str = "1.21.1 / Fabric 0.16.14";
const MODS: &[u8] = br#"{"owner":"Alex","mods":[]}"#;

async fn contact(name: &str) -> Friends {
    let identity = Friends::generate_key().unwrap();
    Friends::start(identity, name.to_owned(), &[])
        .await
        .unwrap()
}

async fn ready(user: &Friends) -> String {
    loop {
        if let Some(card) = user.card() {
            return card;
        }
        sleep(Duration::from_millis(100)).await;
    }
}

async fn play() {
    let (owner, player) = tokio::join!(contact("Alex"), contact("Mira"));
    let (alex, mira) = tokio::join!(ready(&owner), ready(&player));
    owner.add(&mira).unwrap();
    player.add(&alex).unwrap();

    // Wait for a normal background presence exchange before opening a room.
    while !owner.list()[0].online || !player.list()[0].online {
        sleep(Duration::from_millis(250)).await;
    }
    player.notify("Alex", None).await.unwrap();
    let request = owner.list().remove(0).notice.unwrap();
    assert!(request.code.is_none());
    owner.dismiss(&request.id);
    assert!(owner.list()[0].notice.is_none());

    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let host = Host::prepare("Alex", GAME, Ipv4Addr::LOCALHOST, port, 2)
        .await
        .unwrap();
    host.set_manifest(MODS.to_vec()).unwrap();
    let mut room = host.activate();
    let access = room.prepare_internet().await.unwrap();
    room.share(access).unwrap();
    let code = room.invite("Mira").unwrap();
    owner.notify("Mira", Some((&code, GAME))).await.unwrap();
    let message = player.list().remove(0).notice.unwrap();
    assert_eq!(message.game.as_deref(), Some(GAME));
    let received = message.code.unwrap();
    assert!(received == code);
    player.dismiss(&message.id);
    assert!(player.cards().iter().all(|c| !c.contains(&received)));

    // Inspecting a pack should not consume admission, joining should.
    assert_eq!(Guest::inspect(&received, "Mira", GAME).await.unwrap(), MODS);
    let guest = Guest::join(&received, "Mira", GAME).await.unwrap();
    assert!(guest.address().ip().is_loopback());
    assert!(Guest::inspect(&received, "Mira", GAME).await.is_err());
    assert!(room.revoke("Mira"));
    room.make_private();
    player.remove("Alex");
    assert!(player.list().is_empty());
}

#[tokio::test]
#[ignore = "opens ephemeral contacts and a room through the configured internet relays"]
async fn friends_request_invite_inspect_and_join() {
    timeout(Duration::from_secs(150), Box::pin(play()))
        .await
        .expect("online friend flow timed out");
}
