//! What the launcher is doing right now, polled by the UI for the progress bar.

use std::sync::{Arc, Mutex, PoisonError};

use chelauncher_core::{DownloadActivity, LaunchProgress};
use chelauncher_domain::launch::LaunchStage;
use chelauncher_platform::process::ClientPhase;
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
    presenting: bool,
    handoff: Handoff,
    scene: Landing,
    stage: Option<LaunchStage>,
    cancellation: Option<CancellationToken>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Handoff {
    #[default]
    Waiting,
    Visible,
    Ready,
    Dismissed,
}

impl Current {
    fn opening(&self) -> bool {
        self.running && matches!(self.handoff, Handoff::Waiting | Handoff::Visible)
    }
}

/// Match the last launcher frame to the layout available in the actual game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Landing {
    #[default]
    Menu,
    Panorama,
    Intro,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchProgressView {
    pub running: bool,
    pub opening: bool,
    pub window_visible: bool,
    pub boot: Option<ClientPhase>,
    pub scene: Landing,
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
            cancellation: Some(token.clone()),
            ..Current::default()
        };
        token
    }

    pub fn running(&self) {
        let mut current = self.lock();
        current.running = true;
        current.cancellation = None;
    }

    pub fn set_scene(&self, scene: Landing) {
        self.lock().scene = scene;
    }

    pub fn background(&self) {
        self.lock().handoff = Handoff::Dismissed;
    }

    pub fn opening(&self) -> bool {
        self.lock().opening()
    }

    pub fn presenting(&self, pending: bool) {
        self.lock().presenting = pending;
    }

    pub fn window_sample(&self, visible: bool) -> bool {
        let mut current = self.lock();
        if current.opening() {
            current.handoff = if visible {
                Handoff::Visible
            } else {
                Handoff::Waiting
            };
        }
        current.opening() && current.presenting
    }

    pub fn window_ready(&self) {
        let mut current = self.lock();
        if current.opening() {
            current.handoff = Handoff::Ready;
        }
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
            opening: current.opening(),
            window_visible: current.handoff == Handoff::Visible,
            boot: None,
            scene: current.scene,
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
    fn returning_to_the_library_prevents_a_late_minimize_for_this_launch_only() {
        let status = LaunchStatus::new(Arc::default());
        let _ = status.begin();
        status.set_scene(Landing::Intro);
        status.background();
        status.running();
        status.window_sample(true);
        assert_eq!(status.view().scene, Landing::Intro);
        assert!(status.view().running);
        assert!(!status.opening());
        assert!(!status.view().window_visible);
        status.finish();
        let _ = status.begin();
        assert_eq!(status.view().scene, Landing::Menu);
        status.running();
        assert!(status.view().opening);
        assert!(!status.view().window_visible);
        status.window_sample(true);
        assert!(status.view().window_visible);
        status.window_sample(false);
        assert!(!status.view().window_visible);
        status.window_ready();
        assert!(!status.opening());
        assert!(status.view().running);
    }

    #[test]
    fn a_backgrounded_or_finished_flight_cannot_reserve_the_next_handoff() {
        let status = LaunchStatus::new(Arc::default());
        let _ = status.begin();
        status.running();
        status.presenting(true);
        assert!(status.window_sample(true));
        assert!(status.view().window_visible);
        status.background();
        assert!(!status.window_sample(true));
        status.finish();
        let _ = status.begin();
        status.running();
        assert!(!status.window_sample(true));
    }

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
