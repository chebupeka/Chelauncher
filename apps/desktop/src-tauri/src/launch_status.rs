//! What the launcher is doing right now, polled by the UI for the progress bar.

use std::sync::{Arc, Mutex, PoisonError};

use chelauncher_core::{DownloadActivity, LaunchProgress};
use chelauncher_domain::launch::LaunchStage;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

#[derive(Debug)]
pub struct LaunchStatus {
    activity: Arc<DownloadActivity>,
    current: Mutex<Current>,
}

#[derive(Debug, Default)]
struct Current {
    running: bool,
    stage: Option<LaunchStage>,
    cancellation: Option<CancellationToken>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgressView {
    pub running: bool,
    pub stage: Option<LaunchStage>,
    pub files_planned: u64,
    pub files_done: u64,
    pub bytes_received: u64,
}

impl LaunchStatus {
    pub fn new(activity: Arc<DownloadActivity>) -> Self {
        Self {
            activity,
            current: Mutex::default(),
        }
    }

    /// Starts tracking a launch and returns the token that cancels its preparation.
    pub fn begin(&self) -> CancellationToken {
        let token = CancellationToken::new();
        self.activity.reset_files();
        *self.lock() = Current {
            running: false,
            stage: None,
            cancellation: Some(token.clone()),
        };
        token
    }

    pub fn running(&self) {
        let mut current = self.lock();
        current.running = true;
        current.cancellation = None;
    }

    pub fn finish(&self) {
        *self.lock() = Current::default();
    }

    pub fn cancel(&self) {
        if let Some(token) = &self.lock().cancellation {
            token.cancel();
        }
    }

    pub fn view(&self) -> LaunchProgressView {
        let counters = self.activity.snapshot();
        let current = self.lock();
        LaunchProgressView {
            running: current.running,
            stage: current.stage,
            files_planned: counters.files_planned,
            files_done: counters.files_done,
            bytes_received: counters.bytes_received,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Current> {
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl LaunchProgress for LaunchStatus {
    fn stage(&self, stage: LaunchStage) {
        self.activity.reset_files();
        self.lock().stage = Some(stage);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_stops_at_the_running_game_and_resets_on_exit() {
        let status = LaunchStatus::new(Arc::default());
        let first = status.begin();
        status.cancel();
        assert!(first.is_cancelled());
        status.finish();
        let second = status.begin();
        status.running();
        assert!(status.view().running);
        status.cancel();
        assert!(!second.is_cancelled());
        status.finish();
        assert!(!status.view().running);
    }
}
