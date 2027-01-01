//! History lives on the room, not in a polling timer in the (usually hidden)
//! webview. A code, control connection or server-list ping is not a play session.
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, serde::Serialize, Debug)]
pub struct Visit {
    pub nickname: String,
    pub at: u64,
}

#[derive(Default)]
struct Current {
    connections: BTreeMap<String, usize>,
    shared: VecDeque<Visit>,
}

#[derive(Default)]
pub(super) struct Presence(Mutex<Current>);

pub(super) struct Playing<'a>(&'a Presence, &'a str);

impl Presence {
    fn lock(&self) -> MutexGuard<'_, Current> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn visits(&self) -> Vec<Visit> {
        self.lock().shared.iter().cloned().collect()
    }

    pub(super) fn enter<'a>(&'a self, owner: &str, name: &'a str) -> Playing<'a> {
        let mut current = self.lock();
        let Current {
            connections,
            shared,
        } = &mut *current;
        let count = connections.entry(name.into()).or_default();
        *count += 1;
        if *count == 1 && connections.contains_key(owner) {
            for other in connections
                .keys()
                .filter(|n| n.as_str() != owner && (name == owner || n.as_str() == name))
            {
                let at = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis();
                shared.retain(|v| v.nickname != *other);
                shared.push_front(Visit {
                    nickname: other.clone(),
                    at: u64::try_from(at).unwrap_or_default(),
                });
                shared.truncate(20);
            }
        }
        Playing(self, name)
    }
}

impl Drop for Playing<'_> {
    fn drop(&mut self) {
        let mut current = self.0.lock();
        if let Some(count) = current.connections.get_mut(self.1) {
            *count -= 1;
            if *count == 0 {
                current.connections.remove(self.1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_overlapping_games_survive_disconnects() {
        let tracker = Presence::default();
        drop(tracker.enter("Me", "TooEarly"));
        let guest = tracker.enter("Me", "Alice");
        assert!(tracker.visits().is_empty());
        let host = tracker.enter("Me", "Me");
        drop(guest);
        drop(tracker.enter("Me", "Alice"));
        let second_host = tracker.enter("Me", "Me");
        drop(host);
        drop(tracker.enter("Me", "Bob"));
        drop(second_host);
        drop(tracker.enter("Me", "TooLate"));
        let shared = tracker.visits();
        assert_eq!(
            shared
                .iter()
                .map(|v| v.nickname.as_str())
                .collect::<Vec<_>>(),
            ["Bob", "Alice"]
        );
        assert!(shared[0].at > 0);
    }
}
