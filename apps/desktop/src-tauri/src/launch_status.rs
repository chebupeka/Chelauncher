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
    stage: Option<LaunchStage>,
    cancellation: Option<CancellationToken>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgressView {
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
            stage: None,
            cancellation: Some(token.clone()),
        };
        token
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
        LaunchProgressView {
            stage: self.lock().stage,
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
