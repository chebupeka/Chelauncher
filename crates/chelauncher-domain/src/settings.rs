use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{DomainError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JavaPreference {
    Auto,
    Custom { executable: PathBuf },
}

/// Only vanilla launches use this policy. Legacy keeps the original startup path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum VanillaMode {
    #[default]
    Legacy,
    Cjava,
}

/// Approved arguments tested together with the managed JVM version probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JvmProfile {
    #[default]
    Default,
    Generational21,
    Generational25,
    Compact25,
}

impl JvmProfile {
    pub fn for_vanilla(
        mode: VanillaMode,
        java: u16,
        memory_mib: u32,
        threads: usize,
        supplied: &[String],
    ) -> Self {
        // Avoid competing with the render thread on small CPUs and leave
        // collector and heap tuning to users who supplied their own flags.
        if memory_mib < 3072
            || threads < 6
            || supplied.iter().any(|arg| {
                arg.starts_with("-X")
                    || arg.starts_with('@')
                    || arg.starts_with("-agent")
                    || arg.starts_with("-javaagent:")
            })
        {
            return Self::Default;
        }
        match (mode, java) {
            (VanillaMode::Cjava, 21) => Self::Generational21,
            (VanillaMode::Cjava, 25) => Self::Compact25,
            _ => Self::Default,
        }
    }

    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            Self::Default => &[],
            Self::Generational21 => &["-XX:+UseZGC", "-XX:+ZGenerational"],
            Self::Generational25 => &["-XX:+UseZGC"],
            Self::Compact25 => &["-XX:+UseZGC", "-XX:+UseCompactObjectHeaders"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalSettings {
    pub instances_directory: PathBuf,
    pub memory_mib: u32,
    /// Picks memory from installed RAM at launch instead of `memory_mib`.
    #[serde(default = "enabled")]
    pub memory_auto: bool,
    #[serde(default)]
    pub vanilla_mode: VanillaMode,
    /// Independent opt-in, also available on baseline runs for comparison.
    #[serde(default)]
    pub measure_vanilla: bool,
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

/// Leave RAM for the OS, off-heap buffers and integrated graphics. Older clients
/// have smaller live sets. Java 25 games follow the 26.4 launcher heap budget.
pub fn vanilla_memory_mib(physical_memory_mib: u64, java_major: u16) -> u32 {
    let (share, ceiling) = match java_major {
        ..=8 => (3, 2048),
        9..=24 => (3, 4096),
        _ => (4, 4096),
    };
    let budget = (physical_memory_mib / share).clamp(1024, ceiling);
    u32::try_from(budget / 64 * 64).unwrap_or(4096)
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
    fn vanilla_heap_budget_leaves_room_for_graphics_and_the_os() {
        assert_eq!(vanilla_memory_mib(3_900, 25), 1024);
        assert_eq!(vanilla_memory_mib(8_192, 25), 2048);
        assert_eq!(vanilla_memory_mib(14_077, 21), 4096);
        assert_eq!(vanilla_memory_mib(14_077, 25), 3456);
        assert_eq!(vanilla_memory_mib(16_384, 8), 2048);
        assert_eq!(vanilla_memory_mib(64_000, 25), 4096);
    }

    #[test]
    fn old_settings_never_opt_in_to_an_agent() {
        let mut settings: GlobalSettings = serde_json::from_str(
            r#"{
          "instancesDirectory": "packs", "memoryMib": 6144, "java": {"mode": "AUTO"},
          "concurrentDownloads": 4, "checkUpdatesOnStartup": true
        }"#,
        )
        .unwrap();
        assert_eq!(settings.vanilla_mode, VanillaMode::Legacy);
        settings.vanilla_mode = VanillaMode::Cjava;
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains(r#""vanillaMode":"CJAVA""#));
        assert_eq!(
            serde_json::from_str::<GlobalSettings>(&json).unwrap(),
            settings
        );
    }

    #[test]
    fn tuning_depends_on_actual_java_capacity_and_user_flags() {
        let profile = |mode, java| JvmProfile::for_vanilla(mode, java, 4096, 8, &[]);
        assert_eq!(profile(VanillaMode::Legacy, 25), JvmProfile::Default);
        assert_eq!(profile(VanillaMode::Legacy, 21), JvmProfile::Default);
        assert_eq!(JvmProfile::Generational25.arguments(), ["-XX:+UseZGC"]);
        assert_eq!(
            profile(VanillaMode::Cjava, 21).arguments(),
            ["-XX:+UseZGC", "-XX:+ZGenerational"]
        );
        assert_eq!(
            profile(VanillaMode::Cjava, 25).arguments(),
            ["-XX:+UseZGC", "-XX:+UseCompactObjectHeaders"]
        );
        for major in [8, 16, 17, 22, 26] {
            assert_eq!(profile(VanillaMode::Cjava, major), JvmProfile::Default);
        }
        for flag in [
            "-XX:+UseG1GC",
            "-Xmx2G",
            "-XX:MaxGCPauseMillis=60",
            "@settings.txt",
        ] {
            assert_eq!(
                JvmProfile::for_vanilla(VanillaMode::Cjava, 25, 4096, 8, &[flag.into()]),
                JvmProfile::Default
            );
        }
        assert_eq!(
            JvmProfile::for_vanilla(VanillaMode::Cjava, 21, 2048, 12, &[]),
            JvmProfile::Default
        );
        assert_eq!(
            JvmProfile::for_vanilla(VanillaMode::Cjava, 25, 4096, 4, &[]),
            JvmProfile::Default
        );
    }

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
