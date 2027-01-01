//! Single-use invitations, scoped to one nickname and one running server.
//! Status never serializes a credential. The host retains only SHA-256 digests.
use crate::{Result, problem, tls::Pin};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chelauncher_domain::profile::validate_nickname;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddrV4},
    sync::{Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio_util::sync::CancellationToken;

const PREFIX: &str = "CT1-";
const LIFE: Duration = Duration::from_secs(10 * 60);
pub(super) type Secret = [u8; 24];

pub(super) fn secret() -> Result<Secret> {
    let mut bytes = [0; 24];
    getrandom::fill(&mut bytes)
        .map_err(|_| problem("Не удалось создать приглашение. Повторите ещё раз."))?;
    Ok(bytes)
}

/// A CT2 code pins the room's ephemeral QUIC identity. The relay tag only
/// selects an entry in the local allowlist. No URLs or IPs come from the code.
pub(super) struct InternetTicket {
    pub id: iroh::EndpointId,
    pub relay: [u8; 4],
    pub key: Secret,
    pub name: String,
}

impl InternetTicket {
    pub fn encode(&self) -> String {
        let mut bytes = Vec::with_capacity(76);
        bytes.extend(self.id.as_bytes());
        bytes.extend(self.relay);
        bytes.extend(self.key);
        bytes.extend(self.name.as_bytes());
        format!("CT2-{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn decode(code: &str, expected: &str) -> Result<Self> {
        let invalid = || problem("Неверное приглашение. Скопируйте код CT2- целиком из Together.");
        if code.len() > 160 {
            return Err(invalid());
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(code.trim().strip_prefix("CT2-").ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if !(63..=76).contains(&bytes.len()) {
            return Err(invalid());
        }
        let name = std::str::from_utf8(&bytes[60..]).map_err(|_| invalid())?;
        validate_nickname(name).map_err(|_| invalid())?;
        if name != expected {
            return Err(problem(format!(
                "Код создан для {name}. Выберите профиль с точно таким ником."
            )));
        }
        Ok(Self {
            id: iroh::EndpointId::from_bytes(bytes[..32].try_into().map_err(|_| invalid())?)
                .map_err(|_| invalid())?,
            relay: bytes[32..36].try_into().map_err(|_| invalid())?,
            key: bytes[36..60].try_into().map_err(|_| invalid())?,
            name: name.into(),
        })
    }
}

pub(super) struct Ticket {
    pub endpoint: SocketAddrV4,
    pub pin: Pin,
    pub key: Secret,
    pub name: String,
}

impl Ticket {
    pub fn encode(&self) -> String {
        let mut bytes = Vec::with_capacity(78);
        bytes.extend(self.endpoint.ip().octets());
        bytes.extend(self.endpoint.port().to_be_bytes());
        bytes.extend(self.pin);
        bytes.extend(self.key);
        bytes.extend(self.name.as_bytes());
        format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(bytes))
    }

    pub fn decode(code: &str, expected: &str) -> Result<Self> {
        let invalid = || problem("Неверное приглашение. Скопируйте код CT1- целиком из Together.");
        if code.len() > 160 {
            return Err(invalid());
        }
        let bytes = URL_SAFE_NO_PAD
            .decode(code.trim().strip_prefix(PREFIX).ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        if !(65..=78).contains(&bytes.len()) {
            return Err(invalid());
        }
        let ip = Ipv4Addr::new(bytes[0], bytes[1], bytes[2], bytes[3]);
        let port = u16::from_be_bytes([bytes[4], bytes[5]]);
        if !ip.is_private() || port < 1024 {
            return Err(invalid());
        }
        let name = std::str::from_utf8(&bytes[62..]).map_err(|_| invalid())?;
        validate_nickname(name).map_err(|_| invalid())?;
        if name != expected {
            return Err(problem(format!(
                "Код создан для {name}. Выберите профиль с точно таким ником."
            )));
        }
        Ok(Self {
            endpoint: SocketAddrV4::new(ip, port),
            pin: bytes[6..38].try_into().map_err(|_| invalid())?,
            key: bytes[38..62].try_into().map_err(|_| invalid())?,
            name: name.into(),
        })
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub nickname: String,
    pub connected: bool,
    pub link: Option<crate::Link>,
    pub expires_in: Option<u64>,
}

#[derive(Clone)]
pub(super) struct Member {
    pub name: String,
    pub cancel: CancellationToken,
}

struct Slot {
    digest: [u8; 32],
    member: Member,
    until: Option<Instant>,
    monitor: Option<crate::Monitor>,
}

impl Slot {
    fn matches(&self, key: &Secret) -> bool {
        self.digest
            .ct_eq(&<[u8; 32]>::from(Sha256::digest(key)))
            .into()
    }
}

pub(super) struct Roster {
    owner: String,
    capacity: usize,
    slots: Mutex<BTreeMap<String, Slot>>,
    cancel: CancellationToken,
}

/// Dropping the authenticated control stream disconnects the corresponding
/// player. Game streams cannot extend the lifetime of an expired grant.
pub(super) struct Control(pub Member);
impl Drop for Control {
    fn drop(&mut self) {
        self.0.cancel.cancel();
    }
}

impl Roster {
    pub fn new(owner: &str, players: u8, cancel: CancellationToken) -> Self {
        Self {
            owner: owner.to_ascii_lowercase(),
            capacity: usize::from(players.saturating_sub(1)),
            slots: Mutex::default(),
            cancel,
        }
    }
    fn slots(&self) -> MutexGuard<'_, BTreeMap<String, Slot>> {
        let mut slots = self
            .slots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let now = Instant::now();
        slots.retain(|_, s| !s.member.cancel.is_cancelled() && s.until.is_none_or(|t| t > now));
        slots
    }
    pub fn issue(&self, name: &str) -> Result<Secret> {
        validate_nickname(name).map_err(|_| {
            problem("Ник должен содержать 3–16 латинских букв, цифр или знаков подчёркивания.")
        })?;
        let normalized = name.to_ascii_lowercase();
        let mut slots = self.slots();
        if self.cancel.is_cancelled() {
            return Err(problem("Комната уже закрыта."));
        }
        if normalized == self.owner || slots.contains_key(&normalized) {
            return Err(problem(
                "Этот ник уже занят. Чтобы создать новый код для друга, сначала отзовите прежний доступ.",
            ));
        }
        if slots.len() >= self.capacity {
            return Err(problem("Все места заняты. Отзовите одно из приглашений."));
        }
        let key = secret()?;
        slots.insert(
            normalized,
            Slot {
                digest: Sha256::digest(key).into(),
                member: Member {
                    name: name.to_string(),
                    cancel: self.cancel.child_token(),
                },
                until: Some(Instant::now() + LIFE),
                monitor: None,
            },
        );
        Ok(key)
    }
    pub fn revoke(&self, name: &str) -> bool {
        if let Some(slot) = self.slots().remove(&name.to_ascii_lowercase()) {
            slot.member.cancel.cancel();
            return true;
        }
        false
    }
    pub fn revoke_unused(&self, name: &str, key: &Secret) -> bool {
        let mut slots = self.slots();
        let lower = name.to_ascii_lowercase();
        if slots
            .get(&lower)
            .is_some_and(|s| s.member.name == name && s.until.is_some() && s.matches(key))
            && let Some(s) = slots.remove(&lower)
        {
            s.member.cancel.cancel();
            return true;
        }
        false
    }
    pub fn participants(&self) -> Vec<Participant> {
        self.slots()
            .values()
            .map(|slot| Participant {
                nickname: slot.member.name.clone(),
                connected: slot.until.is_none(),
                link: slot.monitor.as_ref().and_then(crate::Monitor::link),
                expires_in: slot
                    .until
                    .map(|t| t.saturating_duration_since(Instant::now()).as_secs() + 1),
            })
            .collect()
    }
    pub fn valid_invite(&self, name: &str, key: &Secret) -> bool {
        self.slots()
            .get(&name.to_ascii_lowercase())
            .is_some_and(|s| s.until.is_some() && s.member.name == name && s.matches(key))
    }
    pub fn claim(&self, name: &str, key: &Secret, new_key: &Secret) -> Option<Control> {
        self.claim_with_monitor(name, key, new_key, None)
    }
    pub fn claim_with_monitor(
        &self,
        name: &str,
        key: &Secret,
        new_key: &Secret,
        monitor: Option<crate::Monitor>,
    ) -> Option<Control> {
        let mut slots = self.slots();
        let entry = slots.get_mut(&name.to_ascii_lowercase())?;
        if entry.until.is_none() || entry.member.name != name || !entry.matches(key) {
            return None;
        }
        entry.digest = Sha256::digest(new_key).into();
        entry.until = None;
        entry.monitor = monitor;
        Some(Control(entry.member.clone()))
    }
    pub fn authorize(&self, key: &Secret) -> Option<Member> {
        self.slots()
            .values()
            .find(|s| s.until.is_none() && s.matches(key))
            .map(|s| s.member.clone())
    }
}

pub(super) type SharedRoster = Arc<Roster>;

#[cfg(test)]
mod tests {
    use super::*;
    fn ticket(ip: Ipv4Addr, port: u16) -> Ticket {
        Ticket {
            endpoint: SocketAddrV4::new(ip, port),
            key: [7; 24],
            pin: [4; 32],
            name: "Test_1".into(),
        }
    }
    #[test]
    fn bounded_code_and_strict_private_destinations() {
        let local = Ipv4Addr::new(192, 168, 0, 9);
        let original = ticket(local, 25565);
        let code = original.encode();
        let got = Ticket::decode(&format!(" {code}\n"), "Test_1").unwrap();
        assert_eq!(
            (original.endpoint, original.key, original.pin),
            (got.endpoint, got.key, got.pin)
        );
        for ip in [
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::new(203, 0, 113, 8),
            Ipv4Addr::BROADCAST,
        ] {
            assert!(Ticket::decode(&ticket(ip, 25565).encode(), "Test_1").is_err());
        }
        assert!(Ticket::decode(&ticket(local, 80).encode(), "Test_1").is_err());
        assert!(Ticket::decode(&code, "test_1").is_err());
        for len in 0..code.len() - 4 {
            assert!(Ticket::decode(&code[..len], "Test_1").is_err());
        }
        for bad in ["CT1-", "http://host", "CT1-/-", &"X".repeat(4096)] {
            assert!(Ticket::decode(bad, "Test_1").is_err());
        }
    }
    #[test]
    fn internet_tickets_roundtrip_and_reject_corruption() {
        let id = iroh::SecretKey::from_bytes(&[8; 32]).public();
        for name in ["Min", "Max_123456789012"] {
            let code = InternetTicket {
                id,
                relay: [4; 4],
                key: [2; 24],
                name: name.into(),
            }
            .encode();
            assert!(code.starts_with("CT2-"));
            assert!((88..=106).contains(&code.len()));
            let parsed = InternetTicket::decode(&format!(" {code}\n"), name).unwrap();
            assert_eq!(parsed.id, id);
            assert_eq!(parsed.relay, [4; 4]);
            assert_eq!(parsed.key, [2; 24]);
            assert_eq!(parsed.name, name);
            assert!(Ticket::decode(&code, name).is_err());
            for len in 0..code.len() {
                assert!(InternetTicket::decode(&code[..len], name).is_err());
            }
            for bad in [
                format!("{code}="),
                code.replace("CT2-", "CT1-"),
                "CT2-".to_owned() + &"x".repeat(4096),
            ] {
                assert!(InternetTicket::decode(&bad, name).is_err());
            }
        }
    }
    #[test]
    fn names_capacity_expiry_rotation_and_revocation() {
        let stop = CancellationToken::new();
        let r = Roster::new("Owner", 2, stop.clone());
        assert!(r.issue("owner").is_err());
        assert!(r.issue("a b").is_err());
        let a = r.issue("Alice").unwrap();
        assert!(r.issue("alice").is_err());
        assert!(r.issue("Bob").is_err());
        assert!(r.authorize(&a).is_none());
        r.slots().get_mut("alice").unwrap().until = Some(Instant::now());
        assert!(r.claim("Alice", &a, &[1; 24]).is_none());
        assert!(r.participants().is_empty());
        let b = r.issue("Bob").unwrap();
        let session = secret().unwrap();
        assert!(r.claim("Bob", &a, &session).is_none());
        assert!(r.claim("BOB", &b, &session).is_none());
        let control = r.claim("Bob", &b, &session).unwrap();
        assert!(r.claim("Bob", &b, &session).is_none());
        assert!(r.authorize(&b).is_none());
        let user = r.authorize(&session).unwrap();
        assert_eq!(user.name, "Bob");
        assert!(r.participants()[0].connected);
        assert!(r.revoke("Bob"));
        assert!(user.cancel.is_cancelled());
        let new = r.issue("Bob").unwrap();
        drop(control);
        let live = r.claim("Bob", &new, &session).unwrap();
        drop(live);
        assert!(r.participants().is_empty());
        stop.cancel();
        assert!(r.issue("Alex").is_err());
    }
}
