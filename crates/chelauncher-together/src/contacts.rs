//! Opt-in presence. A contact card is a public iroh key, an allowlisted
//! relay hint and an offline nickname. A card never grants game access.
#[cfg(test)]
mod tests;
mod transport;

use crate::{
    Result, internet,
    invites::{InternetTicket, Ticket},
    problem, validate,
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as BASE};
use chelauncher_domain::profile::validate_nickname;
use iroh::{Endpoint, EndpointId, SecretKey};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio_util::sync::{CancellationToken, DropGuard};

const PROTOCOL: &[u8] = b"chelauncher/contacts/1";
const ONLINE: Duration = Duration::from_secs(85);
const PENDING: Duration = Duration::from_secs(9 * 60);
const CAPACITY: usize = 32;

#[derive(Clone, Debug)]
pub struct Contact {
    id: EndpointId,
    hint: [u8; 4],
    pub nickname: String,
}
impl Contact {
    pub fn parse(card: &str) -> Result<Self> {
        let invalid = || problem("Вставьте личный код друга, начинающийся с CF1-.");
        if card.len() > 92 {
            return Err(invalid());
        }
        let bytes = BASE
            .decode(card.trim().strip_prefix("CF1-").ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if !(39..=52).contains(&bytes.len()) {
            return Err(invalid());
        }
        let id = EndpointId::from_bytes(bytes[..32].try_into().map_err(|_| invalid())?)
            .map_err(|_| invalid())?;
        let hint = bytes[32..36].try_into().map_err(|_| invalid())?;
        let nickname = std::str::from_utf8(&bytes[36..])
            .map_err(|_| invalid())?
            .to_owned();
        validate_nickname(&nickname).map_err(|_| invalid())?;
        Ok(Self { id, hint, nickname })
    }
    fn encode(&self) -> String {
        let mut buffer = Vec::with_capacity(52);
        buffer.extend(self.id.as_bytes());
        buffer.extend(self.hint);
        buffer.extend(self.nickname.as_bytes());
        format!("CF1-{}", BASE.encode(buffer))
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: String,
    pub code: Option<String>,
    pub game: Option<String>,
}
impl std::fmt::Debug for Notice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notice")
            .field("game", &self.game)
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub nickname: String,
    pub online: bool,
    pub notice: Option<Notice>,
}

struct Peer {
    card: Contact,
    seen: Option<Instant>,
    sent: Option<Instant>,
    notice: Option<(Instant, Notice)>,
    last_note: Option<Instant>,
    misses: usize,
}
impl Peer {
    fn new(card: Contact) -> Self {
        Self {
            card,
            seen: None,
            sent: None,
            notice: None,
            last_note: None,
            misses: 0,
        }
    }
    fn view(&self) -> Friend {
        Friend {
            nickname: self.card.nickname.clone(),
            online: self.seen.is_some_and(|t| t.elapsed() < ONLINE),
            notice: self
                .notice
                .as_ref()
                .filter(|(t, _)| t.elapsed() < PENDING)
                .map(|(_, n)| n.clone()),
        }
    }
}
struct Directory {
    endpoint: Endpoint,
    name: String,
    peers: Mutex<BTreeMap<EndpointId, Peer>>,
    #[cfg(test)]
    loopback: Mutex<BTreeMap<EndpointId, std::net::SocketAddr>>,
}
impl Directory {
    fn peers(&self) -> MutexGuard<'_, BTreeMap<EndpointId, Peer>> {
        self.peers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn packet(&self, kind: &str) -> String {
        let hint = BASE.encode(internet::relay(&self.endpoint).unwrap_or_default());
        format!("{hint}\n{}\n{kind}", self.name)
    }
    fn accepts(&self, id: EndpointId, packet: &[u8], reply: bool) -> bool {
        let Ok(data) = std::str::from_utf8(packet) else {
            return false;
        };
        let fields: Vec<_> = data.split('\n').collect();
        let [tag, name, kind, rest @ ..] = fields.as_slice() else {
            return false;
        };
        let Some(hint) = BASE
            .decode(tag)
            .ok()
            .and_then(|v| <[u8; 4]>::try_from(v).ok())
        else {
            return false;
        };
        let mut peers = self.peers();
        let Some(peer) = peers.get_mut(&id).filter(|p| p.card.nickname == *name) else {
            return false;
        };
        let event = match (reply, *kind, rest) {
            (true, "ok", []) | (false, "ping", []) => None,
            (false, "ask", []) => Some((None, None)),
            (false, "invite", [code, game])
                if validate(&self.name, game).is_ok()
                    && (InternetTicket::decode(code, &self.name).is_ok()
                        || Ticket::decode(code, &self.name).is_ok()) =>
            {
                Some((Some((*code).to_owned()), Some((*game).to_owned())))
            }
            _ => return false,
        };
        let now = Instant::now();
        if let Some((code, game)) = event {
            if peer
                .last_note
                .is_some_and(|t| t.elapsed() < Duration::from_secs(3))
            {
                return false;
            }
            let Ok(random) = crate::invites::secret() else {
                return false;
            };
            peer.last_note = Some(now);
            peer.notice = Some((
                now,
                Notice {
                    id: BASE.encode(random),
                    code,
                    game,
                },
            ));
        }
        peer.seen = Some(now);
        peer.misses = 0;
        if hint != [0; 4] {
            peer.card.hint = hint;
        }
        true
    }
}

pub struct Friends {
    shared: Arc<Directory>,
    _stop: DropGuard,
}
impl std::fmt::Debug for Friends {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Friends").finish_non_exhaustive()
    }
}
impl Friends {
    pub fn generate_key() -> Result<[u8; 32]> {
        let mut bytes = [0; 32];
        getrandom::fill(&mut bytes).map_err(|_| problem("Не удалось создать личный код."))?;
        Ok(bytes)
    }
    pub async fn start(key: [u8; 32], name: String, cards: &[String]) -> Result<Self> {
        validate_nickname(&name)?;
        let builder = internet::builder(internet::relays()?, true);
        let this = Self::bind(builder, key, name).await?;
        for card in cards {
            this.add(card)?;
        }
        Ok(this)
    }
    async fn bind(builder: iroh::endpoint::Builder, key: [u8; 32], name: String) -> Result<Self> {
        let endpoint = builder
            .secret_key(SecretKey::from_bytes(&key))
            .alpns(vec![PROTOCOL.to_vec()])
            .bind()
            .await
            .map_err(|_| problem("Не удалось подключить список друзей."))?;
        let shared = Arc::new(Directory {
            endpoint,
            name,
            peers: Mutex::default(),
            #[cfg(test)]
            loopback: Mutex::default(),
        });
        let cancel = CancellationToken::new();
        tokio::spawn(transport::listen(shared.clone(), cancel.clone()));
        Ok(Self {
            shared,
            _stop: cancel.drop_guard(),
        })
    }
    #[must_use]
    pub fn card(&self) -> Option<String> {
        Some(
            Contact {
                id: self.shared.endpoint.id(),
                hint: internet::relay(&self.shared.endpoint)?,
                nickname: self.shared.name.clone(),
            }
            .encode(),
        )
    }
    #[must_use]
    pub fn list(&self) -> Vec<Friend> {
        self.shared.peers().values().map(Peer::view).collect()
    }
    #[must_use]
    pub fn cards(&self) -> Vec<String> {
        self.shared
            .peers()
            .values()
            .map(|p| p.card.encode())
            .collect()
    }
    pub fn add(&self, text: &str) -> Result<()> {
        let card = Contact::parse(text)?;
        if card.id == self.shared.endpoint.id()
            || card.nickname.eq_ignore_ascii_case(&self.shared.name)
        {
            return Err(problem("Нужен код друга с другим ником."));
        }
        let mut peers = self.shared.peers();
        if peers.len() >= CAPACITY {
            return Err(problem("В списке уже 32 друга."));
        }
        if peers.contains_key(&card.id)
            || peers
                .values()
                .any(|p| p.card.nickname.eq_ignore_ascii_case(&card.nickname))
        {
            return Err(problem("Друг с таким ником или кодом уже есть в списке."));
        }
        peers.insert(card.id, Peer::new(card));
        Ok(())
    }
    pub fn remove(&self, name: &str) {
        self.shared.peers().retain(|_, p| p.card.nickname != name);
    }
    pub fn dismiss(&self, id: &str) {
        for peer in self.shared.peers().values_mut() {
            if peer.notice.as_ref().is_some_and(|(_, n)| n.id == id) {
                peer.notice = None;
            }
        }
    }
    pub async fn notify(&self, name: &str, invite: Option<(&str, &str)>) -> Result<()> {
        let target = self
            .shared
            .peers()
            .values()
            .find(|p| p.card.nickname == name)
            .map(|p| p.card.clone())
            .ok_or_else(|| problem("Добавьте друг друга по личным кодам."))?;
        let kind = invite.map_or_else(
            || "ask".to_string(),
            |(code, game)| format!("invite\n{code}\n{game}"),
        );
        if !transport::exchange(self.shared.clone(), target, self.shared.packet(&kind)).await {
            return Err(problem(
                "Друг не ответил. Проверьте, что вы добавили друг друга и оба в сети.",
            ));
        }
        Ok(())
    }
}
