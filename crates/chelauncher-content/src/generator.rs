use std::{cmp::Reverse, collections::HashSet, sync::Arc};

use chelauncher_core::ContentProvider;
use chelauncher_domain::{
    DomainError, Result,
    content::{ContentFile, ContentKind, ContentProject, ContentSearchQuery, ReleaseChannel},
    instance::LoaderType,
};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::openrouter::{ChatMessage, OpenRouterClient};

const MODEL_ATTEMPTS: usize = 3;
const MAX_PROMPT_CHARS: usize = 2_000;
/// The player names the size in the wish; this only stops a runaway answer from queuing endless lookups.
const MAX_MODS: u8 = 100;
const PARALLEL_LOOKUPS: usize = 4;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModpackRequest {
    pub prompt: String,
    pub minecraft_version: String,
    /// `None` lets the launcher pick a free model.
    pub model_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedModpack {
    pub name: String,
    pub description: String,
    pub minecraft_version: String,
    pub model_id: String,
    pub mods: Vec<GeneratedMod>,
    pub unresolved: Vec<UnresolvedMod>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedMod {
    pub suggestion: String,
    pub reason: String,
    pub project: ContentProject,
    pub file: ContentFile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedMod {
    pub name: String,
    pub problem: String,
}

/// Turns a player's wish into a list of `CurseForge` Fabric mods for one Minecraft version.
#[derive(Debug, Clone)]
pub struct ModpackGenerator {
    ai: Arc<OpenRouterClient>,
}

impl ModpackGenerator {
    pub fn new(ai: Arc<OpenRouterClient>) -> Self {
        Self { ai }
    }

    pub async fn generate(
        &self,
        catalog: &dyn ContentProvider,
        request: ModpackRequest,
        cancellation: CancellationToken,
    ) -> Result<GeneratedModpack> {
        let request = validate(request)?;
        let (model_id, draft) = self.draft(&request, &cancellation).await?;
        // Built eagerly: a borrowing closure inside the stream breaks the Send bound of the command.
        let pending: Vec<_> = draft
            .mods
            .iter()
            .map(|suggestion| {
                resolve(
                    catalog,
                    suggestion,
                    &request.minecraft_version,
                    &cancellation,
                )
            })
            .collect();
        let lookups: Vec<_> = stream::iter(pending)
            .buffered(PARALLEL_LOOKUPS)
            .collect()
            .await;
        if cancellation.is_cancelled() {
            return Err(cancelled());
        }
        let mut mods = Vec::new();
        let mut unresolved = Vec::new();
        let mut seen = HashSet::new();
        let mut service_error = None;
        for (suggestion, lookup) in draft.mods.iter().zip(lookups) {
            match lookup {
                Ok(Ok(found)) => {
                    if seen.insert(found.project.project_id.clone()) {
                        mods.push(found);
                    }
                }
                Ok(Err(problem)) => unresolved.push(UnresolvedMod {
                    name: suggestion.name.clone(),
                    problem,
                }),
                Err(error) => {
                    unresolved.push(UnresolvedMod {
                        name: suggestion.name.clone(),
                        problem: "CurseForge не ответил".into(),
                    });
                    service_error.get_or_insert(error);
                }
            }
        }
        // A catalog outage is not the model's fault; report it instead of an empty pack.
        if mods.is_empty()
            && let Some(error) = service_error
        {
            return Err(error);
        }
        Ok(GeneratedModpack {
            name: draft.name,
            description: draft.description,
            minecraft_version: request.minecraft_version,
            model_id,
            mods,
            unresolved,
        })
    }

    /// Asks the chosen model, then other free models when it is busy or answers badly.
    async fn draft(
        &self,
        request: &ModpackRequest,
        cancellation: &CancellationToken,
    ) -> Result<(String, Draft)> {
        let available = match self.ai.free_models(cancellation).await {
            Ok(models) => models,
            Err(_) if request.model_id.is_some() => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut candidates: Vec<String> = request.model_id.iter().cloned().collect();
        for model in available {
            if candidates.len() >= MODEL_ATTEMPTS {
                break;
            }
            if !candidates.contains(&model.id) {
                candidates.push(model.id);
            }
        }
        if candidates.is_empty() {
            return Err(DomainError::ExternalServiceUnavailable(
                "OpenRouter сейчас не предлагает бесплатных моделей.".into(),
            ));
        }
        let messages = [
            ChatMessage::system(system_prompt(request)),
            ChatMessage::user(request.prompt.clone()),
        ];
        let mut last_error = None;
        for model in candidates {
            let answer = self
                .ai
                .complete(&model, &messages, cancellation)
                .await
                .and_then(|answer| Ok((answer.model, parse_draft(&answer.text, MAX_MODS)?)));
            match answer {
                Ok(drafted) => return Ok(drafted),
                Err(error) if cancellation.is_cancelled() => return Err(error),
                Err(error @ DomainError::AuthenticationRequired(_)) => return Err(error),
                Err(error) => {
                    tracing::warn!(%model, %error, "free model could not draft a modpack");
                    last_error = Some(error);
                }
            }
        }
        Err(last_error.unwrap_or_else(cancelled))
    }
}

fn validate(mut request: ModpackRequest) -> Result<ModpackRequest> {
    request.prompt = request.prompt.trim().to_owned();
    if request.prompt.is_empty() || request.prompt.chars().count() > MAX_PROMPT_CHARS {
        return Err(DomainError::InvalidInput {
            field: "prompt",
            reason: format!("опишите сборку (до {MAX_PROMPT_CHARS} символов)"),
        });
    }
    request.minecraft_version = request.minecraft_version.trim().to_owned();
    if request.minecraft_version.is_empty() {
        return Err(DomainError::InvalidInput {
            field: "minecraftVersion",
            reason: "выберите версию Minecraft".into(),
        });
    }
    request.model_id = request
        .model_id
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty());
    Ok(request)
}

fn system_prompt(request: &ModpackRequest) -> String {
    format!(
        "You are an expert Minecraft modpack curator. The player uses the Fabric loader on Minecraft {version}. \
Build a coherent modpack from the player's wish. Take the number of mods from the wish; if it names none, pick about 20. Never list more than {max} mods.\n\
Rules:\n\
- Only mods that are published on CurseForge and have Fabric builds for Minecraft {version}. If unsure, pick a well-known alternative.\n\
- Use the exact CurseForge project name for every mod.\n\
- Do not list libraries or APIs (Fabric API, Cloth Config, Architectury, GeckoLib and similar): required dependencies are installed automatically.\n\
- No resource packs, shader packs, data packs or modpacks. No Forge-only mods and no OptiFine.\n\
- Avoid mods that conflict or duplicate each other (for example two minimaps or two inventory sorters).\n\
- Unless the player says otherwise, include a few performance mods such as Sodium, Lithium and FerriteCore.\n\
- Write \"name\", \"description\" and every \"reason\" in the language of the player's message; keep reasons to one short sentence.\n\
Answer with JSON only, without markdown or comments, exactly in this shape:\n\
{{\"name\": \"modpack title\", \"description\": \"two sentences about the pack\", \"mods\": [{{\"name\": \"CurseForge project name\", \"reason\": \"why it fits\"}}]}}",
        version = request.minecraft_version,
        max = MAX_MODS,
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Draft {
    name: String,
    description: String,
    mods: Vec<Suggestion>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Suggestion {
    name: String,
    reason: String,
}

#[derive(Debug, Deserialize)]
struct RawDraft {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    mods: Vec<RawSuggestion>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawSuggestion {
    Named(String),
    Detailed {
        name: String,
        #[serde(default)]
        reason: String,
    },
}

/// Free models wrap JSON in prose, code fences or reasoning; take the outermost object.
fn parse_draft(text: &str, limit: u8) -> Result<Draft> {
    let text = text
        .rfind("</think>")
        .map_or(text, |end| &text[end + "</think>".len()..]);
    let invalid = |reason: &str| DomainError::IntegrityFailure {
        artifact: "ответ ИИ".into(),
        reason: reason.into(),
    };
    let raw = match (text.find('{'), text.rfind('}')) {
        (Some(start), Some(end)) if start < end => {
            serde_json::from_str::<RawDraft>(&text[start..=end])
                .map_err(|_| invalid("модель вернула не JSON"))?
        }
        _ => match (text.find('['), text.rfind(']')) {
            (Some(start), Some(end)) if start < end => RawDraft {
                name: String::new(),
                description: String::new(),
                mods: serde_json::from_str(&text[start..=end])
                    .map_err(|_| invalid("модель вернула не JSON"))?,
            },
            _ => return Err(invalid("в ответе нет списка модов")),
        },
    };
    let mut seen = HashSet::new();
    let mods: Vec<_> = raw
        .mods
        .into_iter()
        .map(|suggestion| match suggestion {
            RawSuggestion::Named(name) => (name, String::new()),
            RawSuggestion::Detailed { name, reason } => (name, reason),
        })
        .map(|(name, reason)| Suggestion {
            name: clip(&name, 100),
            reason: clip(&reason, 300),
        })
        .filter(|suggestion| {
            !suggestion.name.is_empty() && seen.insert(suggestion.name.to_lowercase())
        })
        .take(usize::from(limit))
        .collect();
    if mods.is_empty() {
        return Err(invalid("модель не предложила ни одного мода"));
    }
    Ok(Draft {
        name: Some(clip(&raw.name, 60))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Сборка от ИИ".into()),
        description: clip(&raw.description, 400),
        mods,
    })
}

fn clip(value: &str, limit: usize) -> String {
    value
        .trim()
        .chars()
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `Ok(Err(problem))` is a mod we could not use; `Err` is a catalog failure.
async fn resolve(
    catalog: &dyn ContentProvider,
    suggestion: &Suggestion,
    minecraft_version: &str,
    cancellation: &CancellationToken,
) -> Result<std::result::Result<GeneratedMod, String>> {
    let page = catalog
        .search(
            &ContentSearchQuery {
                kind: ContentKind::Mod,
                text: suggestion.name.clone(),
                minecraft_version: Some(minecraft_version.to_owned()),
                loader: Some(LoaderType::Fabric),
                category: None,
                page: 0,
                page_size: 8,
            },
            cancellation.clone(),
        )
        .await?;
    let Some(project) = pick_project(&page.items, &suggestion.name) else {
        return Ok(Err(format!(
            "не найден на CurseForge для Fabric {minecraft_version}"
        )));
    };
    if project.distribution_allowed == Some(false) {
        return Ok(Err("автор запретил загрузку через лаунчеры".into()));
    }
    let files = catalog
        .files(
            &project.project_id,
            Some(minecraft_version),
            Some(LoaderType::Fabric),
            cancellation.clone(),
        )
        .await?;
    let Some(file) = best_file(files, minecraft_version) else {
        return Ok(Err(format!("нет версии для Fabric {minecraft_version}")));
    };
    Ok(Ok(GeneratedMod {
        suggestion: suggestion.name.clone(),
        reason: suggestion.reason.clone(),
        project: project.clone(),
        file,
    }))
}

fn words(value: &str) -> Vec<String> {
    value
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `CurseForge` search is fuzzy; accept only a result whose name really matches the suggestion.
fn pick_project<'a>(items: &'a [ContentProject], wanted: &str) -> Option<&'a ContentProject> {
    let wanted_words = words(wanted);
    let wanted_compact = wanted_words.concat();
    if wanted_compact.is_empty() {
        return None;
    }
    let compact = |project: &ContentProject| words(&project.name).concat();
    items
        .iter()
        .find(|project| compact(project) == wanted_compact)
        // "Create" must not become "Create: Steam 'n' Rails" when the base mod is also listed.
        .or_else(|| {
            items
                .iter()
                .filter(|project| {
                    let name = compact(project);
                    name.len() >= 4
                        && (name.starts_with(&wanted_compact) || wanted_compact.starts_with(&name))
                })
                .min_by_key(|project| compact(project).len())
        })
        .or_else(|| {
            items.iter().find(|project| {
                let name_words: HashSet<_> = words(&project.name).into_iter().collect();
                let shared = wanted_words
                    .iter()
                    .filter(|word| name_words.contains(*word))
                    .count();
                shared * 3 >= wanted_words.len() * 2
            })
        })
}

fn best_file(files: Vec<ContentFile>, minecraft_version: &str) -> Option<ContentFile> {
    files
        .into_iter()
        .filter(|file| {
            file.minecraft_versions
                .iter()
                .any(|version| version == minecraft_version)
                && (file.loaders.is_empty() || file.loaders.contains(&LoaderType::Fabric))
        })
        .min_by_key(|file| {
            let channel = match file.channel {
                ReleaseChannel::Release => 0,
                ReleaseChannel::Beta => 1,
                ReleaseChannel::Alpha => 2,
            };
            (channel, Reverse(file.file_id.parse::<u64>().unwrap_or(0)))
        })
}

fn cancelled() -> DomainError {
    DomainError::Conflict("Генерация отменена.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str, name: &str) -> ContentProject {
        ContentProject {
            provider: "curseforge".into(),
            project_id: id.into(),
            kind: ContentKind::Mod,
            name: name.into(),
            summary: String::new(),
            icon_url: None,
            project_url: None,
            download_count: 0,
            distribution_allowed: Some(true),
        }
    }

    fn file(id: &str, channel: ReleaseChannel, versions: &[&str]) -> ContentFile {
        ContentFile {
            provider: "curseforge".into(),
            project_id: "1".into(),
            file_id: id.into(),
            display_name: id.into(),
            filename: format!("{id}.jar"),
            channel,
            minecraft_versions: versions.iter().map(|value| (*value).to_owned()).collect(),
            loaders: vec![LoaderType::Fabric],
            dependencies: Vec::new(),
            length: 1,
            download_url: None,
            sha1: None,
        }
    }

    #[test]
    fn parses_fenced_json_after_reasoning() {
        let answer = "<think>{not this}</think>Вот сборка:\n```json\n{\"name\": \"Магия\", \"description\": \"Про магию.\", \"mods\": [{\"name\": \"Botania\", \"reason\": \"Магия цветов\"}, \"Sodium\", {\"name\": \"botania\"}]}\n```";
        let draft = parse_draft(answer, 20).unwrap();
        assert_eq!(draft.name, "Магия");
        assert_eq!(
            draft
                .mods
                .iter()
                .map(|item| item.name.as_str())
                .collect::<Vec<_>>(),
            ["Botania", "Sodium"]
        );
        assert_eq!(draft.mods[0].reason, "Магия цветов");
    }

    #[test]
    fn accepts_bare_lists_and_rejects_prose() {
        let draft = parse_draft("[\"Lithium\", \"JourneyMap\", \"Jade\"]", 2).unwrap();
        assert_eq!(draft.mods.len(), 2);
        assert_eq!(draft.name, "Сборка от ИИ");
        assert!(parse_draft("Извините, не могу помочь.", 10).is_err());
        assert!(parse_draft("{\"mods\": []}", 10).is_err());
    }

    #[test]
    fn picks_matching_projects_only() {
        let items = [
            project("1", "Xaero's Minimap Fair-Play"),
            project("2", "Journey Map"),
            project("3", "Sodium Extra"),
            project("4", "Sodium"),
            project("5", "Create: Steam 'n' Rails"),
            project("6", "Create Fabric"),
        ];
        assert_eq!(pick_project(&items, "Create").unwrap().project_id, "6");
        assert_eq!(pick_project(&items, "JourneyMap").unwrap().project_id, "2");
        assert_eq!(pick_project(&items, "Sodium").unwrap().project_id, "4");
        assert_eq!(
            pick_project(&items, "Xaero's Minimap").unwrap().project_id,
            "1"
        );
        assert!(pick_project(&items, "Botania").is_none());
    }

    #[test]
    fn prefers_newest_release_for_exact_version() {
        let files = vec![
            file("10", ReleaseChannel::Release, &["1.20.1"]),
            file("30", ReleaseChannel::Beta, &["1.20.1"]),
            file("20", ReleaseChannel::Release, &["1.20.1"]),
            file("40", ReleaseChannel::Release, &["1.21"]),
        ];
        assert_eq!(best_file(files, "1.20.1").unwrap().file_id, "20");
    }

    /// Real services: `cargo test -p chelauncher-content live_generation -- --ignored --nocapture`
    /// with `CHELAUNCHER_OPENROUTER_API_KEY` and `CHELAUNCHER_CURSEFORGE_API_KEY` set.
    #[tokio::test]
    #[ignore = "uses OpenRouter and CurseForge quotas"]
    async fn live_generation() {
        let ai = OpenRouterClient::new(
            crate::openrouter::OpenRouterApiKey::new(
                std::env::var("CHELAUNCHER_OPENROUTER_API_KEY").unwrap(),
            )
            .unwrap(),
        )
        .unwrap();
        let catalog = crate::CurseForgeProvider::new(
            crate::CurseForgeApiKey::new(std::env::var("CHELAUNCHER_CURSEFORGE_API_KEY").unwrap())
                .unwrap(),
        )
        .unwrap();
        let pack = ModpackGenerator::new(Arc::new(ai))
            .generate(
                &catalog,
                ModpackRequest {
                    prompt: "Уютное выживание с фермерством и готовкой".into(),
                    minecraft_version: "1.20.1".into(),
                    model_id: None,
                },
                CancellationToken::new(),
            )
            .await
            .unwrap();
        println!("{} ({}): {}", pack.name, pack.model_id, pack.description);
        for item in &pack.mods {
            println!(
                "  + {} -> {} [{}]",
                item.suggestion, item.project.name, item.file.display_name
            );
        }
        for item in &pack.unresolved {
            println!("  - {}: {}", item.name, item.problem);
        }
        assert!(!pack.mods.is_empty());
    }

    #[test]
    fn request_is_normalized() {
        let request = validate(ModpackRequest {
            prompt: "  магия  ".into(),
            minecraft_version: "1.20.1".into(),
            model_id: Some(" ".into()),
        })
        .unwrap();
        assert_eq!(request.prompt, "магия");
        assert_eq!(request.model_id, None);
        assert!(
            validate(ModpackRequest {
                prompt: " ".into(),
                ..request
            })
            .is_err()
        );
    }
}
