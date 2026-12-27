use std::{collections::BTreeMap, sync::LazyLock};

use chelauncher_domain::{DomainError, Result};
use regex::Regex;

use crate::{
    metadata::{Argument, VersionMetadata},
    rules::{RuleContext, rules_allow},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedArguments {
    pub jvm: Vec<String>,
    pub game: Vec<String>,
}

pub fn resolve_arguments(
    metadata: &VersionMetadata,
    variables: &BTreeMap<String, String>,
    context: &RuleContext,
) -> Result<ResolvedArguments> {
    if let Some(arguments) = &metadata.arguments {
        return Ok(ResolvedArguments {
            jvm: resolve_argument_list(&arguments.jvm, variables, context)?,
            game: resolve_argument_list(&arguments.game, variables, context)?,
        });
    }
    let legacy =
        metadata
            .minecraft_arguments
            .as_deref()
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: format!("Minecraft metadata {}", metadata.id),
                reason: "contains neither modern nor legacy arguments".into(),
            })?;
    Ok(ResolvedArguments {
        jvm: Vec::new(),
        game: split_legacy_arguments(legacy)?
            .into_iter()
            .map(|argument| substitute(&argument, variables))
            .collect::<Result<Vec<_>>>()?,
    })
}

fn resolve_argument_list(
    arguments: &[Argument],
    variables: &BTreeMap<String, String>,
    context: &RuleContext,
) -> Result<Vec<String>> {
    let mut result = Vec::new();
    for argument in arguments {
        match argument {
            Argument::Plain(value) => result.push(substitute(value, variables)?),
            Argument::Conditional { rules, value } if rules_allow(rules, context)? => {
                for item in value.values() {
                    result.push(substitute(item, variables)?);
                }
            }
            Argument::Conditional { .. } => {}
        }
    }
    Ok(result)
}

fn substitute(value: &str, variables: &BTreeMap<String, String>) -> Result<String> {
    static PLACEHOLDER: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"\$\{([A-Za-z0-9_]+)\}"));
    if !value.contains("${") {
        return Ok(value.to_owned());
    }
    let placeholder = PLACEHOLDER
        .as_ref()
        .map_err(|error| DomainError::Internal(error.to_string()))?;
    let mut missing = None;
    let replaced = placeholder.replace_all(value, |captures: &regex::Captures<'_>| {
        let key = &captures[1];
        if let Some(value) = variables.get(key) {
            value.clone()
        } else {
            missing = Some(key.to_owned());
            captures[0].to_owned()
        }
    });
    if let Some(key) = missing {
        return Err(DomainError::IntegrityFailure {
            artifact: "Minecraft launch arguments".into(),
            reason: format!("missing value for ${{{key}}}"),
        });
    }
    Ok(replaced.into_owned())
}

fn split_legacy_arguments(input: &str) -> Result<Vec<String>> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut quote = None;
    let mut escaped = false;
    for character in input.chars() {
        if escaped {
            current.push(character);
            escaped = false;
            continue;
        }
        if character == '\\' {
            escaped = true;
            continue;
        }
        if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                current.push(character);
            }
            continue;
        }
        if character.is_whitespace() && quote.is_none() {
            if !current.is_empty() {
                result.push(std::mem::take(&mut current));
            }
        } else {
            current.push(character);
        }
    }
    if escaped || quote.is_some() {
        return Err(DomainError::IntegrityFailure {
            artifact: "legacy Minecraft arguments".into(),
            reason: "unterminated escape or quote".into(),
        });
    }
    if !current.is_empty() {
        result.push(current);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_arguments_keep_quoted_values_together() {
        assert_eq!(
            split_legacy_arguments("--username Alex --title \"My Pack\"").unwrap(),
            ["--username", "Alex", "--title", "My Pack"]
        );
    }

    #[test]
    fn unresolved_placeholders_are_rejected() {
        assert!(substitute("--token=${auth_access_token}", &BTreeMap::new()).is_err());
    }

    #[test]
    fn conditional_arguments_use_rule_context() {
        let metadata: VersionMetadata = serde_json::from_str(
            r#"{
              "id":"test","mainClass":"Main","downloads":{},"libraries":[],
              "arguments":{"game":[
                "--plain",
                {"rules":[{"action":"allow","os":{"name":"windows"}}],"value":["--os","windows"]}
              ],"jvm":[]}
            }"#,
        )
        .unwrap();
        let context = RuleContext {
            os_name: "windows".into(),
            os_arch: "x86_64".into(),
            os_version: "10".into(),
            features: BTreeMap::new(),
        };
        let resolved = resolve_arguments(&metadata, &BTreeMap::new(), &context).unwrap();
        assert_eq!(resolved.game, ["--plain", "--os", "windows"]);
    }
}
