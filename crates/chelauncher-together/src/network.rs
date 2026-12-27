//! Only directly attached private IPv4 networks. No DNS, discovery packets,
//! routing services, port mapping or changes to the machine's firewall.
use crate::{Result, problem};
use if_addrs::IfAddr;
use std::net::Ipv4Addr;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Network {
    pub ip: Ipv4Addr,
    mask: u32,
}

impl Network {
    fn new(ip: Ipv4Addr, prefix: u8) -> Option<Self> {
        if !ip.is_private() || !(8..=31).contains(&prefix) {
            return None;
        }
        let mask = u32::MAX << (32 - prefix);
        let host = ip.to_bits() & !mask;
        if prefix != 31 && (host == 0 || host == !mask) {
            return None;
        }
        Some(Self { ip, mask })
    }

    pub fn contains(self, peer: Ipv4Addr) -> bool {
        #[cfg(test)]
        if self.ip == Ipv4Addr::LOCALHOST {
            return peer == self.ip;
        }
        let host = peer.to_bits() & !self.mask;
        peer.is_private()
            && peer != self.ip
            && (peer.to_bits() & self.mask) == (self.ip.to_bits() & self.mask)
            && (self.mask == u32::MAX - 1 || (host != 0 && host != !self.mask))
    }

    #[cfg(test)]
    pub fn fixture() -> Self {
        Self {
            ip: Ipv4Addr::LOCALHOST,
            mask: u32::MAX,
        }
    }
}

pub(super) fn adapters() -> impl Iterator<Item = (if_addrs::Interface, Network)> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(if_addrs::Interface::is_oper_up)
        .filter_map(|adapter| {
            let IfAddr::V4(v) = &adapter.addr else {
                return None;
            };
            let network = Network::new(v.ip, v.prefixlen)?;
            Some((adapter, network))
        })
}

fn networks() -> Vec<Network> {
    let mut list: Vec<_> = adapters().map(|(_, network)| network).collect();
    list.sort_unstable_by_key(|net| (net.ip, !net.mask));
    list.dedup_by_key(|net| net.ip);
    list
}

/// Candidate bind addresses, including networks with no default Internet route.
pub fn addresses() -> Vec<Ipv4Addr> {
    networks().into_iter().map(|n| n.ip).collect()
}

pub(super) fn host(ip: Ipv4Addr) -> Result<Network> {
    networks()
        .into_iter()
        .find(|n| n.ip == ip)
        .ok_or_else(|| problem("Адрес локальной сети изменился. Обновите список."))
}

pub(super) fn client(peer: Ipv4Addr) -> Result<Network> {
    let list = networks();
    if list.iter().any(|n| n.ip == peer) {
        return Err(problem(
            "На компьютере хозяина нажмите «Войти в игру» в окне запущенного сервера.",
        ));
    }
    list.into_iter()
        .filter(|n| n.contains(peer))
        .max_by_key(|n| n.mask)
        .ok_or_else(|| {
            problem("Сервер вне вашей локальной сети. Подключитесь к той же сети, что и друг.")
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_peers_on_selected_lan() {
        let local = Ipv4Addr::new(192, 168, 4, 50);
        let n = Network::new(local, 24).unwrap();
        assert!(n.contains(Ipv4Addr::new(192, 168, 4, 1)));
        for excluded in [
            local,
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(192, 168, 4, 255),
            Ipv4Addr::new(192, 168, 4, 0),
            Ipv4Addr::new(192, 168, 5, 50),
            Ipv4Addr::new(10, 0, 0, 1),
            Ipv4Addr::new(203, 0, 113, 8),
        ] {
            assert!(!n.contains(excluded));
        }
        for bad in [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::new(203, 0, 113, 8),
        ] {
            assert!(Network::new(bad, 24).is_none());
        }
        for prefix in [0, 32, 33, 255] {
            assert!(Network::new(local, prefix).is_none());
        }
    }
}
