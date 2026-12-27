//! Only explicit loader reports can identify a suspect. Never infer one from a stack
//! frame, list of loaded mods, package prefix, or the last jar mentioned in a log.
use self::Problem::{Duplicate, Entrypoint, Incompatible, Requirement, Suspect};
use chelauncher_domain::launch::ModDiagnosis;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
enum Problem {
    Requirement,
    Incompatible,
    Entrypoint,
    Duplicate,
    Suspect,
}
static RULES: LazyLock<Vec<(Problem, Regex)>> = LazyLock::new(|| {
    [
        (Requirement, r"(?i)\bmod '[^'\n]+' \(([a-z][\w.-]+)\) [^\n]{0,100}?requires [^'\n]{0,150}?'[^'\n]+' \(([a-z][\w.-]+)\)"),
        (Requirement, r#"(?i)\bmod\s+['"]?([a-z][\w.-]+)['"]?\s+requires\s+['"]?([a-z][\w.-]+)\s*['"]?\s+(?:\d|\[|\(|version|or |[<>])"#),
        (Requirement, r"(?i)\bmod id:\s*'([a-z][\w.-]+)',\s*requested by:\s*'([a-z][\w.-]+)'"),
        (Incompatible, r"(?i)\bmod '[^'\n]+' \(([a-z][\w.-]+)\)[^\n]{0,100}?(?:is incompatible with|breaks|conflicts with)[^'\n]{0,120}'[^'\n]+' \(([a-z][\w.-]+)\)"),
        (Duplicate, r#"(?i)(?:found )?duplicate mods?[!: ]+(?:mod id:?\s*)?['"]?([a-z][\w.-]+)['"]?\s*(?:from|\[|:|,|$)"#),
        (Entrypoint, r#"(?i)could not execute entrypoint [^\n]{0,130}?provided by ['"]([a-z][\w.-]+)['"]"#),
        (Entrypoint, r#"(?i)(?:mixin (?:apply|prepare) failed|mixin \[[^\n]+?\])[^\n]{0,220}?from mod ['"]?([a-z][\w.-]+)"#),
        (Entrypoint, r#"(?i)mixin \[[^\]\n]{0,250}?from mod ['"]?([a-z][\w.-]+)['"]?\][^\n]{0,140}?failed"#),
        (Entrypoint, r"(?i)\(([a-z][\w.-]+)\)\s+(?:has failed to load correctly|encountered an error during)"),
        (Entrypoint, r"(?i)^\s*(?:failure message:\s*)?([a-z][\w.-]+) has failed to load correctly"),
        (Suspect, r"(?i)^\s*suspected mods?:\s*[^()\n]*\(([a-z][\w.-]+)\)"),
        (Suspect, r"(?i)^\s*failure message:\s*.*?\(([a-z][\w.-]+)\)\s+(?:has failed|encountered an error)"),
    ].into_iter().map(|(p,rule)| (p,Regex::new(rule).expect("static crash signature"))).collect()
});

/// Keep explicit bounds from loader diagnostics. Do not guess a compatible release.
fn constraint(line: &str) -> String {
    static RANGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?i)expected range:\s*['"]([^'"\r\n]{1,60})['"]"#).unwrap());
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?i)\brequires\s+(?:version\s+|['"]?[a-z][\w.-]+['"]?\s+)([0-9][a-z0-9+._-]{0,40})(?:\s+or\s+(later|newer|above|higher|earlier|below|older))?(?:\s+of\s+|$|,)"#).unwrap()
    });
    if let Some(cap) = RANGE.captures(line) {
        return format!(" Требуемый диапазон — {}.", &cap[1]);
    }
    if let Some(cap) = VERSION.captures(line) {
        let direction = cap.get(2).map(|s| s.as_str().to_ascii_lowercase());
        let op = match direction.as_deref() {
            Some("earlier" | "older" | "below") => "≤ ",
            Some(_) => "≥ ",
            None => "",
        };
        return format!(" Нужна версия {op}{}.", &cap[1]);
    }
    String::new()
}

pub(super) fn mod_problem(output: &str) -> Option<ModDiagnosis> {
    if [
        "OutOfMemoryError",
        "UnsupportedClassVersionError",
        "GLFW error 65542",
        "Could not reserve enough space",
        "No space left on device",
        "There is not enough space on the disk",
        "Недостаточно места на диске",
        "os::commit_memory",
        "There is insufficient memory for the Java Runtime Environment",
        "Invalid maximum heap size",
        "Initial heap size set to a larger value",
    ]
    .iter()
    .any(|e| output.contains(e))
    {
        return None;
    }
    for (problem, pattern) in RULES.iter() {
        for line in output.lines().filter(|l| l.len() <= 4096) {
            let Some(cap) = pattern.captures(line) else {
                continue;
            };
            let mut id = cap[1].to_ascii_lowercase();
            let mut other = cap.get(2).map(|m| m.as_str().to_ascii_lowercase());
            if line.to_ascii_lowercase().contains("requested by:")
                && let Some(s) = other.as_mut()
            {
                std::mem::swap(&mut id, s);
            }
            if matches!(problem, Duplicate)
                && matches!(id.as_str(), "found" | "detected" | "id" | "mod" | "mods")
            {
                continue;
            }
            if id.len() > 100 || other.as_ref().is_some_and(|s| s.len() > 100) {
                continue;
            }
            let related = other.as_deref().unwrap_or_default();
            let mut recommendation = match problem {
                Requirement
                    if matches!(
                        related,
                        "minecraft"
                            | "fabricloader"
                            | "quilt_loader"
                            | "java"
                            | "forge"
                            | "neoforge"
                    ) =>
                {
                    format!(
                        "Для «{id}» нужна другая версия {related}. Выберите версию мода, подходящую для этой сборки."
                    )
                }
                Requirement => format!(
                    "«{id}» требует «{related}». Проверьте указанную в логе версию зависимости, установите или включите её."
                ),
                Incompatible => format!(
                    "«{id}» конфликтует с «{related}». Подберите совместимые версии или отключите один из модов."
                ),
                Duplicate => format!(
                    "Две копии «{id}». В разделе дубликатов сравните имена файлов и оставьте одну совместимую версию."
                ),
                Entrypoint | Suspect => format!(
                    "В отчёте указан «{id}». Проверьте его версию и зависимости. Для проверки можно временно отключить мод. Не открывайте важный мир без его модов."
                ),
            };
            if matches!(problem, Requirement) {
                recommendation.push_str(&constraint(line));
            }
            return Some(ModDiagnosis {
                mod_id: id,
                related_id: other,
                recommendation,
                evidence: line.trim().chars().take(360).collect(),
                can_disable: matches!(problem, Incompatible | Entrypoint | Suspect),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loader_evidence() {
        let cases = [
            (
                "- Mod 'One' (one) 1.0 requires version 2.0 or later of mod 'Two' (two), which is missing!",
                "one",
                Some("two"),
                false,
            ),
            (
                "Mod ID: 'lib', Requested by: 'forge_user', Expected range: '[2.0,)'",
                "forge_user",
                Some("lib"),
                false,
            ),
            (
                "Mod armor requires cloth_config 11.0 or above",
                "armor",
                Some("cloth_config"),
                false,
            ),
            (
                "Mod 'Alpha' (alpha) 1.2 is incompatible with any version of mod 'Beta' (beta), but it is present",
                "alpha",
                Some("beta"),
                true,
            ),
            (
                "Could not execute entrypoint stage 'main' due to errors, provided by 'roads' at 'foo.Main'",
                "roads",
                None,
                true,
            ),
            (
                "Mixin apply failed test.mixins.json:Foo from mod fast_map -> foo",
                "fast_map",
                None,
                true,
            ),
            (
                "Mixin [foo.mixins.json:Bar from mod my_map] FAILED during APPLY",
                "my_map",
                None,
                true,
            ),
            (
                "Failure message: My Fancy Name (real_id) has failed to load correctly",
                "real_id",
                None,
                true,
            ),
            (
                "Suspected Mods: Better Camera (camera_mod), Version: 1.0",
                "camera_mod",
                None,
                true,
            ),
            (
                "Duplicate mods: testmod: a.jar, b.jar",
                "testmod",
                None,
                false,
            ),
        ];
        for (msg, id, other, can) in cases {
            let d = mod_problem(msg).unwrap_or_else(|| panic!("{msg}"));
            assert_eq!(
                (d.mod_id.as_str(), d.related_id.as_deref(), d.can_disable),
                (id, other, can)
            );
        }
    }
    #[test]
    fn gives_the_exact_reported_range() {
        for (msg, version) in [
            (
                "- Mod 'One' (one) 1.0 requires version 2.0 or later of mod 'Two' (two), which is missing!",
                "≥ 2.0",
            ),
            ("Mod armor requires cloth_config 11.0 or above", "≥ 11.0"),
            (
                "Mod ID: 'lib', Requested by: 'forge_user', Expected range: '[2.0,)'",
                "[2.0,)",
            ),
        ] {
            assert!(mod_problem(msg).unwrap().recommendation.contains(version));
        }
    }

    #[test]
    fn does_not_guess() {
        assert!(mod_problem("Duplicate mods found: see log").is_none());
        assert!(mod_problem("Loaded 200 mods, last.jar\nat foo.Bar(Baz.java:23)").is_none());
        assert!(mod_problem("OutOfMemoryError\nMixin apply failed x from mod innocent").is_none());
    }
}
