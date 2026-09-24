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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessExit {
    pub code: Option<i32>,
    pub success: bool,
}
