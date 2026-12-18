use std::time::Instant;

use async_trait::async_trait;
use futures_util::StreamExt;
use reqwest::Response;
use serde_json::{json, Value};

use super::{
    api_error_from_body, build_http_client, build_response, ensure_usage, extract_json_block,
    join_url, map_reqwest_error, parse_retry_after, trim_base_url, validate_base_url, ChatRole,
    HealthStatus, LlmError, LlmProvider, LlmRequest, LlmResponse, TokenUsage,
    DEFAULT_REQUEST_TIMEOUT,
};
use crate::models::{ProviderConfig, ProviderType};

pub struct OpenAiCompatProvider {
    provider_id: String,
    base_url: String,
    api_key: Option<String>,
    default_model: String,
    embedding_model: String,
    client: reqwest::Client,
}

impl OpenAiCompatProvider {
    pub fn new(config: &ProviderConfig, api_key: Option<String>) -> Result<Self, LlmError> {
        let base_url = resolve_openai_base_url(config)?;
        let require_key = requires_api_key(config, &base_url);
        Self::build(config, api_key, base_url, require_key)
    }

    pub fn new_with_optional_key(
        config: &ProviderConfig,
        api_key: Option<String>,
        require_api_key: bool,
    ) -> Result<Self, LlmError> {
        let base_url = resolve_openai_base_url(config)?;
        Self::build(config, api_key, base_url, require_api_key)
    }

    fn build(
        config: &ProviderConfig,
        api_key: Option<String>,
        base_url: String,
        require_api_key: bool,
    ) -> Result<Self, LlmError> {
        let api_key = api_key
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty());
        if require_api_key && api_key.is_none() {
            return Err(LlmError::MissingApiKey(config.id.clone()));
        }
        let default_model = resolve_default_model(config)?;
        let embedding_model = resolve_embedding_model(config);
        let client = build_http_client(config.proxy_url.as_deref(), DEFAULT_REQUEST_TIMEOUT)?;
        Ok(Self {
            provider_id: config.id.clone(),
            base_url,
            api_key,
            default_model,
            embedding_model,
            client,
        })
    }

    fn apply_auth(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let mut request = request;
        if let Some(key) = &self.api_key {
            request = request.bearer_auth(key);
        }
        if self.base_url.contains("openrouter.ai") {
            request = request.header("X-Title", "Verdict Desk");
        }
        request
    }

    fn build_chat_body(
        &self,
        req: &LlmRequest,
        model: &str,
        stream: bool,
        json_schema: Option<&Value>,
    ) -> Result<Value, LlmError> {
        let mut messages: Vec<Value> = req
            .messages
            .iter()
            .map(|message| {
                json!({
                    "role": role_to_openai(&message.role),
                    "content": message.content,
                })
            })
            .collect();

        if let Some(schema) = json_schema {
            let schema_text = serde_json::to_string(schema)
                .map_err(|error| LlmError::Serialization(error.to_string()))?;
            messages.push(json!({
                "role": "system",
                "content": format!("Return ONLY valid JSON that conforms exactly to this JSON Schema. Do not include markdown fences or commentary.\nJSON Schema:\n{schema_text}"),
            }));
        }

        let mut body = json!({
            "model": model,
            "messages": messages,
        });

        if let Some(object) = body.as_object_mut() {
            if let Some(temperature) = req.temperature {
                object.insert("temperature".to_string(), json!(temperature));
            }
            if let Some(max_tokens) = req.max_tokens {
                object.insert("max_tokens".to_string(), json!(max_tokens));
            }
            if json_schema.is_some() {
                object.insert(
                    "response_format".to_string(),
                    json!({"type": "json_object"}),
                );
            }
            if stream {
                object.insert("stream".to_string(), json!(true));
                object.insert("stream_options".to_string(), json!({"include_usage": true}));
            }
        }

        Ok(body)
    }

    async fn post_chat_json(&self, body: &Value) -> Result<Value, LlmError> {
        let response = self
            .apply_auth(
                self.client
                    .post(join_url(&self.base_url, "chat/completions"))
                    .json(body),
            )
            .send()
            .await
            .map_err(map_reqwest_error)?;

        let status = response.status();
        let retry_after = parse_retry_after(response.headers());
        let text = response.text().await.map_err(map_reqwest_error)?;

        if status.is_success() {
            return serde_json::from_str::<Value>(&text).map_err(|error| {
                LlmError::Parse(format!(
                    "invalid JSON response from provider '{}': {error}",
                    self.provider_id
                ))
            });
        }

        if status.as_u16() == 400 && body.get("response_format").is_some() {
            let mut retry_body = body.clone();
            if let Some(object) = retry_body.as_object_mut() {
                object.remove("response_format");
            }
            return Box::pin(self.post_chat_json(&retry_body)).await;
        }

        Err(api_error_from_body(status.as_u16(), &text, retry_after))
    }

    async fn start_stream(&self, body: &Value) -> Result<Response, LlmError> {
        let mut current_body = body.clone();
        for attempt in 0..2 {
            let response = self
                .apply_auth(
                    self.client
                        .post(join_url(&self.base_url, "chat/completions"))
                        .json(&current_body),
                )
                .send()
                .await
                .map_err(map_reqwest_error)?;

            let status = response.status();
            if status.is_success() {
                return Ok(response);
            }

            let retry_after = parse_retry_after(response.headers());
            let text = response.text().await.map_err(map_reqwest_error)?;
            let can_retry = attempt == 0
                && status.as_u16() == 400
                && (current_body.get("stream_options").is_some()
                    || current_body.get("response_format").is_some());
            if can_retry {
                if let Some(object) = current_body.as_object_mut() {
                    object.remove("stream_options");
                    object.remove("response_format");
                }
                continue;
            }
            return Err(api_error_from_body(status.as_u16(), &text, retry_after));
        }
        Err(LlmError::NotConfigured(format!(
            "provider '{}' rejected the streaming request",
            self.provider_id
        )))
    }

    async fn get_models_value(&self, url: &str) -> Result<Value, LlmError> {
        let response = self
            .apply_auth(self.client.get(url))
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = response.status();
        let retry_after = parse_retry_after(response.headers());
        let text = response.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(api_error_from_body(status.as_u16(), &text, retry_after));
        }
        serde_json::from_str::<Value>(&text).map_err(|error| {
            LlmError::Parse(format!(
                "invalid model catalog JSON from provider '{}': {error}",
                self.provider_id
            ))
        })
    }
}

#[async_trait]
impl LlmProvider for OpenAiCompatProvider {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_chat_body(&req, &model, false, None)?;
        let value = self.post_chat_json(&body).await?;
        parse_chat_completion(&self.provider_id, &model, &value, &req)
    }

    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_chat_body(&req, &model, false, Some(&json_schema))?;
        let value = self.post_chat_json(&body).await?;
        let response = parse_chat_completion(&self.provider_id, &model, &value, &req)?;
        extract_json_block(&response.text)
    }

    async fn stream_text(
        &self,
        req: LlmRequest,
        on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<LlmResponse, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_chat_body(&req, &model, true, None)?;
        let response = self.start_stream(&body).await?;
        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut output = String::new();
        let mut usage = TokenUsage::default();
        let mut finish_reason: Option<String> = None;
        let mut done = false;

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(map_reqwest_error)?;
            let decoded = String::from_utf8_lossy(&bytes);
            buffer.push_str(&decoded);

            while let Some(newline) = buffer.find('\n') {
                let line = buffer[..newline].trim_end_matches('\r').to_string();
                buffer.drain(..=newline);
                if process_sse_line(
                    &line,
                    &mut output,
                    &mut usage,
                    &mut finish_reason,
                    on_chunk.as_ref(),
                )? {
                    done = true;
                    break;
                }
            }

            if done {
                break;
            }
        }

        if !done && !buffer.trim().is_empty() {
            let _ = process_sse_line(
                buffer.trim(),
                &mut output,
                &mut usage,
                &mut finish_reason,
                on_chunk.as_ref(),
            )?;
        }

        let usage = ensure_usage(usage, &req, &output);
        Ok(build_response(
            &self.provider_id,
            &model,
            output,
            usage,
            finish_reason,
            Vec::new(),
        ))
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let body = json!({
            "model": self.embedding_model,
            "input": texts,
        });
        let response = self
            .apply_auth(
                self.client
                    .post(join_url(&self.base_url, "embeddings"))
                    .json(&body),
            )
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = response.status();
        let retry_after = parse_retry_after(response.headers());
        let text = response.text().await.map_err(map_reqwest_error)?;
        if !status.is_success() {
            return Err(api_error_from_body(status.as_u16(), &text, retry_after));
        }
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            LlmError::Parse(format!(
                "invalid embeddings JSON from provider '{}': {error}",
                self.provider_id
            ))
        })?;
        parse_embeddings_response(&value)
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let started = Instant::now();
        let primary_url = join_url(&self.base_url, "models");
        let value = match self.get_models_value(&primary_url).await {
            Ok(value) => value,
            Err(LlmError::Api { status: 404, .. }) if !self.base_url.ends_with("/v1") => {
                let fallback_base = format!("{}/v1", trim_base_url(&self.base_url));
                self.get_models_value(&join_url(&fallback_base, "models"))
                    .await?
            }
            Err(error) => return Err(error),
        };
        let models = parse_model_catalog(&value);
        let latency_ms = started.elapsed().as_millis() as u64;
        Ok(HealthStatus {
            ok: true,
            latency_ms,
            message: format!(
                "Connected to {} ({} models available)",
                self.provider_id,
                models.len()
            ),
            models,
            provider_id: Some(self.provider_id.clone()),
            model: Some(self.default_model.clone()),
        })
    }
}

fn role_to_openai(role: &ChatRole) -> &'static str {
    match role {
        ChatRole::System => "system",
        ChatRole::User => "user",
        ChatRole::Assistant => "assistant",
    }
}

fn resolve_openai_base_url(config: &ProviderConfig) -> Result<String, LlmError> {
    let raw = match config
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(url) => url.to_string(),
        None => preset_base_url(&config.id, &config.provider_type).ok_or_else(|| {
            LlmError::NotConfigured(format!(
                "no base URL configured for provider '{}'",
                config.id
            ))
        })?,
    };
    let validated = validate_base_url(&raw, &config.id)?;
    if config.provider_type == ProviderType::Ollama {
        Ok(ensure_v1_path(validated))
    } else {
        Ok(validated)
    }
}

fn ensure_v1_path(base_url: String) -> String {
    let without_scheme = base_url.split("://").nth(1).unwrap_or(base_url.as_str());
    if without_scheme.contains('/') {
        base_url
    } else {
        format!("{base_url}/v1")
    }
}

fn preset_base_url(provider_id: &str, provider_type: &ProviderType) -> Option<String> {
    let lower = provider_id.to_ascii_lowercase();
    let preset = match lower.as_str() {
        "openai" => Some("https://api.openai.com/v1"),
        "openrouter" => Some("https://openrouter.ai/api/v1"),
        "deepseek" => Some("https://api.deepseek.com/v1"),
        "glm" | "zhipu" | "bigmodel" => Some("https://open.bigmodel.cn/api/paas/v4"),
        "groq" => Some("https://api.groq.com/openai/v1"),
        "ollama" => Some("http://localhost:11434/v1"),
        "lmstudio" | "lm_studio" => Some("http://localhost:1234/v1"),
        "free_rotator" => Some("https://openrouter.ai/api/v1"),
        _ => None,
    };
    if let Some(url) = preset {
        return Some(url.to_string());
    }
    if *provider_type == ProviderType::Ollama {
        Some("http://localhost:11434/v1".to_string())
    } else {
        None
    }
}

fn requires_api_key(config: &ProviderConfig, base_url: &str) -> bool {
    let lower = config.id.to_ascii_lowercase();
    if config.provider_type == ProviderType::Ollama
        || lower == "ollama"
        || lower == "lmstudio"
        || lower == "lm_studio"
    {
        return false;
    }
    if let Ok(url) = reqwest::Url::parse(base_url) {
        if let Some(host) = url.host_str() {
            let host = host.to_ascii_lowercase();
            if host == "localhost" || host == "127.0.0.1" || host == "::1" || host == "[::1]" {
                return false;
            }
        }
    }
    true
}

fn resolve_default_model(config: &ProviderConfig) -> Result<String, LlmError> {
    if let Some(model) = config
        .default_model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Ok(model.to_string());
    }
    let lower = config.id.to_ascii_lowercase();
    let preset = match lower.as_str() {
        "openai" => "gpt-4o-mini",
        "openrouter" => "deepseek/deepseek-chat-v3-0324:free",
        "deepseek" => "deepseek-chat",
        "glm" | "zhipu" | "bigmodel" => "glm-4-flash",
        "groq" => "llama-3.3-70b-versatile",
        "ollama" => "llama3.1:8b",
        "lmstudio" | "lm_studio" => "local-model",
        _ => "",
    };
    if preset.is_empty() {
        Err(LlmError::NotConfigured(format!(
            "no model configured for provider '{}'",
            config.id
        )))
    } else {
        Ok(preset.to_string())
    }
}

fn resolve_embedding_model(config: &ProviderConfig) -> String {
    if let Some(model) = config
        .embedding_model
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return model.to_string();
    }
    let lower = config.id.to_ascii_lowercase();
    match lower.as_str() {
        "ollama" => "nomic-embed-text".to_string(),
        "lmstudio" | "lm_studio" => "text-embedding-nomic-embed-text-v1.5".to_string(),
        _ => "text-embedding-3-small".to_string(),
    }
}

fn extract_message_content(message: &Value) -> String {
    if let Some(text) = message.get("content").and_then(Value::as_str) {
        return text.to_string();
    }
    if let Some(parts) = message.get("content").and_then(Value::as_array) {
        return parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<&str>>()
            .join("");
    }
    String::new()
}

fn usage_from_value(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage")?;
    if usage.is_null() {
        return None;
    }
    let prompt_tokens = usage
        .get("prompt_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    let completion_tokens = usage
        .get("completion_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    let total_tokens = usage
        .get("total_tokens")
        .and_then(Value::as_u64)
        .map(|value| value.min(u64::from(u32::MAX)) as u32)
        .unwrap_or_else(|| prompt_tokens.saturating_add(completion_tokens));
    if prompt_tokens == 0 && completion_tokens == 0 && total_tokens == 0 {
        None
    } else {
        Some(TokenUsage {
            prompt_tokens,
            completion_tokens,
            total_tokens,
        })
    }
}

fn parse_chat_completion(
    provider_id: &str,
    model: &str,
    value: &Value,
    request: &LlmRequest,
) -> Result<LlmResponse, LlmError> {
    let choice = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .ok_or_else(|| LlmError::Parse("response did not contain any choices".to_string()))?;
    let text = choice
        .get("message")
        .map(extract_message_content)
        .unwrap_or_default();
    let finish_reason = choice
        .get("finish_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let usage = usage_from_value(value).unwrap_or_default();
    let usage = ensure_usage(usage, request, &text);
    Ok(build_response(
        provider_id,
        model,
        text,
        usage,
        finish_reason,
        Vec::new(),
    ))
}

fn process_sse_line(
    line: &str,
    output: &mut String,
    usage: &mut TokenUsage,
    finish_reason: &mut Option<String>,
    on_chunk: &dyn Fn(String),
) -> Result<bool, LlmError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(false);
    }
    let Some(payload) = trimmed.strip_prefix("data:") else {
        return Ok(false);
    };
    let payload = payload.trim();
    if payload.is_empty() {
        return Ok(false);
    }
    if payload == "[DONE]" {
        return Ok(true);
    }
    let value: Value = match serde_json::from_str(payload) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };
    if let Some(error) = value.get("error") {
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("streaming provider error");
        return Err(LlmError::Api {
            status: 500,
            message: message.to_string(),
            retry_after_secs: None,
        });
    }
    if let Some(parsed_usage) = usage_from_value(&value) {
        *usage = parsed_usage;
    }
    if let Some(choice) = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
    {
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            if !reason.is_empty() {
                *finish_reason = Some(reason.to_string());
            }
        }
        let piece = choice
            .get("delta")
            .and_then(|delta| delta.get("content"))
            .and_then(Value::as_str)
            .or_else(|| {
                choice
                    .get("message")
                    .and_then(|message| message.get("content"))
                    .and_then(Value::as_str)
            })
            .unwrap_or_default();
        if !piece.is_empty() {
            output.push_str(piece);
            on_chunk(piece.to_string());
        }
    }
    Ok(false)
}

fn parse_model_catalog(value: &Value) -> Vec<String> {
    let mut models: Vec<String> = value
        .get("data")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .or_else(|| item.get("name").and_then(Value::as_str))
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    if models.is_empty() {
        models = value
            .get("models")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        item.get("id")
                            .and_then(Value::as_str)
                            .or_else(|| item.get("name").and_then(Value::as_str))
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
    }
    models.retain(|model| !model.trim().is_empty());
    models.sort_unstable();
    models.dedup();
    models
}

fn parse_embeddings_response(value: &Value) -> Result<Vec<Vec<f32>>, LlmError> {
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| LlmError::Parse("embeddings response did not contain data".to_string()))?;
    let mut indexed: Vec<(usize, Vec<f32>)> = Vec::with_capacity(data.len());
    for (position, item) in data.iter().enumerate() {
        let index = item
            .get("index")
            .and_then(Value::as_u64)
            .map(|value| value as usize)
            .unwrap_or(position);
        let embedding = item
            .get("embedding")
            .and_then(Value::as_array)
            .ok_or_else(|| LlmError::Parse("embedding entry is missing its vector".to_string()))?;
        let mut vector = Vec::with_capacity(embedding.len());
        for component in embedding {
            let number = component.as_f64().ok_or_else(|| {
                LlmError::Parse("embedding vector contained a non-numeric value".to_string())
            })?;
            vector.push(number as f32);
        }
        indexed.push((index, vector));
    }
    indexed.sort_by_key(|(index, _)| *index);
    Ok(indexed.into_iter().map(|(_, vector)| vector).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_model_catalog_from_openai_shape() {
        let value = json!({"data": [{"id": "b-model"}, {"id": "a-model"}]});
        let models = parse_model_catalog(&value);
        assert_eq!(models, vec!["a-model".to_string(), "b-model".to_string()]);
    }

    #[test]
    fn parses_sse_chunk_and_usage() -> Result<(), LlmError> {
        let mut output = String::new();
        let mut usage = TokenUsage::default();
        let mut finish_reason = None;
        let done = process_sse_line(
            "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}",
            &mut output,
            &mut usage,
            &mut finish_reason,
            &|_| {},
        )?;
        assert!(!done);
        assert_eq!(output, "hello");
        process_sse_line(
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":2,\"total_tokens\":5}}",
            &mut output,
            &mut usage,
            &mut finish_reason,
            &|_| {},
        )?;
        assert_eq!(usage.total_tokens, 5);
        assert_eq!(finish_reason.as_deref(), Some("stop"));
        Ok(())
    }

    #[test]
    fn resolves_preset_base_urls() {
        let config = ProviderConfig {
            id: "ollama".to_string(),
            name: "Ollama".to_string(),
            provider_type: ProviderType::Ollama,
            base_url: None,
            proxy_url: None,
            default_model: None,
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        };
        let resolved = resolve_openai_base_url(&config);
        assert!(matches!(resolved, Ok(url) if url == "http://localhost:11434/v1"));
    }

    #[test]
    fn parses_embeddings_sorted_by_index() -> Result<(), LlmError> {
        let value = json!({
            "data": [
                {"index": 1, "embedding": [0.2, 0.3]},
                {"index": 0, "embedding": [0.1, 0.4]}
            ]
        });
        let vectors = parse_embeddings_response(&value)?;
        assert_eq!(vectors.len(), 2);
        assert_eq!(
            vectors.first().and_then(|vector| vector.first()),
            Some(&0.1f32)
        );
        Ok(())
    }
}
