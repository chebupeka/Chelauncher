//! Prefer a home adapter over an unrelated VPN route. These hints affect
//! presentation only. Both endpoints still validate the live subnet at use.
use crate::network::adapters;
use serde::Serialize;
use std::{collections::HashSet, net::Ipv4Addr};

#[derive(Debug, Serialize)]
pub struct LanChoice {
    pub address: Ipv4Addr,
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Kind {
    #[cfg(any(windows, test))]
    Physical,
    Unknown,
    Virtual,
}

// Windows network driver Characteristics (NCF_PHYSICAL, NCF_VIRTUAL,
// NCF_SOFTWARE_ENUMERATED). Missing metadata never blocks a connection.
#[cfg(any(windows, test))]
fn kind(flags: u32) -> Kind {
    match flags & 7 {
        4 => Kind::Physical,
        1..=3 => Kind::Virtual,
        _ => Kind::Unknown,
    }
}

#[cfg(windows)]
fn driver_hints() -> std::collections::HashMap<String, Kind> {
    use std::collections::HashMap;
    let Ok(class) = windows_registry::LOCAL_MACHINE
        .open(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e972-e325-11ce-bfc1-08002be10318}")
    else {
        return HashMap::new();
    };
    let Ok(drivers) = class.keys() else {
        return HashMap::new();
    };
    drivers
        .filter(|id| id.len() == 4 && id.bytes().all(|c| c.is_ascii_digit()))
        .filter_map(|id| {
            let item = class.open(id).ok()?;
            let key = item.get_string("NetCfgInstanceId").ok()?;
            let flags = item.get_u32("Characteristics").ok()?;
            Some((key.to_ascii_lowercase(), kind(flags)))
        })
        .collect()
}

fn prioritize(mut rows: Vec<(Kind, LanChoice)>, route: Option<Ipv4Addr>) -> Vec<LanChoice> {
    rows.sort_by_key(|(k, choice)| (*k, Some(choice.address) != route, choice.address));
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter_map(|(_, choice)| seen.insert(choice.address).then_some(choice))
        .collect()
}

/// Only a friendly name and the bind address go to the local settings panel.
pub fn network_choices(route: Option<Ipv4Addr>) -> Vec<LanChoice> {
    #[cfg(windows)]
    let drivers = driver_hints();
    let rows = adapters()
        .map(|(adapter, network)| {
            #[cfg(windows)]
            let hint = drivers
                .get(&adapter.adapter_name.to_ascii_lowercase())
                .copied();
            #[cfg(not(windows))]
            let hint = None;
            let category = hint.unwrap_or_else(|| {
                if adapter.is_p2p() {
                    Kind::Virtual
                } else {
                    Kind::Unknown
                }
            });
            let name = adapter
                .name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(64)
                .collect();
            (
                category,
                LanChoice {
                    name,
                    address: network.ip,
                },
            )
        })
        .collect();
    prioritize(rows, route)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_first_even_when_default_route_is_a_tunnel() {
        let home = Ipv4Addr::new(192, 168, 4, 50);
        let tunnel = Ipv4Addr::new(172, 16, 2, 2);
        let second = Ipv4Addr::new(10, 0, 1, 7);
        let examples = || {
            vec![
                (
                    kind(0x81),
                    LanChoice {
                        name: "Tunnel".into(),
                        address: tunnel,
                    },
                ),
                (
                    kind(0x84),
                    LanChoice {
                        name: "Wi-Fi".into(),
                        address: home,
                    },
                ),
                (
                    kind(0x82),
                    LanChoice {
                        name: "Bridge".into(),
                        address: second,
                    },
                ),
                (
                    kind(0),
                    LanChoice {
                        name: "Same".into(),
                        address: home,
                    },
                ),
            ]
        };
        let ordered = prioritize(examples(), Some(tunnel));
        assert_eq!(ordered.len(), 3);
        assert_eq!(ordered[0].address, home);
        assert_eq!(ordered[0].name, "Wi-Fi");
        assert_eq!(ordered[1].address, tunnel);
        assert_eq!(ordered[2].address, second);
        let mut fallback = examples();
        for row in &mut fallback {
            row.0 = Kind::Unknown;
        }
        assert_eq!(prioritize(fallback, Some(tunnel))[0].address, tunnel);
        assert_eq!(prioritize(examples(), None)[0].address, home);
        assert!(prioritize(Vec::new(), Some(tunnel)).is_empty());
    }
}
