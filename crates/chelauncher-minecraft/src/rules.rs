use std::collections::BTreeMap;

use chelauncher_domain::{DomainError, Result};
use regex::Regex;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuleAction {
    Allow,
    Disallow,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub action: RuleAction,
    #[serde(default)]
    pub os: Option<OperatingSystemRule>,
    #[serde(default)]
    pub features: BTreeMap<String, bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OperatingSystemRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleContext {
    pub os_name: String,
    pub os_arch: String,
    pub os_version: String,
    pub features: BTreeMap<String, bool>,
}

impl RuleContext {
    pub fn current() -> Self {
        let os_name = match std::env::consts::OS {
            "macos" => "osx",
            other => other,
        };
        let os_arch = match std::env::consts::ARCH {
            "x86" => "x86",
            "x86_64" => "x86_64",
            "aarch64" => "arm64",
            other => other,
        };
        Self {
            os_name: os_name.into(),
            os_arch: os_arch.into(),
            os_version: String::new(),
            features: BTreeMap::new(),
        }
    }
}

pub fn rules_allow(rules: &[Rule], context: &RuleContext) -> Result<bool> {
    if rules.is_empty() {
        return Ok(true);
    }
    let mut allowed = false;
    for rule in rules {
        if rule_matches(rule, context)? {
            allowed = rule.action == RuleAction::Allow;
        }
    }
    Ok(allowed)
}

fn rule_matches(rule: &Rule, context: &RuleContext) -> Result<bool> {
    if let Some(os) = &rule.os {
        if os
            .name
            .as_ref()
            .is_some_and(|name| name != &context.os_name)
            || os
                .arch
                .as_ref()
                .is_some_and(|arch| arch != &context.os_arch)
        {
            return Ok(false);
        }
        if let Some(pattern) = &os.version {
            let regex = Regex::new(pattern).map_err(|error| DomainError::IntegrityFailure {
                artifact: "Minecraft OS rule".into(),
                reason: format!("invalid version regular expression: {error}"),
            })?;
            if !regex.is_match(&context.os_version) {
                return Ok(false);
            }
        }
    }
    Ok(rule
        .features
        .iter()
        .all(|(name, expected)| context.features.get(name).copied().unwrap_or(false) == *expected))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows() -> RuleContext {
        RuleContext {
            os_name: "windows".into(),
            os_arch: "x86_64".into(),
            os_version: "10.0.26100".into(),
            features: BTreeMap::new(),
        }
    }

    #[test]
    fn no_rules_means_allowed() {
        assert!(rules_allow(&[], &windows()).unwrap());
    }

    #[test]
    fn last_matching_rule_wins() {
        let rules: Vec<Rule> = serde_json::from_str(
            r#"[
              {"action":"allow"},
              {"action":"disallow","os":{"name":"windows"}}
            ]"#,
        )
        .unwrap();
        assert!(!rules_allow(&rules, &windows()).unwrap());
    }

    #[test]
    fn absent_feature_is_false() {
        let rules: Vec<Rule> =
            serde_json::from_str(r#"[{"action":"allow","features":{"is_demo_user":true}}]"#)
                .unwrap();
        assert!(!rules_allow(&rules, &windows()).unwrap());
    }
}
