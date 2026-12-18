use std::time::Instant;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Map, Value};

use super::{
    api_error_from_body, build_http_client, build_response, ensure_usage, extract_json_block,
    join_url, map_reqwest_error, parse_retry_after, validate_base_url, ChatRole, GroundingSource,
    HealthStatus, LlmError, LlmProvider, LlmRequest, LlmResponse, TokenUsage,
    DEFAULT_REQUEST_TIMEOUT,
};
use crate::models::{AgentRole, ProviderConfig};

pub const DEFAULT_GEMINI_BASE_URL: &str = "https://generativelanguage.googleapis.com";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-2.0-flash";
pub const DEFAULT_GEMINI_EMBEDDING_MODEL: &str = "text-embedding-004";

pub struct GeminiProvider {
    provider_id: String,
    api_root: String,
    api_key: String,
    default_model: String,
    embedding_model: String,
    client: reqwest::Client,
}

impl GeminiProvider {
    pub fn new(config: &ProviderConfig, api_key: Option<String>) -> Result<Self, LlmError> {
        let api_key = api_key
            .map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
            .ok_or_else(|| LlmError::MissingApiKey(config.id.clone()))?;
        let base = config
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_GEMINI_BASE_URL);
        let validated = validate_base_url(base, &config.id)?;
        let api_root = if validated.ends_with("/v1beta") || validated.ends_with("/v1") {
            validated
        } else {
            join_url(&validated, "v1beta")
        };
        let default_model = config
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_GEMINI_MODEL)
            .to_string();
        let embedding_model = config
            .embedding_model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_GEMINI_EMBEDDING_MODEL)
            .to_string();
        let client = build_http_client(config.proxy_url.as_deref(), DEFAULT_REQUEST_TIMEOUT)?;
        Ok(Self {
            provider_id: config.id.clone(),
            api_root,
            api_key,
            default_model,
            embedding_model,
            client,
        })
    }

    fn build_body(&self, req: &LlmRequest, json_schema: Option<&Value>) -> Result<Value, LlmError> {
        let mut merged: Vec<(String, String)> = Vec::new();
        for message in req.conversation_messages() {
            let role = match message.role {
                ChatRole::Assistant => "model",
                ChatRole::User => "user",
                ChatRole::System => continue,
            };
            if let Some((last_role, last_content)) = merged.last_mut() {
                if last_role == role {
                    last_content.push_str("\n\n");
                    last_content.push_str(&message.content);
                    continue;
                }
            }
            merged.push((role.to_string(), message.content.clone()));
        }

        if merged.is_empty() {
            return Err(LlmError::NotConfigured(
                "Gemini request contains no user or assistant messages".to_string(),
            ));
        }

        let contents: Vec<Value> = merged
            .into_iter()
            .map(|(role, content)| json!({"role": role, "parts": [{"text": content}]}))
            .collect();

        let mut body = json!({"contents": contents});

        if let Some(system) = req.system_prompt() {
            body["systemInstruction"] = json!({"parts": [{"text": system}]});
        }

        let mut generation_config = Map::new();
        if let Some(temperature) = req.temperature {
            generation_config.insert("temperature".to_string(), json!(temperature));
        }
        if let Some(max_tokens) = req.max_tokens {
            generation_config.insert("maxOutputTokens".to_string(), json!(max_tokens));
        }
        if let Some(schema) = json_schema {
            generation_config.insert("responseMimeType".to_string(), json!("application/json"));
            generation_config.insert("responseSchema".to_string(), sanitize_gemini_schema(schema));
        }
        if !generation_config.is_empty() {
            body["generationConfig"] = Value::Object(generation_config);
        }

        if req.use_web_search && req.role == AgentRole::Judge {
            body["tools"] = json!([{"googleSearch": {}}]);
        }

        Ok(body)
    }

    fn auth_post(&self, url: &str, body: &Value) -> reqwest::RequestBuilder {
        self.client
            .post(url)
            .header("x-goog-api-key", &self.api_key)
            .json(body)
    }

    async fn post_json(&self, url: &str, body: &Value) -> Result<Value, LlmError> {
        let response = self
            .auth_post(url, body)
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
                "invalid JSON response from provider '{}': {error}",
                self.provider_id
            ))
        })
    }

    fn model_endpoint_url(&self, model: &str, action: &str) -> String {
        let normalized = normalize_model(model);
        join_url(&self.api_root, &format!("models/{normalized}:{action}"))
    }
}

#[async_trait]
impl LlmProvider for GeminiProvider {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_body(&req, None)?;
        let url = self.model_endpoint_url(&model, "generateContent");
        let value = self.post_json(&url, &body).await?;
        parse_generate_response(&self.provider_id, &model, &value, &req)
    }

    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_body(&req, Some(&json_schema))?;
        let url = self.model_endpoint_url(&model, "generateContent");
        let value = self.post_json(&url, &body).await?;
        let response = parse_generate_response(&self.provider_id, &model, &value, &req)?;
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
        let body = self.build_body(&req, None)?;
        let url = self.model_endpoint_url(&model, "streamGenerateContent");
        let response = self
            .auth_post(&url, &body)
            .query(&[("alt", "sse")])
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = response.status();
        if !status.is_success() {
            let retry_after = parse_retry_after(response.headers());
            let text = response.text().await.map_err(map_reqwest_error)?;
            return Err(api_error_from_body(status.as_u16(), &text, retry_after));
        }

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut state = GeminiStreamState::default();
        let mut done = false;

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(map_reqwest_error)?;
            let decoded = String::from_utf8_lossy(&bytes);
            buffer.push_str(&decoded);

            while let Some(newline) = buffer.find('\n') {
                let line = buffer[..newline].trim_end_matches('\r').to_string();
                buffer.drain(..=newline);
                if process_gemini_sse_line(&line, &mut state, on_chunk.as_ref())? {
                    done = true;
                    break;
                }
            }

            if done {
                break;
            }
        }

        if !done && !buffer.trim().is_empty() {
            let _ = process_gemini_sse_line(buffer.trim(), &mut state, on_chunk.as_ref())?;
        }

        let usage = ensure_usage(state.usage, &req, &state.output);
        Ok(build_response(
            &self.provider_id,
            &model,
            state.output,
            usage,
            state.finish_reason,
            state.sources,
        ))
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let normalized_embedding_model = normalize_model(&self.embedding_model).to_string();
        let url = join_url(
            &self.api_root,
            &format!("models/{normalized_embedding_model}:batchEmbedContents"),
        );
        let mut vectors = Vec::with_capacity(texts.len());

        for chunk in texts.chunks(100) {
            let requests: Vec<Value> = chunk
                .iter()
                .map(|text| {
                    json!({
                        "model": format!("models/{normalized_embedding_model}"),
                        "content": {"parts": [{"text": text}]}
                    })
                })
                .collect();
            let body = json!({"requests": requests});
            let value = self.post_json(&url, &body).await?;
            let embeddings = value
                .get("embeddings")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    LlmError::Parse(
                        "Gemini embeddings response is missing 'embeddings'".to_string(),
                    )
                })?;
            if embeddings.len() != chunk.len() {
                return Err(LlmError::Parse(format!(
                    "Gemini returned {} embeddings for {} inputs",
                    embeddings.len(),
                    chunk.len()
                )));
            }
            for embedding in embeddings {
                let values = embedding
                    .get("values")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        LlmError::Parse("Gemini embedding entry is missing 'values'".to_string())
                    })?;
                let mut vector = Vec::with_capacity(values.len());
                for component in values {
                    let number = component.as_f64().ok_or_else(|| {
                        LlmError::Parse(
                            "Gemini embedding vector contained a non-numeric value".to_string(),
                        )
                    })?;
                    vector.push(number as f32);
                }
                vectors.push(vector);
            }
        }

        Ok(vectors)
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let started = Instant::now();
        let url = join_url(&self.api_root, "models");
        let response = self
            .client
            .get(url)
            .header("x-goog-api-key", &self.api_key)
            .query(&[("pageSize", "1000")])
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
                "invalid model catalog JSON from provider '{}': {error}",
                self.provider_id
            ))
        })?;
        let mut models: Vec<String> = value
            .get("models")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("name").and_then(Value::as_str))
                    .map(|name| name.trim_start_matches("models/").to_string())
                    .filter(|name| !name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        models.sort_unstable();
        models.dedup();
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

fn normalize_model(model: &str) -> &str {
    model.trim().trim_start_matches("models/")
}

#[derive(Default)]
struct GeminiStreamState {
    output: String,
    usage: TokenUsage,
    finish_reason: Option<String>,
    sources: Vec<GroundingSource>,
}

fn process_gemini_sse_line(
    line: &str,
    state: &mut GeminiStreamState,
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
        let code = error
            .get("code")
            .and_then(Value::as_u64)
            .map(|code| code.min(u64::from(u16::MAX)) as u16)
            .unwrap_or(500);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Gemini streaming error");
        return Err(LlmError::api(code, message, None));
    }
    if let Some(candidate) = value
        .get("candidates")
        .and_then(Value::as_array)
        .and_then(|candidates| candidates.first())
    {
        let piece = extract_candidate_text(candidate);
        if !piece.is_empty() {
            state.output.push_str(&piece);
            on_chunk(piece);
        }
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            if !reason.is_empty() {
                state.finish_reason = Some(reason.to_string());
            }
        }
        extend_grounding_sources(candidate, &mut state.sources);
    }
    if let Some(usage) = parse_gemini_usage(&value) {
        if !usage.is_empty() {
            state.usage = usage;
        }
    }
    Ok(false)
}

fn extract_candidate_text(candidate: &Value) -> String {
    let Some(parts) = candidate
        .get("content")
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    parts
        .iter()
        .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<Vec<&str>>()
        .join("")
}

fn extend_grounding_sources(candidate: &Value, sources: &mut Vec<GroundingSource>) {
    let Some(chunks) = candidate
        .get("groundingMetadata")
        .and_then(|metadata| metadata.get("groundingChunks"))
        .and_then(Value::as_array)
    else {
        return;
    };
    for chunk in chunks {
        let Some(web) = chunk.get("web") else {
            continue;
        };
        let uri = web
            .get("uri")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if uri.is_empty() {
            continue;
        }
        if sources.iter().any(|existing| existing.uri == uri) {
            continue;
        }
        let title = web
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or(uri.as_str())
            .to_string();
        sources.push(GroundingSource { title, uri });
    }
}

fn parse_gemini_usage(value: &Value) -> Option<TokenUsage> {
    let metadata = value.get("usageMetadata")?;
    if metadata.is_null() {
        return None;
    }
    let prompt_tokens = metadata
        .get("promptTokenCount")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    let completion_tokens = metadata
        .get("candidatesTokenCount")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    let total_tokens = metadata
        .get("totalTokenCount")
        .and_then(Value::as_u64)
        .map(|total| total.min(u64::from(u32::MAX)) as u32)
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

fn parse_generate_response(
    provider_id: &str,
    model: &str,
    value: &Value,
    request: &LlmRequest,
) -> Result<LlmResponse, LlmError> {
    let candidates = value.get("candidates").and_then(Value::as_array);
    let Some(candidate) = candidates.and_then(|list| list.first()) else {
        let reason = value
            .get("promptFeedback")
            .and_then(|feedback| feedback.get("blockReason"))
            .and_then(Value::as_str)
            .unwrap_or("response did not contain any candidates");
        return Err(LlmError::Parse(reason.to_string()));
    };
    let text = extract_candidate_text(candidate);
    let finish_reason = candidate
        .get("finishReason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let mut sources = Vec::new();
    extend_grounding_sources(candidate, &mut sources);
    let usage = parse_gemini_usage(value).unwrap_or_default();
    let usage = ensure_usage(usage, request, &text);
    Ok(build_response(
        provider_id,
        model,
        text,
        usage,
        finish_reason,
        sources,
    ))
}

fn sanitize_gemini_schema(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut output = Map::new();
            for (key, item) in map {
                if matches!(
                    key.as_str(),
                    "$schema" | "additionalProperties" | "default" | "title" | "$id" | "examples"
                ) {
                    continue;
                }
                match key.as_str() {
                    "type" => {
                        if let Some(raw_type) = item.as_str() {
                            if let Some(mapped) = schema_type_name(raw_type) {
                                output.insert(key.clone(), json!(mapped));
                            } else {
                                output.insert(key.clone(), item.clone());
                            }
                        } else if let Some(types) = item.as_array() {
                            let nullable = types.iter().any(|entry| entry.as_str() == Some("null"));
                            if let Some(mapped) = types
                                .iter()
                                .filter_map(Value::as_str)
                                .filter(|entry| *entry != "null")
                                .find_map(schema_type_name)
                            {
                                output.insert(key.clone(), json!(mapped));
                            }
                            if nullable {
                                output.insert("nullable".to_string(), json!(true));
                            }
                        } else {
                            output.insert(key.clone(), item.clone());
                        }
                    }
                    "properties" => {
                        if let Some(properties) = item.as_object() {
                            let mut sanitized = Map::new();
                            for (name, property_schema) in properties {
                                sanitized
                                    .insert(name.clone(), sanitize_gemini_schema(property_schema));
                            }
                            output.insert(key.clone(), Value::Object(sanitized));
                        } else {
                            output.insert(key.clone(), item.clone());
                        }
                    }
                    "items" | "anyOf" | "oneOf" | "allOf" => {
                        output.insert(key.clone(), sanitize_gemini_schema(item));
                    }
                    _ => {
                        output.insert(key.clone(), sanitize_gemini_schema(item));
                    }
                }
            }
            Value::Object(output)
        }
        Value::Array(items) => Value::Array(items.iter().map(sanitize_gemini_schema).collect()),
        other => other.clone(),
    }
}

fn schema_type_name(raw: &str) -> Option<&'static str> {
    match raw {
        "string" => Some("STRING"),
        "number" => Some("NUMBER"),
        "integer" => Some("INTEGER"),
        "boolean" => Some("BOOLEAN"),
        "array" => Some("ARRAY"),
        "object" => Some("OBJECT"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_gemini_schema_types_and_properties() {
        let schema = json!({
            "$schema": "http://json-schema.org/draft-07/schema#",
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "status": {"type": "string", "enum": ["APPROVE", "REJECT"]},
                "errors": {"type": "array", "items": {"type": "string"}}
            },
            "required": ["status"]
        });
        let sanitized = sanitize_gemini_schema(&schema);
        assert!(sanitized.get("$schema").is_none());
        assert!(sanitized.get("additionalProperties").is_none());
        assert_eq!(
            sanitized.get("type").and_then(Value::as_str),
            Some("OBJECT")
        );
        assert_eq!(
            sanitized
                .get("properties")
                .and_then(|properties| properties.get("status"))
                .and_then(|status| status.get("type"))
                .and_then(Value::as_str),
            Some("STRING")
        );
    }

    #[test]
    fn parses_gemini_usage_and_grounding() -> Result<(), LlmError> {
        let value = json!({
            "candidates": [{
                "content": {"parts": [{"text": "{\"status\":\"APPROVE\"}"}]},
                "finishReason": "STOP",
                "groundingMetadata": {
                    "groundingChunks": [{
                        "web": {"uri": "https://example.org/law", "title": "Law"}
                    }]
                }
            }],
            "usageMetadata": {
                "promptTokenCount": 10,
                "candidatesTokenCount": 5,
                "totalTokenCount": 15
            }
        });
        let request = LlmRequest::new(
            AgentRole::Judge,
            vec![super::super::ChatMessage::user("check")],
        );
        let response = parse_generate_response("gemini", "gemini-2.0-flash", &value, &request)?;
        assert_eq!(response.usage.total_tokens, 15);
        assert_eq!(response.grounding_sources.len(), 1);
        Ok(())
    }

    #[test]
    fn enables_google_search_only_for_judge() -> Result<(), LlmError> {
        let config = ProviderConfig {
            id: "gemini".to_string(),
            name: "Gemini".to_string(),
            provider_type: crate::models::ProviderType::Gemini,
            base_url: None,
            proxy_url: None,
            default_model: None,
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        };
        let provider = GeminiProvider::new(&config, Some("test-key".to_string()))?;
        let judge_request = LlmRequest::new(
            AgentRole::Judge,
            vec![super::super::ChatMessage::user("verify")],
        )
        .with_web_search(true);
        let judge_body = provider.build_body(&judge_request, None)?;
        assert!(judge_body.get("tools").is_some());

        let stylizer_request = LlmRequest::new(
            AgentRole::Stylizer,
            vec![super::super::ChatMessage::user("polish")],
        )
        .with_web_search(true);
        let stylizer_body = provider.build_body(&stylizer_request, None)?;
        assert!(stylizer_body.get("tools").is_none());
        Ok(())
    }
}
