//! Version requirements the way mod loaders read them from JARs: Fabric and Quilt predicates,
//! Maven ranges of Forge and `NeoForge`.
//!
//! A check answers `None` when the versions cannot be compared reliably. Callers then trust the
//! JAR: a wrong refusal would block a mod that works.

use std::cmp::Ordering;

/// What a JAR asks of another mod's version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Constraint {
    Any,
    /// A Fabric or Quilt predicate; space-separated terms must all hold, as in `>=1.21 <=1.21.1`.
    Semantic(String),
    /// A Forge or `NeoForge` Maven range such as `[47,)`.
    Maven(String),
    AnyOf(Vec<Constraint>),
    AllOf(Vec<Constraint>),
}

impl Constraint {
    /// Whether `version` satisfies the constraint; an unknown version only satisfies `Any`.
    pub fn allows(&self, version: Option<&str>) -> Option<bool> {
        match self {
            Self::Any => Some(true),
            Self::AnyOf(items) => items
                .iter()
                .map(|item| item.allows(version))
                .fold(Some(false), either),
            Self::AllOf(items) => items
                .iter()
                .map(|item| item.allows(version))
                .fold(Some(true), both),
            Self::Semantic(predicate) => semantic_allows(predicate, version),
            Self::Maven(range) => maven_allows(range, version),
        }
    }

    /// Whether `version` is at or past every version the constraint names, so that only older
    /// versions may satisfy it; `false` when that is not certain.
    pub fn exceeded_by(&self, version: &str) -> bool {
        match self {
            Self::Any => false,
            Self::AnyOf(items) | Self::AllOf(items) => {
                !items.is_empty() && items.iter().all(|item| item.exceeded_by(version))
            }
            Self::Semantic(predicate) => {
                let Some(version) = SemanticVersion::parse(version) else {
                    return false;
                };
                let mut terms = predicate
                    .split("||")
                    .flat_map(str::split_whitespace)
                    .filter(|term| *term != "*")
                    .peekable();
                terms.peek().is_some()
                    && terms.all(|term| {
                        // Sitting on an exclusive lower bound (`>1.5` with 1.5) is too old, not too new.
                        let exclusive = term.starts_with('>') && !term.starts_with(">=");
                        SemanticVersion::parse(term.trim_start_matches(['>', '<', '=', '~', '^']))
                            .map(|named| version.compare(&named))
                            .is_some_and(|ordering| {
                                if exclusive {
                                    ordering.is_gt()
                                } else {
                                    ordering.is_ge()
                                }
                            })
                    })
            }
            Self::Maven(range) => {
                let Some(version) = MavenVersion::parse(version) else {
                    return false;
                };
                // Each named bound with whether reaching it still leaves the version below the range:
                // only an exclusive lower bound does.
                let named = maven_restrictions(range.trim())
                    .unwrap_or_default()
                    .into_iter()
                    .flat_map(|restriction| {
                        [
                            restriction
                                .lower
                                .map(|(bound, inclusive)| (bound, !inclusive)),
                            restriction.upper.map(|(bound, _)| (bound, false)),
                        ]
                    })
                    .flatten()
                    .collect::<Vec<_>>();
                !named.is_empty()
                    && named.iter().all(|(named, strictly)| {
                        MavenVersion::parse(named)
                            .and_then(|named| version.compare(&named))
                            .is_some_and(|ordering| {
                                if *strictly {
                                    ordering.is_gt()
                                } else {
                                    ordering.is_ge()
                                }
                            })
                    })
            }
        }
    }

    /// The constraint for players: `≥0.16.0`, `=0.8.4 или =0.8.6`, `≥21.1.218`; empty when any
    /// version will do.
    pub fn describe(&self) -> String {
        match self {
            Self::Any => String::new(),
            Self::Semantic(predicate) if predicate.split_whitespace().all(|term| term == "*") => {
                String::new()
            }
            Self::Semantic(predicate) => predicate.trim().replace(">=", "≥").replace("<=", "≤"),
            Self::Maven(range) => describe_maven(range),
            Self::AnyOf(items) => join(items, " или "),
            Self::AllOf(items) => join(items, " "),
        }
    }
}

fn join(items: &[Constraint], separator: &str) -> String {
    items
        .iter()
        .map(Constraint::describe)
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(separator)
}

/// Three-valued "or": an unknown answer only matters when nothing else holds.
fn either(left: Option<bool>, right: Option<bool>) -> Option<bool> {
    match (left, right) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (Some(false), Some(false)) => Some(false),
        _ => None,
    }
}

/// Three-valued "and": one certain failure decides.
fn both(left: Option<bool>, right: Option<bool>) -> Option<bool> {
    match (left, right) {
        (Some(false), _) | (_, Some(false)) => Some(false),
        (Some(true), Some(true)) => Some(true),
        _ => None,
    }
}

fn semantic_allows(predicate: &str, version: Option<&str>) -> Option<bool> {
    // `||` is not Fabric syntax, but some JARs write npm-style alternatives.
    let alternatives = predicate
        .split("||")
        .map(|alternative| {
            alternative
                .split_whitespace()
                .filter(|term| *term != "*")
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    if alternatives.iter().any(Vec::is_empty) {
        return Some(true);
    }
    let version = SemanticVersion::parse(version?)?;
    alternatives
        .iter()
        .map(|terms| {
            terms
                .iter()
                .map(|term| term_allows(term, &version))
                .fold(Some(true), both)
        })
        .fold(Some(false), either)
}

/// One Fabric predicate term; operators and their meaning follow Fabric Loader.
fn term_allows(term: &str, version: &SemanticVersion) -> Option<bool> {
    let (operator, reference) = [">=", "<=", ">", "<", "=", "~", "^"]
        .into_iter()
        .find_map(|operator| term.strip_prefix(operator).map(|rest| (operator, rest)))
        .unwrap_or(("=", term));
    let parts = reference.split('.').collect::<Vec<_>>();
    let (operator, reference) = if parts.iter().any(|part| is_wildcard(part)) {
        // Fabric only accepts wildcards without an operator or with `=`.
        if operator != "=" {
            return None;
        }
        wildcard_range(&parts)?
    } else {
        (operator, SemanticVersion::parse(reference)?)
    };
    let ordering = version.compare(&reference);
    let same_major = version.component(0) == reference.component(0);
    Some(match operator {
        ">=" => ordering.is_ge(),
        "<=" => ordering.is_le(),
        ">" => ordering.is_gt(),
        "<" => ordering.is_lt(),
        "=" => ordering.is_eq(),
        // Fabric keeps major and minor for `~`; with only a major given, the major is enough.
        "~" => {
            ordering.is_ge()
                && same_major
                && (reference.components.len() < 2
                    || version.component(1) == reference.component(1))
        }
        _ => ordering.is_ge() && same_major,
    })
}

fn is_wildcard(part: &str) -> bool {
    matches!(part, "x" | "X" | "*")
}

/// `1.20.x` means `~1.20-` and `1.x` means `^1-` in Fabric, prereleases included; `None` for
/// wildcards Fabric rejects, such as `1.x.2`.
fn wildcard_range(parts: &[&str]) -> Option<(&'static str, SemanticVersion)> {
    let number = |part: &str| {
        if part.bytes().all(|byte| byte.is_ascii_digit()) {
            part.parse::<u64>().ok()
        } else {
            None
        }
    };
    let (operator, components) = match parts {
        [major, minor, last] if is_wildcard(last) => ("~", vec![number(major)?, number(minor)?]),
        [major, last] if is_wildcard(last) => ("^", vec![number(major)?]),
        _ => return None,
    };
    Some((
        operator,
        SemanticVersion {
            components,
            prerelease: Some(String::new()),
        },
    ))
}

/// Fabric's semantic version: dot-separated numbers, an optional `-prerelease`, and an ignored
/// `+build`. Missing components count as zero.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SemanticVersion {
    components: Vec<u64>,
    prerelease: Option<String>,
}

impl SemanticVersion {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.split_once('+').map_or(text, |(core, _)| core);
        let (numbers, prerelease) = match text.split_once('-') {
            Some((numbers, prerelease)) => (numbers, Some(prerelease)),
            None => (text, None),
        };
        // An empty prerelease, as in `>=1.21-`, is Fabric's way to include snapshots.
        if prerelease.is_some_and(|prerelease| {
            !prerelease.is_empty()
                && !prerelease.split('.').all(|part| {
                    !part.is_empty()
                        && part
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                })
        }) {
            return None;
        }
        let components = numbers
            .split('.')
            .map(|part| {
                if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
                    part.parse::<u64>().ok()
                } else {
                    None
                }
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            components,
            prerelease: prerelease.map(str::to_owned),
        })
    }

    fn component(&self, index: usize) -> u64 {
        self.components.get(index).copied().unwrap_or(0)
    }

    fn compare(&self, other: &Self) -> Ordering {
        let length = self.components.len().max(other.components.len());
        (0..length)
            .map(|index| self.component(index).cmp(&other.component(index)))
            .find(|ordering| ordering.is_ne())
            .unwrap_or_else(|| match (&self.prerelease, &other.prerelease) {
                (None, None) => Ordering::Equal,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some(left), Some(right)) => compare_prerelease(left, right),
            })
    }
}

/// Semver precedence of prerelease identifiers: numbers below words, a longer list wins a tie.
fn compare_prerelease(left: &str, right: &str) -> Ordering {
    let mut left = left.split('.').filter(|part| !part.is_empty());
    let mut right = right.split('.').filter(|part| !part.is_empty());
    loop {
        let ordering = match (left.next(), right.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left), Some(right)) => match (numeric(left), numeric(right)) {
                (Some(left), Some(right)) => left.cmp(&right),
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (None, None) => left.cmp(right),
            },
        };
        if ordering.is_ne() {
            return ordering;
        }
    }
}

fn numeric(part: &str) -> Option<u64> {
    if part.bytes().all(|byte| byte.is_ascii_digit()) {
        part.parse().ok()
    } else {
        None
    }
}

fn maven_allows(range: &str, version: Option<&str>) -> Option<bool> {
    let range = range.trim();
    // Without brackets Maven reads a "soft requirement" that any version satisfies.
    if range.is_empty() || range == "*" || !range.starts_with(['[', '(']) {
        return Some(true);
    }
    if range.contains("${") {
        return None;
    }
    let version = MavenVersion::parse(version?)?;
    maven_restrictions(range)?
        .iter()
        .map(|restriction| restriction.allows(&version))
        .fold(Some(false), either)
}

/// One bracketed part of a Maven range; each bound is a version and whether it is included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Restriction<'a> {
    lower: Option<(&'a str, bool)>,
    upper: Option<(&'a str, bool)>,
}

impl Restriction<'_> {
    fn allows(&self, version: &MavenVersion) -> Option<bool> {
        let check = |bound: Option<(&str, bool)>, wanted: Ordering| match bound {
            None => Some(true),
            Some((bound, inclusive)) => {
                let ordering = version.compare(&MavenVersion::parse(bound)?)?;
                Some(ordering == wanted || (inclusive && ordering.is_eq()))
            }
        };
        both(
            check(self.lower, Ordering::Greater),
            check(self.upper, Ordering::Less),
        )
    }
}

/// `[1.0,2.0),[3.0,)` as its restrictions; `None` for anything Maven would not accept.
fn maven_restrictions(range: &str) -> Option<Vec<Restriction<'_>>> {
    let mut restrictions = Vec::new();
    let mut rest = range.trim();
    while !rest.is_empty() {
        let lower_inclusive = match rest.as_bytes()[0] {
            b'[' => true,
            b'(' => false,
            _ => return None,
        };
        let close = rest.find([']', ')'])?;
        let upper_inclusive = rest.as_bytes()[close] == b']';
        let body = rest[1..close].trim();
        restrictions.push(match body.split_once(',') {
            None if lower_inclusive && upper_inclusive && !body.is_empty() => Restriction {
                lower: Some((body, true)),
                upper: Some((body, true)),
            },
            Some((lower, upper)) if !upper.contains(',') => {
                let (lower, upper) = (lower.trim(), upper.trim());
                Restriction {
                    lower: (!lower.is_empty()).then_some((lower, lower_inclusive)),
                    upper: (!upper.is_empty()).then_some((upper, upper_inclusive)),
                }
            }
            _ => return None,
        });
        rest = rest[close + 1..].trim_start();
        if let Some(next) = rest.strip_prefix(',') {
            rest = next.trim_start();
            if rest.is_empty() {
                return None;
            }
        } else if !rest.is_empty() {
            return None;
        }
    }
    (!restrictions.is_empty()).then_some(restrictions)
}

fn describe_maven(range: &str) -> String {
    let range = range.trim();
    let Some(restrictions) = maven_restrictions(range).filter(|_| range.starts_with(['[', '(']))
    else {
        return range.to_owned();
    };
    // `[0,)` is how Forge mods say "any version".
    if restrictions.iter().any(|restriction| {
        restriction.upper.is_none()
            && restriction.lower.is_none_or(|(lower, inclusive)| {
                inclusive && lower.trim_matches(['0', '.']).is_empty()
            })
    }) {
        return String::new();
    }
    restrictions
        .iter()
        .map(|restriction| match (restriction.lower, restriction.upper) {
            (Some((lower, true)), Some((upper, true))) if lower == upper => format!("={lower}"),
            (lower, upper) => {
                let lower = lower.map(|(version, inclusive)| {
                    format!("{}{version}", if inclusive { "≥" } else { ">" })
                });
                let upper = upper.map(|(version, inclusive)| {
                    format!("{}{version}", if inclusive { "≤" } else { "<" })
                });
                lower.into_iter().chain(upper).collect::<Vec<_>>().join(" ")
            }
        })
        .collect::<Vec<_>>()
        .join(" или ")
}

/// The numeric part of a Maven version and whether a qualifier such as `-beta` follows it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct MavenVersion {
    numbers: Vec<u64>,
    qualified: bool,
}

impl MavenVersion {
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let end = text
            .find(|character: char| !(character.is_ascii_digit() || character == '.'))
            .unwrap_or(text.len());
        let numbers = text[..end]
            .split('.')
            .filter(|part| !part.is_empty())
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()?;
        (!numbers.is_empty()).then_some(Self {
            numbers,
            qualified: end < text.len(),
        })
    }

    /// Maven orders qualifiers in ways that are easy to get wrong, so equal numbers with a
    /// qualifier on either side are left undecided.
    fn compare(&self, other: &Self) -> Option<Ordering> {
        let length = self.numbers.len().max(other.numbers.len());
        let number = |numbers: &[u64], index: usize| numbers.get(index).copied().unwrap_or(0);
        match (0..length)
            .map(|index| number(&self.numbers, index).cmp(&number(&other.numbers, index)))
            .find(|ordering| ordering.is_ne())
        {
            Some(ordering) => Some(ordering),
            None if !self.qualified && !other.qualified => Some(Ordering::Equal),
            None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn semantic(predicate: &str, version: &str) -> Option<bool> {
        Constraint::Semantic(predicate.into()).allows(Some(version))
    }

    fn maven(range: &str, version: &str) -> Option<bool> {
        Constraint::Maven(range.into()).allows(Some(version))
    }

    #[test]
    fn fabric_predicates_follow_the_loader() {
        // Taken from real fabric.mod.json files.
        assert_eq!(semantic(">=0.16.0", "0.16.14"), Some(true));
        assert_eq!(semantic(">=0.16.0", "0.15.11"), Some(false));
        assert_eq!(semantic(">=0.20.1", "0.19.3"), Some(false));
        assert_eq!(semantic(">=1.21 <=1.21.1", "1.21.1"), Some(true));
        assert_eq!(semantic(">=1.21 <=1.21.1", "1.21.4"), Some(false));
        assert_eq!(semantic(">=1.21-", "1.21.1"), Some(true));
        assert_eq!(semantic(">=1.21-", "1.20.6"), Some(false));
        assert_eq!(semantic("1.20.1", "1.20.1"), Some(true));
        assert_eq!(semantic("1.20", "1.20.1"), Some(false));
        // Build metadata never takes part in comparisons.
        assert_eq!(semantic("0.8.13+mc1.21.1", "0.8.13+mc1.21.1"), Some(true));
        assert_eq!(semantic("=0.8.12", "0.8.12+mc1.21.11"), Some(true));
        assert_eq!(semantic("<0.140.0", "0.139.2+1.21.11"), Some(true));
        assert_eq!(semantic("<1.6.0-beta.2", "1.6.0-beta.1"), Some(true));
        assert_eq!(semantic("<1.6.0-beta.2", "1.6.0"), Some(false));
        assert_eq!(semantic("~1.20.1", "1.20.4"), Some(true));
        assert_eq!(semantic("~1.20.1", "1.21"), Some(false));
        assert_eq!(semantic("^0.4.1", "0.9.0"), Some(true));
        assert_eq!(semantic("^1.2", "2.0.0"), Some(false));
        assert_eq!(semantic("1.20.x", "1.20.6"), Some(true));
        assert_eq!(semantic("1.20.x", "1.21"), Some(false));
        assert_eq!(semantic("1.x", "1.21.1"), Some(true));
        assert_eq!(semantic("*", "anything"), Some(true));
        assert_eq!(semantic("", "1.0"), Some(true));
        assert_eq!(semantic(">1.0 || <0.5", "0.4"), Some(true));
    }

    #[test]
    fn unclear_versions_are_not_judged() {
        // Not semantic versions: Fabric compares them as text, which this check leaves alone.
        assert_eq!(semantic(">=0.16.0", "${version}"), None);
        assert_eq!(semantic(">=mc1.21", "0.5.0"), None);
        assert_eq!(semantic(">=1.20.x", "1.20.1"), None);
        assert_eq!(semantic("1.x.2", "1.0.2"), None);
        assert_eq!(Constraint::Semantic(">=1".into()).allows(None), None);
        assert_eq!(Constraint::Any.allows(None), Some(true));
        assert_eq!(maven("[1.0-beta,)", "1.0"), None);
        assert_eq!(maven("[1.0,", "1.0"), None);
        assert_eq!(maven("[${global.neoForgeVersion},)", "21.1.1"), None);
    }

    #[test]
    fn prerelease_ordering_matches_semver() {
        let order = [
            "1.0.0-",
            "1.0.0-alpha",
            "1.0.0-alpha.1",
            "1.0.0-alpha.beta",
            "1.0.0-beta",
            "1.0.0-beta.2",
            "1.0.0-beta.11",
            "1.0.0-rc.1",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            let left = SemanticVersion::parse(pair[0]).unwrap();
            let right = SemanticVersion::parse(pair[1]).unwrap();
            assert_eq!(left.compare(&right), Ordering::Less, "{pair:?}");
        }
    }

    #[test]
    fn alternatives_and_groups_combine_three_valued() {
        let voxy = Constraint::AnyOf(
            ["=0.8.4", "=0.8.6", "=0.8.12"]
                .map(|item| Constraint::Semantic(item.into()))
                .to_vec(),
        );
        assert_eq!(voxy.allows(Some("0.8.12")), Some(true));
        assert_eq!(voxy.allows(Some("0.8.14")), Some(false));
        assert_eq!(voxy.describe(), "=0.8.4 или =0.8.6 или =0.8.12");
        let quilt = Constraint::AllOf(vec![
            Constraint::Semantic(">=1.20-".into()),
            Constraint::Semantic("<1.20.2-".into()),
        ]);
        assert_eq!(quilt.allows(Some("1.20.1")), Some(true));
        assert_eq!(quilt.allows(Some("1.20.2")), Some(false));
        let unclear = Constraint::AnyOf(vec![
            Constraint::Semantic("=1.0".into()),
            Constraint::Semantic(">=v2".into()),
        ]);
        assert_eq!(unclear.allows(Some("1.1")), None);
    }

    #[test]
    fn maven_ranges_follow_forge() {
        assert_eq!(maven("[21.1.218,)", "21.1.200"), Some(false));
        assert_eq!(maven("[21.1.218,)", "21.1.218"), Some(true));
        assert_eq!(maven("[47,)", "47.3.0"), Some(true));
        assert_eq!(maven("[47,)", "46.0.14"), Some(false));
        assert_eq!(maven("[1.21.1,1.22)", "1.21.1"), Some(true));
        assert_eq!(maven("[1.21.1,1.22)", "1.22"), Some(false));
        assert_eq!(maven("[1.20.1]", "1.20.1"), Some(true));
        assert_eq!(maven("[1.20.1]", "1.20.2"), Some(false));
        assert_eq!(maven("(,6.0.9]", "6.0.9"), Some(true));
        assert_eq!(maven("(,6.0.9]", "6.0.10"), Some(false));
        assert_eq!(maven("(1.0,2.0)", "1.0"), Some(false));
        assert_eq!(maven("[1.0,1.2),[1.3,)", "1.2.5"), Some(false));
        assert_eq!(maven("[1.0,1.2),[1.3,)", "1.4"), Some(true));
        // Numbers that differ decide even when a qualifier follows.
        assert_eq!(maven("[21.0.0-beta,)", "21.1.218"), Some(true));
        assert_eq!(maven("[0,)", "0.6.13+mc1.21.1"), Some(true));
        // A bare version is a soft requirement that any version meets.
        assert_eq!(maven("47.1.3", "40.0.0"), Some(true));
        assert_eq!(maven("*", "1"), Some(true));
    }

    #[test]
    fn exceeded_only_past_every_named_version() {
        let voxy = Constraint::AnyOf(
            ["=0.8.4", "=0.8.11", "=0.8.12"]
                .map(|item| Constraint::Semantic(item.into()))
                .to_vec(),
        );
        assert!(voxy.exceeded_by("0.8.14+mc1.21.11"));
        assert!(!voxy.exceeded_by("0.8.10"));
        assert!(Constraint::Semantic(">=0.16.0 <0.17".into()).exceeded_by("0.17.1"));
        assert!(!Constraint::Semantic(">=0.8.14".into()).exceeded_by("0.8.12"));
        assert!(Constraint::Maven("[6.0.6,6.0.7)".into()).exceeded_by("6.0.8"));
        assert!(!Constraint::Maven("[6.0.6,6.0.7)".into()).exceeded_by("6.0.5"));
        assert!(Constraint::Maven("(,6.0.9]".into()).exceeded_by("6.0.10"));
        // On an exclusive lower bound the dependency is too old.
        assert!(!Constraint::Semantic(">0.8.14".into()).exceeded_by("0.8.14"));
        assert!(Constraint::Semantic(">0.8.14".into()).exceeded_by("0.8.15"));
        assert!(!Constraint::Maven("(1.0,)".into()).exceeded_by("1.0"));
        assert!(Constraint::Maven("(1.0,2.0)".into()).exceeded_by("2.0"));
        // Anything unclear or open-ended is never taken for too new.
        assert!(!Constraint::Semantic("1.20.x".into()).exceeded_by("1.21"));
        assert!(!Constraint::Semantic("*".into()).exceeded_by("1.0"));
        assert!(!Constraint::Maven("(,)".into()).exceeded_by("1.0"));
        assert!(!Constraint::Maven("[1.0-beta]".into()).exceeded_by("1.0"));
        assert!(!Constraint::Any.exceeded_by("1.0"));
    }

    #[test]
    fn maven_ranges_read_naturally() {
        let describe = |range: &str| Constraint::Maven(range.into()).describe();
        assert_eq!(describe("[21.1.218,)"), "≥21.1.218");
        assert_eq!(describe("[1.21.1,1.22)"), "≥1.21.1 <1.22");
        assert_eq!(describe("[1.20.1]"), "=1.20.1");
        assert_eq!(describe("(,6.0.9]"), "≤6.0.9");
        assert_eq!(describe("[1,2),[3,)"), "≥1 <2 или ≥3");
        assert_eq!(describe("[0,)"), "");
        assert_eq!(describe("(,)"), "");
        assert_eq!(describe("47.1.3"), "47.1.3");
        assert_eq!(
            Constraint::Semantic(">=0.16.0 <=0.17".into()).describe(),
            "≥0.16.0 ≤0.17"
        );
    }
}
