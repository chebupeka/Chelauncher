//! Single queue shared by Minecraft, Together and content installers.
//! No URLs, request headers or absolute paths leave the downloader.
use std::{
    collections::{BTreeMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use serde::Serialize;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

const PARALLEL: usize = 6;
const RECENT: usize = 8;
const WINDOW: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferRow {
    pub id: u64,
    pub name: String,
    pub bytes: u64,
    pub total: Option<u64>,
    pub paused: bool,
    pub waiting: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub paused: bool,
    pub limit_kib: u32,
    pub per_second: u64,
    pub count: usize,
    pub rows: Vec<TransferRow>,
    pub completed: Vec<TransferRow>,
}

#[derive(Debug, Default)]
struct Queue {
    sequence: u64,
    rows: BTreeMap<u64, TransferRow>,
    completed: VecDeque<TransferRow>,
    paused: bool,
    limit: u32,
    next: Option<Instant>,
    buckets: VecDeque<(Instant, u64)>,
}

impl Queue {
    fn trim(&mut self, now: Instant) {
        while self
            .buckets
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > WINDOW)
        {
            self.buckets.pop_front();
        }
    }

    fn eligible(&self, id: u64) -> bool {
        !self.paused
            && self
                .rows
                .values()
                .filter(|row| !row.paused)
                .take(PARALLEL)
                .any(|row| row.id == id)
    }

    // One virtual clock for all jobs. Only spend a quantum when it is actually
    // granted. Changing the rate, pausing and cancellation can interrupt waits.
    fn delay(&mut self, bytes: u64) -> Duration {
        if self.limit == 0 || bytes == 0 {
            return Duration::ZERO;
        }
        let now = Instant::now();
        let due = self.next.unwrap_or(now);
        if due > now {
            return due.duration_since(now);
        }
        let nanos = bytes.saturating_mul(1_000_000_000) / (u64::from(self.limit) * 1024);
        // Keep at most 25 ms of credit to smooth platforms with coarse timers.
        self.next = Some(
            due.max(now.checked_sub(Duration::from_millis(25)).unwrap_or(now))
                + Duration::from_nanos(nanos),
        );
        Duration::ZERO
    }
}

#[derive(Debug)]
pub struct TransferCenter {
    queue: Mutex<Queue>,
    updates: watch::Sender<()>,
}
impl Default for TransferCenter {
    fn default() -> Self {
        Self {
            queue: Mutex::default(),
            updates: watch::channel(()).0,
        }
    }
}
impl TransferCenter {
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn snapshot(&self) -> TransferView {
        let mut q = self.queue();
        let now = Instant::now();
        q.trim(now);
        let millis = q.buckets.front().map_or(0, |(at, _)| {
            u64::try_from(now.duration_since(*at).as_millis()).unwrap_or_default()
        });
        let per_second = if q.paused {
            0
        } else {
            q.buckets
                .iter()
                .map(|(_, n)| *n)
                .sum::<u64>()
                .saturating_mul(1000)
                / millis.max(500)
        };
        let rows = q
            .rows
            .values()
            .map(|row| {
                let mut view = row.clone();
                view.waiting = !q.eligible(view.id) && !view.paused;
                view
            })
            .collect();
        TransferView {
            paused: q.paused,
            limit_kib: q.limit,
            per_second,
            count: q.rows.len(),
            rows,
            completed: q.completed.iter().cloned().collect(),
        }
    }

    pub fn configure(&self, id: Option<u64>, pause: Option<bool>, limit_kib: Option<u32>) {
        let mut q = self.queue();
        if let Some(paused) = pause {
            if let Some(key) = id {
                if let Some(row) = q.rows.get_mut(&key) {
                    row.paused = paused;
                }
            } else {
                q.paused = paused;
                q.buckets.clear();
            }
        }
        if let Some(limit) = limit_kib {
            q.limit = if limit == 0 {
                0
            } else {
                limit.clamp(16, 1_048_576)
            };
            q.next = None;
        }
        drop(q);
        self.updates.send_replace(());
    }

    pub fn enqueue(self: &Arc<Self>, dest: &Path, total: Option<u64>) -> Ticket {
        let name = dest.file_name().unwrap_or_default().to_string_lossy();
        let name = if name.len() >= 32 && name.bytes().all(|b| b.is_ascii_hexdigit()) {
            "Ресурсы Minecraft".into()
        } else {
            name.chars().take(170).collect()
        };
        let mut q = self.queue();
        q.sequence += 1;
        let id = q.sequence;
        q.rows.insert(
            id,
            TransferRow {
                id,
                name,
                bytes: 0,
                total,
                paused: false,
                waiting: true,
            },
        );
        Ticket {
            center: self.clone(),
            id,
            complete: false,
        }
    }
}

/// Dropping a future must always release its slot, even in a parallel install.
#[derive(Debug)]
pub struct Ticket {
    center: Arc<TransferCenter>,
    id: u64,
    complete: bool,
}
impl Ticket {
    pub async fn allow(&self, bytes: u64, cancel: &CancellationToken) -> bool {
        let mut updates = self.center.updates.subscribe();
        loop {
            if cancel.is_cancelled() {
                return false;
            }
            let delay = {
                let mut queue = self.center.queue();
                if queue.eligible(self.id) {
                    let delay = queue.delay(bytes);
                    if delay.is_zero() {
                        return true;
                    }
                    Some(delay)
                } else {
                    None
                }
            };
            tokio::select! {
                ()=cancel.cancelled()=>return false,
                _=updates.changed()=>{},
                ()=tokio::time::sleep(delay.unwrap_or_default()), if delay.is_some()=>{},
            }
        }
    }
    pub(crate) fn start(&self, start: u64, remaining: Option<u64>) {
        if let Some(row) = self.center.queue().rows.get_mut(&self.id) {
            row.bytes = start;
            if row.total.is_none() {
                row.total = remaining.map(|n| n.saturating_add(start));
            }
        }
    }
    pub fn quantum(&self) -> usize {
        match self.center.queue().limit {
            0 => usize::MAX,
            limit => (limit as usize * 16).clamp(512, 256 * 1024),
        }
    }
    pub fn received(&self, n: u64) {
        let mut q = self.center.queue();
        if let Some(row) = q.rows.get_mut(&self.id) {
            row.bytes = row.bytes.saturating_add(n);
        }
        let now = Instant::now();
        q.trim(now);
        if let Some((at, bytes)) = q.buckets.back_mut()
            && now.duration_since(*at) < Duration::from_millis(100)
        {
            *bytes += n;
        } else {
            q.buckets.push_back((now, n));
        }
    }
    pub fn complete(&mut self) {
        self.complete = true;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut q = self.center.queue();
        if let Some(row) = q.rows.remove(&self.id)
            && self.complete
        {
            q.completed.push_front(row);
            q.completed.truncate(RECENT);
        }
        drop(q);
        self.center.updates.send_replace(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn pause_releases_slot_and_cancellation_does_not_appear_as_success() {
        let center = Arc::new(TransferCenter::default());
        let mut jobs: Vec<_> = (0..=PARALLEL)
            .map(|_| center.enqueue(Path::new("mods/Sodium.jar"), Some(100)))
            .collect();
        let cancel = CancellationToken::new();
        assert!(center.snapshot().rows[PARALLEL].waiting);
        center.configure(Some(jobs[0].id), Some(true), None);
        assert!(jobs[PARALLEL].allow(1, &cancel).await);
        assert!(
            tokio::time::timeout(Duration::from_millis(30), jobs[0].allow(1, &cancel))
                .await
                .is_err()
        );
        center.configure(None, Some(true), None);
        cancel.cancel();
        assert!(!jobs[1].allow(1, &cancel).await);
        jobs[2].start(31, None);
        jobs[2].received(69);
        jobs[2].complete();
        drop(jobs);
        let view = center.snapshot();
        assert_eq!(view.count, 0);
        assert_eq!(view.completed.len(), 1);
        assert_eq!(view.completed[0].name, "Sodium.jar");
        assert_eq!(view.completed[0].bytes, 100);
    }

    #[tokio::test]
    async fn rate_is_shared_and_waits_are_interruptible() {
        let center = Arc::new(TransferCenter::default());
        let a = center.enqueue(Path::new("a"), None);
        let b = center.enqueue(Path::new("b"), None);
        let token = CancellationToken::new();
        center.configure(None, None, Some(16));
        assert!(a.allow(8192, &token).await);
        assert!(
            tokio::time::timeout(Duration::from_millis(50), b.allow(1, &token))
                .await
                .is_err()
        );
        let change = async {
            tokio::time::sleep(Duration::from_millis(15)).await;
            center.configure(None, None, Some(0));
        };
        let (ready, ()) = tokio::join!(
            tokio::time::timeout(Duration::from_millis(200), b.allow(1, &token)),
            change
        );
        assert!(ready.unwrap());
    }
}
