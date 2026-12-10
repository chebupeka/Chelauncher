use std::time::{Duration, Instant};

use chelauncher_domain::{DomainError, Result};
use chelauncher_platform::{SendError, SharedClient, send_with_retry};
use reqwest::{Method, RequestBuilder, header::HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use url::Url;

const DEFAULT_API_BASE: &str = "https://openrouter.ai/api/v1/";
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const MODEL_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
/// A modpack answer with reasons needs room; embedding and moderation models fall below this.
const MIN_CONTEXT_LENGTH: u64 = 16_000;
const PRIVACY_SETTINGS_URL: &str = "https://openrouter.ai/settings/privacy";
/// Routes each request to whichever free model is available right now.
pub const FREE_ROUTER_MODEL: &str = "openrouter/free";

#[derive(Clone)]
pub struct OpenRouterApiKey(String);

impl OpenRouterApiKey {
    pub fn new(value: impl Into<String>) -> Result<Self> {
        let value = value.into().trim().to_owned();
        if value.is_empty() || HeaderValue::from_str(&value).is_err() {
            return Err(DomainError::InvalidInput {
                field: "openRouterApiKey",
                reason: "must be a non-empty single-line value".into(),
            });
        }
        Ok(Self(value))
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for OpenRouterApiKey {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("OpenRouterApiKey([REDACTED])")
    }
}

/// A free text model offered by `OpenRouter`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiModel {
    pub id: String,
    pub name: String,
    pub context_length: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completion {
    pub text: String,
    /// The model that actually answered.
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatMessage {
    pub role: &'static str,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system",
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user",
            content: content.into(),
        }
    }
}

#[derive(Debug)]
pub struct OpenRouterClient {
    client: SharedClient,
    api_base: Url,
    api_key: OpenRouterApiKey,
    models: Mutex<Option<(Instant, Vec<AiModel>)>>,
}

impl OpenRouterClient {
    pub fn new(api_key: OpenRouterApiKey) -> Result<Self> {
        Self::with_base(api_key, DEFAULT_API_BASE)
    }

    /// The launcher key embedded at build time; `None` hides the generator.
    pub fn bundled(key: Option<&str>) -> Result<Option<Self>> {
        key.map(OpenRouterApiKey::new)
            .transpose()?
            .map(Self::new)
            .transpose()
    }

    fn with_base(api_key: OpenRouterApiKey, base: &str) -> Result<Self> {
        let client = SharedClient::new(|builder| {
            builder
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(15))
                // Free models queue behind paid traffic and reasoning models think for a while.
                .timeout(Duration::from_secs(180))
                .user_agent(concat!("Chelauncher/", env!("CARGO_PKG_VERSION")))
        })?;
        Ok(Self {
            client,
            api_base: Url::parse(base).map_err(|error| DomainError::Internal(error.to_string()))?,
            api_key,
            models: Mutex::new(None),
        })
    }

    fn request(&self, method: Method, path: &str) -> Result<RequestBuilder> {
        let url = self
            .api_base
            .join(path)
            .map_err(|error| DomainError::Internal(error.to_string()))?;
        let mut key = HeaderValue::from_str(&format!("Bearer {}", self.api_key.expose()))
            .map_err(|_| DomainError::AuthenticationRequired("OpenRouter"))?;
        key.set_sensitive(true);
        Ok(self
            .client
            .current()
            .request(method, url)
            .header("Accept", "application/json")
            .header("Authorization", key)
            .header("X-Title", "Chelauncher"))
    }

    /// Free text models, best candidates for structured answers first.
    pub async fn free_models(&self, cancellation: &CancellationToken) -> Result<Vec<AiModel>> {
        let mut cache = self.models.lock().await;
        if let Some((fetched, models)) = cache.as_ref()
            && fetched.elapsed() < MODEL_CACHE_TTL
        {
            return Ok(models.clone());
        }
        let response = self
            .send(self.request(Method::GET, "models")?, cancellation)
            .await?;
        let raw: RawModels =
            serde_json::from_value(response).map_err(|error| DomainError::IntegrityFailure {
                artifact: "OpenRouter model list".into(),
                reason: error.to_string(),
            })?;
        let models = free_text_models(raw.data);
        *cache = Some((Instant::now(), models.clone()));
        Ok(models)
    }

    /// Sends one chat completion; routers such as `openrouter/free` report the model they chose.
    pub async fn complete(
        &self,
        model: &str,
        messages: &[ChatMessage],
        cancellation: &CancellationToken,
    ) -> Result<Completion> {
        let request = self
            .request(Method::POST, "chat/completions")?
            .json(&json!({
                "model": model,
                "messages": messages,
                "temperature": 0.4,
                // Reasoning tokens share this budget; long thinking used to leave no room for the answer.
                "max_tokens": 12000,
                "reasoning": { "effort": "low" },
            }));
        let response = self.send(request, cancellation).await?;
        let text = response
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .ok_or_else(|| DomainError::IntegrityFailure {
                artifact: format!("OpenRouter answer from {model}"),
                reason: match response
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                {
                    Some("length") => "model ran out of tokens before answering".into(),
                    _ => "model returned an empty answer".into(),
                },
            })?;
        Ok(Completion {
            text: text.to_owned(),
            model: response
                .get("model")
                .and_then(Value::as_str)
                .filter(|used| !used.is_empty())
                .unwrap_or(model)
                .to_owned(),
        })
    }

    async fn send(
        &self,
        request: RequestBuilder,
        cancellation: &CancellationToken,
    ) -> Result<Value> {
        let response =
            send_with_retry(request, cancellation)
                .await
                .map_err(|error| match error {
                    SendError::Cancelled => cancelled(),
                    SendError::Failed(error) => {
                        DomainError::ExternalServiceUnavailable(format!("OpenRouter: {error}"))
                    }
                })?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
        {
            return Err(oversized());
        }
        let bytes = tokio::select! {
            () = cancellation.cancelled() => return Err(cancelled()),
            bytes = response.bytes() => bytes.map_err(|error| DomainError::ExternalServiceUnavailable(format!("OpenRouter: {error}")))?,
        };
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(oversized());
        }
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        // OpenRouter can also report provider failures inside a 200 response.
        if let Some(error) = body.get("error") {
            let code = error
                .get("code")
                .and_then(Value::as_u64)
                .and_then(|code| u16::try_from(code).ok())
                .unwrap_or(status);
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            return Err(map_api_error(code, message));
        }
        if !(200..300).contains(&status) {
            return Err(map_api_error(status, "request failed"));
        }
        if body.is_null() {
            return Err(DomainError::IntegrityFailure {
                artifact: "OpenRouter response".into(),
                reason: "response is not JSON".into(),
            });
        }
        Ok(body)
    }
}

fn cancelled() -> DomainError {
    DomainError::Conflict("Генерация отменена.".into())
}

fn oversized() -> DomainError {
    DomainError::IntegrityFailure {
        artifact: "OpenRouter response".into(),
        reason: "response exceeded safety size limit".into(),
    }
}

fn map_api_error(status: u16, message: &str) -> DomainError {
    let message: String = message.chars().take(300).collect();
    match status {
        401 => DomainError::AuthenticationRequired("OpenRouter"),
        402 => DomainError::ExternalServiceUnavailable(
            "OpenRouter: на аккаунте закончились кредиты. Выберите бесплатную модель.".into(),
        ),
        404 if message.to_ascii_lowercase().contains("data policy") => {
            DomainError::ManualActionRequired(format!(
                "Разрешите бесплатные модели в настройках приватности OpenRouter: {PRIVACY_SETTINGS_URL}"
            ))
        }
        404 => DomainError::NotFound {
            entity: "OpenRouter model",
            id: message,
        },
        429 => DomainError::ExternalServiceUnavailable(
            "Лимит бесплатных запросов OpenRouter исчерпан. Попробуйте другую модель или повторите позже."
                .into(),
        ),
        _ => DomainError::ExternalServiceUnavailable(format!("OpenRouter ({status}): {message}")),
    }
}

fn free_text_models(raw: Vec<RawModel>) -> Vec<AiModel> {
    let mut models: Vec<((bool, bool), AiModel)> = raw
        .into_iter()
        .filter(|model| {
            let free = model.id.ends_with(":free")
                || model.pricing.as_ref().is_some_and(RawPricing::is_zero);
            // Music and image generators are priced at zero too but cannot write a modpack.
            let text = model.architecture.as_ref().is_none_or(|architecture| {
                architecture
                    .output_modalities
                    .iter()
                    .all(|kind| kind == "text")
            });
            let id = model.id.to_ascii_lowercase();
            let specialized = ["embed", "rerank", "safety", "guard", "moderation"]
                .iter()
                .any(|word| id.contains(word));
            free && text && !specialized && model.context_length.unwrap_or(0) >= MIN_CONTEXT_LENGTH
        })
        .map(|model| {
            let structured = model.supported_parameters.iter().any(|parameter| {
                parameter == "structured_outputs" || parameter == "response_format"
            });
            let name = if model.name.trim().is_empty() {
                model.id.clone()
            } else {
                model.name
            };
            (
                (model.id == FREE_ROUTER_MODEL, structured),
                AiModel {
                    id: model.id,
                    name,
                    context_length: model.context_length.unwrap_or(0),
                },
            )
        })
        .collect();
    models.sort_by(|(left_rank, left), (right_rank, right)| {
        right_rank
            .cmp(left_rank)
            .then(right.context_length.cmp(&left.context_length))
            .then_with(|| left.name.cmp(&right.name))
    });
    models.into_iter().map(|(_, model)| model).collect()
}

#[derive(Debug, Deserialize)]
struct RawModels {
    data: Vec<RawModel>,
}

#[derive(Debug, Deserialize)]
struct RawModel {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    context_length: Option<u64>,
    #[serde(default)]
    pricing: Option<RawPricing>,
    #[serde(default)]
    architecture: Option<RawArchitecture>,
    #[serde(default)]
    supported_parameters: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RawPricing {
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    completion: Option<String>,
}

impl RawPricing {
    fn is_zero(&self) -> bool {
        let zero = |value: &Option<String>| {
            value
                .as_deref()
                .and_then(|value| value.parse::<f64>().ok())
                .is_some_and(|value| value == 0.0)
        };
        zero(&self.prompt) && zero(&self.completion)
    }
}

#[derive(Debug, Deserialize)]
struct RawArchitecture {
    #[serde(default)]
    output_modalities: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_free_chat_models_with_structured_ones_first() {
        let raw: RawModels = serde_json::from_value(json!({ "data": [
            { "id": "paid/model", "name": "Paid", "context_length": 128_000, "pricing": { "prompt": "0.000001", "completion": "0.000002" } },
            { "id": "nvidia/nemotron-embed:free", "name": "Embed", "context_length": 32000, "pricing": { "prompt": "0", "completion": "0" } },
            { "id": "fish/tts:free", "name": "Voice", "context_length": 32000, "architecture": { "output_modalities": ["audio"] } },
            { "id": "tiny/model:free", "name": "Tiny", "context_length": 4096 },
            { "id": "big/chat:free", "name": "Big", "context_length": 1_000_000 },
            { "id": "json/chat:free", "name": "Json", "context_length": 65536, "supported_parameters": ["response_format"] },
            { "id": "openrouter/auto", "name": "Auto", "context_length": 2_000_000, "pricing": { "prompt": "-1", "completion": "-1" } },
            { "id": "google/lyria-3-pro-preview", "name": "Lyria", "context_length": 1_048_576, "pricing": { "prompt": "0", "completion": "0" }, "architecture": { "output_modalities": ["text", "audio"] } },
            { "id": "openrouter/free", "name": "Free Models Router", "context_length": 200_000, "pricing": { "prompt": "0", "completion": "0" } }
        ]})).unwrap();
        let ids: Vec<_> = free_text_models(raw.data)
            .into_iter()
            .map(|model| model.id)
            .collect();
        assert_eq!(ids, ["openrouter/free", "json/chat:free", "big/chat:free"]);
    }

    #[test]
    fn api_key_is_redacted_and_validated() {
        let key = OpenRouterApiKey::new("sk-or-secret").unwrap();
        assert!(!format!("{key:?}").contains("secret"));
        assert!(OpenRouterApiKey::new(" ").is_err());
        assert!(OpenRouterApiKey::new("a\nb").is_err());
        assert!(OpenRouterClient::bundled(None).unwrap().is_none());
    }

    #[test]
    fn data_policy_errors_point_to_privacy_settings() {
        assert!(matches!(
            map_api_error(404, "No endpoints found matching your data policy"),
            DomainError::ManualActionRequired(message) if message.contains(PRIVACY_SETTINGS_URL)
        ));
        assert!(matches!(
            map_api_error(401, "bad key"),
            DomainError::AuthenticationRequired("OpenRouter")
        ));
    }
}
