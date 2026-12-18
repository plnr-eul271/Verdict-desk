pub mod anthropic;
pub mod embeddings;
pub mod gemini;
pub mod openai_compat;
pub mod router;
pub mod secrets;

use std::time::Duration;

use async_trait::async_trait;
use reqwest::header::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::models::AgentRole;

pub use embeddings::{
    EmbeddingModelLoader, HashEmbeddingBackend, LocalEmbeddingBackend, LocalEmbeddings,
    LocalEmbeddingsProvider, EMBEDDING_DIMENSIONS,
};
pub use router::{
    FreeModelCapability, FreePoolEntry, FreeRotatorProvider, LlmRouter, FREE_ROTATOR_COOLDOWN,
    FREE_ROTATOR_FIRST_TOKEN_TIMEOUT,
};
pub use secrets::SecretStore;

pub const USD_TO_RUB_RATE: f64 = 92.0;
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

#[async_trait]
pub trait LlmProvider: Send + Sync {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError>;
    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError>;
    async fn stream_text(
        &self,
        req: LlmRequest,
        on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<LlmResponse, LlmError>;
    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError>;
    async fn health_check(&self) -> Result<HealthStatus, LlmError>;
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::System,
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::User,
            content: content.into(),
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: ChatRole::Assistant,
            content: content.into(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LlmRequest {
    pub role: AgentRole,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub temperature: Option<f64>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub use_web_search: bool,
}

impl LlmRequest {
    pub fn new(role: AgentRole, messages: Vec<ChatMessage>) -> Self {
        Self {
            role,
            messages,
            model: None,
            temperature: None,
            max_tokens: None,
            use_web_search: false,
        }
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = Some(model.into());
        self
    }

    pub fn with_temperature(mut self, temperature: f64) -> Self {
        self.temperature = Some(temperature);
        self
    }

    pub fn with_max_tokens(mut self, max_tokens: u32) -> Self {
        self.max_tokens = Some(max_tokens);
        self
    }

    pub fn with_web_search(mut self, enabled: bool) -> Self {
        self.use_web_search = enabled;
        self
    }

    pub fn system_prompt(&self) -> Option<String> {
        let parts: Vec<&str> = self
            .messages
            .iter()
            .filter(|message| message.role == ChatRole::System)
            .map(|message| message.content.as_str())
            .filter(|content| !content.trim().is_empty())
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n\n"))
        }
    }

    pub fn conversation_messages(&self) -> Vec<&ChatMessage> {
        self.messages
            .iter()
            .filter(|message| message.role != ChatRole::System)
            .collect()
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

impl TokenUsage {
    pub fn new(prompt_tokens: u32, completion_tokens: u32) -> Self {
        Self {
            prompt_tokens,
            completion_tokens,
            total_tokens: prompt_tokens.saturating_add(completion_tokens),
        }
    }

    pub fn add(&mut self, other: TokenUsage) {
        self.prompt_tokens = self.prompt_tokens.saturating_add(other.prompt_tokens);
        self.completion_tokens = self
            .completion_tokens
            .saturating_add(other.completion_tokens);
        self.total_tokens = self.total_tokens.saturating_add(other.total_tokens);
    }

    pub fn is_empty(&self) -> bool {
        self.prompt_tokens == 0 && self.completion_tokens == 0 && self.total_tokens == 0
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    pub usd: f64,
    pub rub: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GroundingSource {
    pub title: String,
    pub uri: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LlmResponse {
    pub text: String,
    pub usage: TokenUsage,
    pub model: String,
    pub provider_id: String,
    pub estimated_cost_usd: f64,
    pub estimated_cost_rub: f64,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub grounding_sources: Vec<GroundingSource>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageAccumulator {
    pub usage: TokenUsage,
    pub estimated_cost_usd: f64,
    pub estimated_cost_rub: f64,
}

impl UsageAccumulator {
    pub fn record(&mut self, response: &LlmResponse) {
        self.usage.add(response.usage);
        self.estimated_cost_usd += response.estimated_cost_usd;
        self.estimated_cost_rub += response.estimated_cost_rub;
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HealthStatus {
    pub ok: bool,
    pub latency_ms: u64,
    pub models: Vec<String>,
    pub message: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    #[error("HTTP transport error: {0}")]
    Http(String),
    #[error("network error: {0}")]
    Network(String),
    #[error("request timed out: {0}")]
    Timeout(String),
    #[error("API error (HTTP {status}): {message}")]
    Api {
        status: u16,
        message: String,
        retry_after_secs: Option<u64>,
    },
    #[error("rate limited: {message}")]
    RateLimited {
        message: String,
        retry_after_secs: Option<u64>,
    },
    #[error("authentication error: {0}")]
    Auth(String),
    #[error("provider not configured: {0}")]
    NotConfigured(String),
    #[error("missing API key for provider '{0}'")]
    MissingApiKey(String),
    #[error("invalid JSON response: {0}")]
    InvalidJson(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("credential store error: {0}")]
    CredentialStore(String),
    #[error("failed to parse response: {0}")]
    Parse(String),
    #[error("serialization error: {0}")]
    Serialization(String),
    #[error("all free models failed: {0}")]
    RotatorExhausted(String),
    #[error("I/O error: {0}")]
    Io(String),
}

impl LlmError {
    pub fn api(status: u16, message: impl Into<String>, retry_after_secs: Option<u64>) -> Self {
        let message = message.into();
        match status {
            429 => LlmError::RateLimited {
                message,
                retry_after_secs,
            },
            401 | 403 => LlmError::Auth(message),
            _ => LlmError::Api {
                status,
                message,
                retry_after_secs,
            },
        }
    }

    pub fn should_failover(&self) -> bool {
        match self {
            LlmError::RateLimited { .. } => true,
            LlmError::Api { status, .. } => matches!(*status, 429 | 502 | 503),
            LlmError::Timeout(_) | LlmError::Network(_) | LlmError::Http(_) => true,
            LlmError::InvalidJson(_) => true,
            _ => false,
        }
    }

    pub fn is_rate_limit(&self) -> bool {
        matches!(
            self,
            LlmError::RateLimited { .. } | LlmError::Api { status: 429, .. }
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPricing {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
}

impl ModelPricing {
    pub const fn new(input_per_million_usd: f64, output_per_million_usd: f64) -> Self {
        Self {
            input_per_million_usd,
            output_per_million_usd,
        }
    }
}

pub fn pricing_for_model(provider_id: &str, model: &str) -> ModelPricing {
    let provider = provider_id.to_ascii_lowercase();
    let model_lower = model.to_ascii_lowercase();

    if provider == "free_rotator"
        || provider == "ollama"
        || provider == "lmstudio"
        || provider == "local"
        || model_lower.contains(":free")
        || model_lower.contains("local")
    {
        return ModelPricing::new(0.0, 0.0);
    }

    if model_lower.contains("gemini-2.0-flash") || model_lower.contains("gemini-1.5-flash") {
        ModelPricing::new(0.10, 0.40)
    } else if model_lower.contains("gemini-2.0-pro") || model_lower.contains("gemini-1.5-pro") {
        ModelPricing::new(1.25, 5.0)
    } else if model_lower.contains("claude-3-5-haiku") || model_lower.contains("claude-haiku") {
        ModelPricing::new(0.80, 4.0)
    } else if model_lower.contains("claude-3-5-sonnet")
        || model_lower.contains("claude-3-7-sonnet")
        || model_lower.contains("claude-sonnet")
    {
        ModelPricing::new(3.0, 15.0)
    } else if model_lower.contains("claude-opus") {
        ModelPricing::new(15.0, 75.0)
    } else if model_lower.contains("gpt-4o-mini") {
        ModelPricing::new(0.15, 0.60)
    } else if model_lower.contains("gpt-4o") {
        ModelPricing::new(2.5, 10.0)
    } else if model_lower.contains("deepseek-reasoner") || model_lower.contains("deepseek-r1") {
        ModelPricing::new(0.55, 2.19)
    } else if model_lower.contains("deepseek-chat") || model_lower.contains("deepseek-v3") {
        ModelPricing::new(0.27, 1.10)
    } else if model_lower.contains("glm") {
        ModelPricing::new(0.50, 1.50)
    } else if model_lower.contains("qwen") {
        ModelPricing::new(0.20, 0.60)
    } else if model_lower.contains("embedding") {
        ModelPricing::new(0.02, 0.0)
    } else {
        ModelPricing::new(0.50, 1.50)
    }
}

pub fn estimate_cost(provider_id: &str, model: &str, usage: TokenUsage) -> CostEstimate {
    let pricing = pricing_for_model(provider_id, model);
    let input_cost = (f64::from(usage.prompt_tokens) / 1_000_000.0) * pricing.input_per_million_usd;
    let output_cost =
        (f64::from(usage.completion_tokens) / 1_000_000.0) * pricing.output_per_million_usd;
    let usd = input_cost + output_cost;
    CostEstimate {
        usd,
        rub: usd * USD_TO_RUB_RATE,
    }
}

pub fn build_http_client(
    proxy_url: Option<&str>,
    timeout: Duration,
) -> Result<reqwest::Client, LlmError> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent("VerdictDesk/0.1");

    if let Some(raw_proxy) = proxy_url.map(str::trim).filter(|value| !value.is_empty()) {
        validate_proxy_url(raw_proxy)?;
        let proxy = reqwest::Proxy::all(raw_proxy).map_err(|error| {
            LlmError::NotConfigured(format!("invalid proxy URL '{raw_proxy}': {error}"))
        })?;
        builder = builder.proxy(proxy);
    }

    builder
        .build()
        .map_err(|error| LlmError::Http(error.to_string()))
}

pub fn validate_proxy_url(raw_proxy: &str) -> Result<(), LlmError> {
    let lower = raw_proxy.trim().to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("socks5://")
        || lower.starts_with("socks5h://")
    {
        Ok(())
    } else {
        Err(LlmError::NotConfigured(format!(
            "proxy URL must start with http://, https://, socks5://, or socks5h:// (got '{raw_proxy}')"
        )))
    }
}

pub fn join_url(base: &str, path: &str) -> String {
    format!(
        "{}/{}",
        base.trim().trim_end_matches('/'),
        path.trim().trim_start_matches('/')
    )
}

pub fn trim_base_url(raw: &str) -> String {
    raw.trim().trim_end_matches('/').to_string()
}

pub fn validate_base_url(raw: &str, provider_id: &str) -> Result<String, LlmError> {
    let trimmed = trim_base_url(raw);
    if trimmed.is_empty() {
        return Err(LlmError::NotConfigured(format!(
            "base URL is empty for provider '{provider_id}'"
        )));
    }
    let lower = trimmed.to_ascii_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        return Err(LlmError::NotConfigured(format!(
            "base URL for provider '{provider_id}' must start with http:// or https://"
        )));
    }
    Ok(trimmed)
}

pub fn map_reqwest_error(error: reqwest::Error) -> LlmError {
    if error.is_timeout() {
        LlmError::Timeout(error.to_string())
    } else if error.is_connect() {
        LlmError::Network(error.to_string())
    } else {
        LlmError::Http(error.to_string())
    }
}

pub fn parse_retry_after(headers: &HeaderMap) -> Option<u64> {
    headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|raw| raw.trim().parse::<u64>().ok())
}

pub fn api_error_from_body(status: u16, body: &str, retry_after_secs: Option<u64>) -> LlmError {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let message = parsed
        .as_ref()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|error| {
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .or_else(|| error.as_str())
                })
                .or_else(|| value.get("message").and_then(Value::as_str))
        })
        .map(str::to_string)
        .unwrap_or_else(|| body.trim().chars().take(500).collect());

    if message.trim().is_empty() {
        LlmError::api(status, format!("HTTP {status}"), retry_after_secs)
    } else {
        LlmError::api(status, message, retry_after_secs)
    }
}

pub fn estimate_tokens(text: &str) -> u32 {
    let chars = text.chars().count();
    if chars == 0 {
        0
    } else {
        ((chars + 3) / 4) as u32
    }
}

pub fn estimate_prompt_tokens(messages: &[ChatMessage]) -> u32 {
    messages
        .iter()
        .map(|message| estimate_tokens(&message.content).saturating_add(4))
        .fold(0u32, u32::saturating_add)
}

pub fn ensure_usage(usage: TokenUsage, request: &LlmRequest, completion_text: &str) -> TokenUsage {
    if usage.total_tokens > 0 || usage.prompt_tokens > 0 || usage.completion_tokens > 0 {
        if usage.total_tokens == 0 {
            return TokenUsage::new(usage.prompt_tokens, usage.completion_tokens);
        }
        return usage;
    }
    let prompt_tokens = estimate_prompt_tokens(&request.messages);
    let completion_tokens = estimate_tokens(completion_text);
    TokenUsage::new(prompt_tokens, completion_tokens)
}

pub fn build_response(
    provider_id: &str,
    model: &str,
    text: String,
    usage: TokenUsage,
    finish_reason: Option<String>,
    grounding_sources: Vec<GroundingSource>,
) -> LlmResponse {
    let cost = estimate_cost(provider_id, model, usage);
    LlmResponse {
        text,
        usage,
        model: model.to_string(),
        provider_id: provider_id.to_string(),
        estimated_cost_usd: cost.usd,
        estimated_cost_rub: cost.rub,
        finish_reason,
        grounding_sources,
    }
}

fn normalized_json_candidate(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("```") {
        let body = rest.trim_start_matches(|character: char| {
            character.is_ascii_alphabetic()
                || character == '\r'
                || character == '\n'
                || character == ' '
        });
        if let Some(end) = body.rfind("```") {
            return body[..end].trim().to_string();
        }
        return body.trim().to_string();
    }
    trimmed.to_string()
}

fn find_json_span(text: &str) -> Option<&str> {
    let bytes = text.as_bytes();
    let mut start = None;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'{' || *byte == b'[' {
            start = Some(index);
            break;
        }
    }
    let start = start?;
    let opening = bytes[start];
    let closing = if opening == b'{' { b'}' } else { b']' };
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for (index, byte) in bytes.iter().enumerate().skip(start) {
        if in_string {
            if escaped {
                escaped = false;
                continue;
            }
            if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                in_string = false;
            }
            continue;
        }

        if *byte == b'"' {
            in_string = true;
        } else if *byte == opening {
            depth += 1;
        } else if *byte == closing {
            if depth == 0 {
                return None;
            }
            depth -= 1;
            if depth == 0 {
                return text.get(start..=index);
            }
        }
    }

    None
}

pub fn extract_json_block(raw: &str) -> Result<Value, LlmError> {
    let candidate = normalized_json_candidate(raw);
    if let Ok(value) = serde_json::from_str::<Value>(&candidate) {
        return Ok(value);
    }
    if let Some(span) = find_json_span(&candidate) {
        return serde_json::from_str::<Value>(span)
            .map_err(|error| LlmError::InvalidJson(format!("{error}")));
    }
    Err(LlmError::InvalidJson(
        "response did not contain a JSON object or array".to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_json_from_markdown_fence() -> Result<(), LlmError> {
        let value = extract_json_block("```json\n{\"status\":\"APPROVE\"}\n```")?;
        assert_eq!(value.get("status").and_then(Value::as_str), Some("APPROVE"));
        Ok(())
    }

    #[test]
    fn extracts_json_embedded_in_text() -> Result<(), LlmError> {
        let value = extract_json_block("Verdict follows: {\"score\": 5, \"ok\": true} trailing")?;
        assert_eq!(value.get("score").and_then(Value::as_i64), Some(5));
        Ok(())
    }

    #[test]
    fn free_models_have_zero_cost() {
        let usage = TokenUsage::new(1_000_000, 1_000_000);
        let estimate = estimate_cost("free_rotator", "deepseek/deepseek-r1:free", usage);
        assert_eq!(estimate.usd, 0.0);
        assert_eq!(estimate.rub, 0.0);
    }

    #[test]
    fn paid_models_produce_positive_cost() {
        let usage = TokenUsage::new(1_000_000, 1_000_000);
        let estimate = estimate_cost("openai", "gpt-4o-mini", usage);
        assert!(estimate.usd > 0.0);
        assert!(estimate.rub >= estimate.usd);
    }
}
