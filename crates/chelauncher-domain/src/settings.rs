use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{DomainError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JavaPreference {
    Auto,
    Custom { executable: PathBuf },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub instances_directory: PathBuf,
    pub memory_mib: u32,
    /// Picks memory from installed RAM at launch instead of `memory_mib`.
    #[serde(default = "enabled")]
    pub memory_auto: bool,
    pub java: JavaPreference,
    pub concurrent_downloads: u8,
    pub check_updates_on_startup: bool,
    #[serde(default)]
    pub game_window: GameWindow,
    #[serde(default)]
    pub extra_jvm_args: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameWindow {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fullscreen: bool,
}

impl GameWindow {
    /// Game arguments; empty for defaults so legacy versions keep their own window logic.
    pub fn game_args(&self) -> Vec<String> {
        let mut arguments = Vec::new();
        if let (Some(width), Some(height)) = (self.width, self.height) {
            arguments.extend([
                "--width".into(),
                width.to_string(),
                "--height".into(),
                height.to_string(),
            ]);
        }
        if self.fullscreen {
            arguments.push("--fullscreen".into());
        }
        arguments
    }
}

/// Client G1 profile: short collector pauses instead of the server-oriented Aikar flags,
/// whose long pauses show up as freezes in a game running at 60 FPS.
pub fn performance_jvm_args(memory_mib: u32) -> Vec<String> {
    let mut arguments = [
        "-XX:+UseG1GC",
        "-XX:+UnlockExperimentalVMOptions",
        "-XX:MaxGCPauseMillis=50",
        "-XX:G1NewSizePercent=20",
        "-XX:G1ReservePercent=20",
    ]
    .map(String::from)
    .to_vec();
    if memory_mib >= 8_192 {
        arguments.push("-XX:G1HeapRegionSize=16M".into());
    }
    arguments.extend([
        "-XX:+ParallelRefProcEnabled".into(),
        "-XX:+PerfDisableSharedMem".into(),
    ]);
    arguments
}

/// The JVM refuses to start with two collectors, so a player's own choice wins.
pub fn selects_garbage_collector(arguments: &[String]) -> bool {
    arguments
        .iter()
        .any(|argument| argument.starts_with("-XX:+Use") && argument.ends_with("GC"))
}

fn enabled() -> bool {
    true
}

/// Memory for Minecraft by installed RAM: 8 GB → 4 GB, 16 GB → 10 GB, 32 GB and more → 12 GB.
pub fn recommended_memory_mib(physical_memory_mib: u64) -> u32 {
    // Thresholds sit between the nominal sizes because Windows reports slightly less RAM.
    match physical_memory_mib {
        0..6_144 => 2_048,
        6_144..12_288 => 4_096,
        12_288..24_576 => 10_240,
        _ => 12_288,
    }
}

impl GlobalSettings {
    pub fn validate(&self, physical_memory_mib: Option<u64>) -> Result<()> {
        if self.memory_mib < 1024 {
            return Err(DomainError::InvalidInput {
                field: "memoryMib",
                reason: "must be at least 1024 MiB".into(),
            });
        }
        if let Some(total) = physical_memory_mib
            && u64::from(self.memory_mib) > total.saturating_sub(1024)
        {
            return Err(DomainError::InvalidInput {
                field: "memoryMib",
                reason: "must leave at least 1024 MiB for the operating system".into(),
            });
        }
        for size in [self.game_window.width, self.game_window.height]
            .into_iter()
            .flatten()
        {
            if !(320..=7_680).contains(&size) {
                return Err(DomainError::InvalidInput {
                    field: "gameWindow",
                    reason: "window size must be between 320 and 7680 pixels".into(),
                });
            }
        }
        if self.game_window.width.is_some() != self.game_window.height.is_some() {
            return Err(DomainError::InvalidInput {
                field: "gameWindow",
                reason: "width and height must be set together".into(),
            });
        }
        if self
            .extra_jvm_args
            .iter()
            .any(|argument| argument.is_empty() || argument.contains(char::from(0)))
        {
            return Err(DomainError::InvalidInput {
                field: "extraJvmArgs",
                reason: "arguments must be non-empty and must not contain NUL".into(),
            });
        }
        if !(1..=16).contains(&self.concurrent_downloads) {
            return Err(DomainError::InvalidInput {
                field: "concurrentDownloads",
                reason: "must be between 1 and 16".into(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recommended_memory_follows_installed_ram() {
        assert_eq!(recommended_memory_mib(4_000), 2_048);
        assert_eq!(recommended_memory_mib(8_100), 4_096);
        assert_eq!(recommended_memory_mib(16_200), 10_240);
        assert_eq!(recommended_memory_mib(32_500), 12_288);
        assert_eq!(recommended_memory_mib(65_000), 12_288);
    }

    #[test]
    fn performance_flags_scale_with_memory() {
        assert!(!performance_jvm_args(4_096).contains(&"-XX:G1HeapRegionSize=16M".to_string()));
        assert!(performance_jvm_args(10_240).contains(&"-XX:G1HeapRegionSize=16M".to_string()));
        assert!(selects_garbage_collector(&["-XX:+UseZGC".into()]));
        assert!(!selects_garbage_collector(&[
            "-XX:+ParallelRefProcEnabled".into()
        ]));
    }

    #[test]
    fn default_window_adds_no_arguments() {
        assert_eq!(GameWindow::default().game_args().len(), 0);
        let window = GameWindow {
            width: Some(1280),
            height: Some(720),
            fullscreen: true,
        };
        assert_eq!(
            window.game_args(),
            ["--width", "1280", "--height", "720", "--fullscreen"]
        );
    }
}
