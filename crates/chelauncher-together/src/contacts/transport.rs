use super::{Contact, Directory, PROTOCOL};
use crate::internet;
use iroh::{EndpointAddr, endpoint::Incoming};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    task::JoinSet,
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_util::sync::CancellationToken;

const DIAL: Duration = Duration::from_secs(12);

async fn receive(book: Arc<Directory>, incoming: Incoming) -> Option<()> {
    let connection = incoming.await.ok()?;
    let sender = connection.remote_id();
    if !book.peers().contains_key(&sender) {
        return None;
    }
    let (mut output, mut input) = connection.accept_bi().await.ok()?;
    let request = input.read_to_end(384).await.ok()?;
    if !book.accepts(sender, &request, false) {
        return None;
    }
    output.write_all(book.packet("ok").as_bytes()).await.ok()?;
    output.finish().ok()?;
    output.stopped().await.ok()?;
    Some(())
}

fn destination(book: &Directory, card: &Contact) -> Option<EndpointAddr> {
    let address = EndpointAddr::new(card.id);
    #[cfg(test)]
    if let Some(ip) = book.loopback.lock().ok()?.get(&card.id) {
        return Some(address.with_ip_addr(*ip));
    }
    let mut relays = internet::relays().ok()?.relay_map().urls::<Vec<_>>();
    relays.sort_by_key(|r| internet::tag(r) != card.hint);
    // A friend's nearest relay can change. Probe only our own configured set.
    let misses = book.peers().get(&card.id)?.misses;
    let relay = relays
        .get(misses.saturating_sub(1) % relays.len().max(1))?
        .clone();
    Some(address.with_relay_url(relay))
}

async fn send(book: &Directory, target: &Contact, packet: &str) -> Option<()> {
    let address = destination(book, target)?;
    let connection = book.endpoint.connect(address, PROTOCOL).await.ok()?;
    if connection.remote_id() != target.id {
        return None;
    }
    let (mut output, mut input) = connection.open_bi().await.ok()?;
    output.write_all(packet.as_bytes()).await.ok()?;
    output.finish().ok()?;
    let reply = input.read_to_end(64).await.ok()?;
    book.accepts(target.id, &reply, true).then_some(())
}
pub(super) async fn exchange(book: Arc<Directory>, target: Contact, packet: String) -> bool {
    if matches!(
        timeout(DIAL, send(&book, &target, &packet)).await,
        Ok(Some(()))
    ) {
        return true;
    }
    if let Some(peer) = book.peers().get_mut(&target.id) {
        peer.misses = peer.misses.saturating_add(1);
    }
    false
}

fn schedule(book: &Arc<Directory>, outgoing: &mut JoinSet<bool>) {
    let mut peers = book.peers();
    let mut due = peers
        .values_mut()
        .filter(|p| {
            p.sent
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(35))
        })
        .collect::<Vec<_>>();
    due.sort_by_key(|p| p.sent);
    for peer in due.into_iter().take(6usize.saturating_sub(outgoing.len())) {
        peer.sent = Some(Instant::now());
        outgoing.spawn(exchange(
            book.clone(),
            peer.card.clone(),
            book.packet("ping"),
        ));
    }
}

pub(super) async fn listen(book: Arc<Directory>, stop: CancellationToken) {
    let mut incoming = JoinSet::new();
    let mut outgoing = JoinSet::new();
    let mut tick = interval(Duration::from_secs(3));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            ()=stop.cancelled()=>break,
            _=incoming.join_next(),if !incoming.is_empty()=>{},
            _=outgoing.join_next(),if !outgoing.is_empty()=>{},
            _=tick.tick()=>schedule(&book,&mut outgoing),
            next=book.endpoint.accept()=>{
               let Some(peer)=next else{break};
               if incoming.len()>=16{peer.refuse();}else{incoming.spawn(timeout(DIAL,receive(book.clone(),peer)));}
            }
        }
    }
    incoming.shutdown().await;
    outgoing.shutdown().await;
    book.endpoint.close().await;
}
