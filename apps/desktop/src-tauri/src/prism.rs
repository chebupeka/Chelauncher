//! Cosmetic handoff. No process may depend on the presence of the art or on
//! the window probe succeeding. Keep the two lifetimes scoped to the launch.
mod pack;

use crate::{
    AppState,
    launch_status::{Landing, LaunchStatus},
};
use chelauncher_domain::{instance::LoaderType, launch::LaunchPlan};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};

/// Closed set shared with the webview. Only trusted, fixed JVM options
/// and embedded resources can be selected by a stored theme preference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub enum Theme {
    A,
    B,
    #[default]
    #[serde(other)]
    C,
}

impl Theme {
    fn property(self) -> &'static str {
        match self {
            Self::A => "-Dchelauncher.menu.prism.theme=A",
            Self::B => "-Dchelauncher.menu.prism.theme=B",
            Self::C => "-Dchelauncher.menu.prism.theme=C",
        }
    }
}

/// Installation is optional and local. Older callers that send no preference
/// leave the pack list alone. Do the archive work off the async executor.
pub async fn prepare(
    state: &AppState,
    plan: &mut LaunchPlan,
    version: &str,
    loader: LoaderType,
    enabled: Option<bool>,
    theme: Theme,
    themed: bool,
) -> Option<pack::DarkSplash> {
    let enabled = enabled?;
    let root = state.paths.root.clone();
    let game = plan.working_directory.clone();
    let id = version.to_owned();
    // The menu mod draws its own scene and keeps the player's manual selection.
    // Do not put an opaque vanilla overlay in front of those themes.
    let mode = if enabled && themed {
        plan.jvm_args
            .push("-Dchelauncher.menu.prism=true".to_owned());
        plan.jvm_args.push(theme.property().to_owned());
        if matches!(loader, LoaderType::Fabric | LoaderType::Quilt) {
            state.launch_status.set_scene(Landing::Intro);
            pack::Mode::Off
        } else {
            // Forge's early GL window reads the dark splash preference
            // before a menu mod can run. Keep its rendering path intact.
            pack::Mode::ForgeSplash
        }
    } else if enabled {
        state.launch_status.set_scene(Landing::Panorama);
        pack::Mode::Panorama(theme)
    } else {
        pack::Mode::Off
    };
    tokio::task::spawn_blocking(move || pack::apply(&root, &game, &id, mode))
        .await
        .ok()
        .flatten()
}

#[cfg(windows)]
fn visible(pid: u32) -> bool {
    chelauncher_webview::game_window_visible(pid)
}
#[cfg(not(windows))]
fn visible(_pid: u32) -> bool {
    true
}

const CHECK: Duration = Duration::from_millis(125);
// A big modpack can spend minutes applying mixins before its first GL call.
// Bound the wait for clients with unrecognised window classes. Esc still
// dismisses the flight immediately, independently of this timeout.
const LIMIT: Duration = Duration::from_secs(300);

#[derive(Default)]
struct WindowSamples {
    pid: u32,
    consecutive: u8,
}

impl WindowSamples {
    fn stable(&mut self, pid: u32, visible: bool, presenting: bool) -> bool {
        if self.pid != pid || !visible {
            self.consecutive = 0;
            self.pid = pid;
        }
        if pid != 0 && visible {
            self.consecutive = self.consecutive.saturating_add(1);
        }
        // Only defer the launcher minimize. Java is already running. A
        // hidden, disconnected or slow webview can't hold it for over 2 s
        // after the first stable sample (16 intervals of 125 ms).
        self.consecutive >= 4 && (!presenting || self.consecutive >= 17)
    }
}

/// A launched JVM can take a long time to create a window. A transient window
/// must survive several samples. Always fail open in the case of a custom client.
pub async fn wait_for_window(pid: &AtomicU32, status: &LaunchStatus) -> bool {
    let mut samples = WindowSamples::default();
    let deadline = tokio::time::Instant::now() + LIMIT;
    while status.opening() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(CHECK).await;
        let current = pid.load(Ordering::Acquire);
        let visible_now = current != 0 && visible(current);
        // The animation may react on the first frame. Only minimize after
        // confirming a stable game surface, even if a log hinted at it sooner.
        let presenting = status.window_sample(visible_now);
        if samples.stable(current, visible_now, presenting) {
            return pid.load(Ordering::Acquire) == current;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_settings_and_unknown_illustrations_fall_back_to_c() {
        for id in ["A", "B", "C", "next"] {
            let theme: Theme = serde_json::from_value(serde_json::json!(id)).unwrap();
            let expected = if id == "next" { "C" } else { id };
            assert_eq!(
                theme.property(),
                format!("-Dchelauncher.menu.prism.theme={expected}")
            );
        }
        assert_eq!(Theme::default(), Theme::C);
    }

    #[test]
    fn the_camera_can_finish_early_but_cannot_hold_a_visible_game_indefinitely() {
        let mut samples = WindowSamples::default();
        for _ in 0..6 {
            assert!(!samples.stable(35, true, true));
        }
        assert!(samples.stable(35, true, false));
        for _ in 0..16 {
            assert!(!samples.stable(41, true, true));
        }
        assert!(samples.stable(41, true, true));
    }

    #[test]
    fn only_a_continuously_visible_window_of_one_jvm_can_finish_the_flight() {
        let mut samples = WindowSamples::default();
        for _ in 0..5 {
            assert!(!samples.stable(0, true, false));
        }
        for _ in 0..3 {
            assert!(!samples.stable(35, true, false));
        }
        assert!(!samples.stable(41, true, false));
        assert!(!samples.stable(41, false, false));
        for _ in 0..3 {
            assert!(!samples.stable(41, true, false));
        }
        assert!(samples.stable(41, true, false));
        assert!(!samples.stable(0, false, false));
    }
}
