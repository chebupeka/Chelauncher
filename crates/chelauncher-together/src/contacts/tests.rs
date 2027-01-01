use super::*;
use iroh::RelayMode;

async fn local(name: &str) -> Friends {
    let builder = internet::builder(RelayMode::Disabled, true)
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap();
    Friends::bind(builder, Friends::generate_key().unwrap(), name.into())
        .await
        .unwrap()
}
fn card(friend: &Friends) -> String {
    Contact {
        id: friend.shared.endpoint.id(),
        hint: [0; 4],
        nickname: friend.shared.name.clone(),
    }
    .encode()
}
fn add(user: &Friends, friend: &Friends) {
    user.shared.loopback.lock().unwrap().insert(
        friend.shared.endpoint.id(),
        friend.shared.endpoint.bound_sockets()[0],
    );
    user.add(&card(friend)).unwrap();
}
#[tokio::test]
async fn requires_mutual_cards_and_respects_removal() {
    let one = local("Alex").await;
    let two = local("Mira").await;
    assert!(one.add(&card(&one)).is_err());
    assert!(one.add("CF1-nothing-valid").is_err());
    add(&one, &two);
    assert!(one.notify("Mira", None).await.is_err());
    assert!(two.list().is_empty());
    add(&two, &one);
    assert!(two.add(&card(&one)).is_err());
    one.notify("Mira", None).await.unwrap();
    let result = two.list();
    assert!(result[0].online);
    let pending = result[0].notice.as_ref().unwrap();
    assert!(pending.code.is_none());
    two.dismiss(&pending.id);
    assert!(two.list()[0].notice.is_none());
    let code = InternetTicket {
        id: two.shared.endpoint.id(),
        relay: [0; 4],
        key: crate::invites::secret().unwrap(),
        name: "Alex".into(),
    }
    .encode();
    two.notify("Alex", Some((&code, "1.21 / Vanilla")))
        .await
        .unwrap();
    assert_eq!(
        one.list()[0].notice.as_ref().unwrap().code.as_ref(),
        Some(&code)
    );
    assert!(!one.cards().iter().any(|text| text.contains("CT2")));
    two.remove("Alex");
    assert!(one.notify("Mira", None).await.is_err());
    assert!(two.list().is_empty());
}
#[tokio::test]
async fn name_and_recipient_must_agree_with_the_card() {
    let one = local("Alex").await;
    let two = local("Mira").await;
    add(&one, &two);
    let id = two.shared.endpoint.id();
    let code = InternetTicket {
        id,
        relay: [0; 4],
        key: [2; 24],
        name: "Other".into(),
    }
    .encode();
    assert!(!one.shared.accepts(id, b"AAAAAA\nOther\nping", false));
    assert!(!one.shared.accepts(
        id,
        format!("AAAAAA\nMira\ninvite\n{code}\n1.21 / Vanilla").as_bytes(),
        false
    ));
    assert!(
        !one.shared
            .accepts(id, b"AAAAAA\nMira\nask\nanything", false)
    );
    assert!(!one.list()[0].online);
}
