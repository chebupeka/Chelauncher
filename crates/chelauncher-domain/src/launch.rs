use std::{collections::BTreeMap, path::PathBuf};

use serde::{Deserialize, Serialize};

use crate::{DomainError, Result};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPlan {
    pub java_executable: PathBuf,
    pub jvm_args: Vec<String>,
    pub classpath: Vec<PathBuf>,
    pub main_class: String,
    pub game_args: Vec<String>,
    pub environment: BTreeMap<String, String>,
    pub working_directory: PathBuf,
    pub redacted_argument_indexes: Vec<usize>,
    #[serde(default)]
    pub vanilla: VanillaFeatures,
}

impl LaunchPlan {
    pub fn validate(&self) -> Result<()> {
        if self.main_class.trim().is_empty() {
            return Err(DomainError::InvalidInput {
                field: "mainClass",
                reason: "must not be empty".into(),
            });
        }
        if self.classpath.is_empty() {
            return Err(DomainError::InvalidInput {
                field: "classpath",
                reason: "must contain at least the client artifact".into(),
            });
        }
        if self.jvm_args.iter().any(|argument| argument.contains('\0'))
            || self
                .game_args
                .iter()
                .any(|argument| argument.contains('\0'))
        {
            return Err(DomainError::InvalidInput {
                field: "arguments",
                reason: "must not contain NUL".into(),
            });
        }
        Ok(())
    }

    pub fn classpath_argument(&self) -> String {
        std::env::join_paths(&self.classpath)
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FrameMeasurement {
    #[default]
    Disabled,
    Unavailable,
    Active,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VanillaFeatures {
    pub mode: Option<crate::settings::VanillaMode>,
    #[serde(default)]
    pub measurement: FrameMeasurement,
    pub render_agent: bool,
    pub lwjgl_fix: bool,
}

impl VanillaFeatures {
    pub fn measure_frames(self) -> bool {
        self.measurement == FrameMeasurement::Active
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FrameStats {
    pub frame_count: u64,
    pub duration_ms: u64,
    pub average_fps: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub over50_ms: u64,
    pub over100_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDiagnosis {
    pub mod_id: String,
    pub related_id: Option<String>,
    pub recommendation: String,
    pub evidence: String,
    pub can_disable: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessExit {
    #[serde(default)]
    pub vanilla: VanillaFeatures,
    #[serde(default)]
    pub frame_stats: Option<FrameStats>,
    pub code: Option<i32>,
    pub success: bool,
    /// Log or crash report that explains a failed run.
    #[serde(default)]
    pub log_file: Option<PathBuf>,
    /// Human-readable cause recognized in the output of a failed run.
    #[serde(default)]
    pub crash_hint: Option<String>,
    #[serde(default)]
    pub diagnosis: Option<ModDiagnosis>,
    #[serde(default)]
    pub log_tail: Vec<String>,
}

impl ProcessExit {
    pub fn finished(code: Option<i32>, success: bool) -> Self {
        Self {
            code,
            success,
            vanilla: VanillaFeatures::default(),
            frame_stats: None,
            log_file: None,
            crash_hint: None,
            diagnosis: None,
            log_tail: Vec::new(),
        }
    }
}

/// Visible steps of preparing and starting the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LaunchStage {
    Minecraft,
    Resources,
    Java,
    Loader,
    Starting,
}
