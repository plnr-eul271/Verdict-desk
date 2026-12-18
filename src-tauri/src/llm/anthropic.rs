use std::time::Instant;

use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};

use super::{
    api_error_from_body, build_http_client, build_response, ensure_usage, extract_json_block,
    join_url, map_reqwest_error, parse_retry_after, validate_base_url, ChatRole, HealthStatus,
    LlmError, LlmProvider, LlmRequest, LlmResponse, TokenUsage, DEFAULT_REQUEST_TIMEOUT,
};
use crate::models::ProviderConfig;

pub const DEFAULT_ANTHROPIC_BASE_URL: &str = "https://api.anthropic.com";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-3-5-haiku-latest";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
const TOOL_NAME: &str = "emit_json";

pub struct AnthropicProvider {
    provider_id: String,
    base_url: String,
    api_key: String,
    default_model: String,
    client: reqwest::Client,
}

impl AnthropicProvider {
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
            .unwrap_or(DEFAULT_ANTHROPIC_BASE_URL);
        let base_url = validate_base_url(base, &config.id)?;
        let default_model = config
            .default_model
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_ANTHROPIC_MODEL)
            .to_string();
        let client = build_http_client(config.proxy_url.as_deref(), DEFAULT_REQUEST_TIMEOUT)?;
        Ok(Self {
            provider_id: config.id.clone(),
            base_url,
            api_key,
            default_model,
            client,
        })
    }

    fn messages_url(&self) -> String {
        if self.base_url.ends_with("/v1") {
            join_url(&self.base_url, "messages")
        } else {
            join_url(&self.base_url, "v1/messages")
        }
    }

    fn models_url(&self) -> String {
        if self.base_url.ends_with("/v1") {
            join_url(&self.base_url, "models")
        } else {
            join_url(&self.base_url, "v1/models")
        }
    }

    fn build_body(&self, req: &LlmRequest, model: &str, stream: bool) -> Result<Value, LlmError> {
        let mut merged: Vec<(String, String)> = Vec::new();
        for message in req.conversation_messages() {
            let role = match message.role {
                ChatRole::Assistant => "assistant",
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
                "Anthropic request contains no user or assistant messages".to_string(),
            ));
        }

        let messages: Vec<Value> = merged
            .into_iter()
            .map(|(role, content)| json!({"role": role, "content": content}))
            .collect();
        let mut body = json!({
            "model": model,
            "max_tokens": req.max_tokens.unwrap_or(4096),
            "messages": messages,
        });

        let system_blocks: Vec<Value> = req
            .messages
            .iter()
            .filter(|message| {
                message.role == ChatRole::System && !message.content.trim().is_empty()
            })
            .map(|message| json!({"type": "text", "text": message.content}))
            .collect();
        if !system_blocks.is_empty() {
            if let Some(object) = body.as_object_mut() {
                object.insert("system".to_string(), Value::Array(system_blocks));
            }
        }
        if let Some(temperature) = req.temperature {
            if let Some(object) = body.as_object_mut() {
                object.insert("temperature".to_string(), json!(temperature));
            }
        }
        if stream {
            if let Some(object) = body.as_object_mut() {
                object.insert("stream".to_string(), json!(true));
            }
        }
        Ok(body)
    }

    fn auth_post(&self, url: &str, body: &Value) -> reqwest::RequestBuilder {
        self.client
            .post(url)
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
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
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let body = self.build_body(&req, &model, false)?;
        let value = self.post_json(&self.messages_url(), &body).await?;
        parse_anthropic_response(&self.provider_id, &model, &value, &req)
    }

    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError> {
        let model = req
            .model
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| self.default_model.clone());
        let mut body = self.build_body(&req, &model, false)?;
        if let Some(object) = body.as_object_mut() {
            object.insert(
                "tools".to_string(),
                json!([{
                    "name": TOOL_NAME,
                    "description": "Emit the final answer as JSON that strictly matches the supplied schema.",
                    "input_schema": json_schema
                }]),
            );
            object.insert(
                "tool_choice".to_string(),
                json!({"type": "tool", "name": TOOL_NAME}),
            );
        }

        let value = self.post_json(&self.messages_url(), &body).await?;
        if let Some(tool_input) = extract_tool_input(&value) {
            return Ok(tool_input);
        }
        if let Some(text) = extract_response_text(&value) {
            if let Ok(parsed) = extract_json_block(&text) {
                return Ok(parsed);
            }
        }

        let mut fallback_body = self.build_body(&req, &model, false)?;
        if let Some(object) = fallback_body.as_object_mut() {
            if let Some(messages) = object.get_mut("messages").and_then(Value::as_array_mut) {
                messages.push(json!({"role": "assistant", "content": "{"}));
            }
        }
        let fallback_value = self.post_json(&self.messages_url(), &fallback_body).await?;
        let fallback_text = extract_response_text(&fallback_value).unwrap_or_default();
        let prefixed = format!("{{{fallback_text}");
        extract_json_block(&prefixed)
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
        let body = self.build_body(&req, &model, true)?;
        let response = self
            .auth_post(&self.messages_url(), &body)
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
        let mut state = AnthropicStreamState::default();
        let mut done = false;

        while let Some(chunk) = stream.next().await {
            let bytes = chunk.map_err(map_reqwest_error)?;
            let decoded = String::from_utf8_lossy(&bytes);
            buffer.push_str(&decoded);

            while let Some(newline) = buffer.find('\n') {
                let line = buffer[..newline].trim_end_matches('\r').to_string();
                buffer.drain(..=newline);
                if process_anthropic_sse_line(&line, &mut state, on_chunk.as_ref())? {
                    done = true;
                    break;
                }
            }

            if done {
                break;
            }
        }

        if !done && !buffer.trim().is_empty() {
            let _ = process_anthropic_sse_line(buffer.trim(), &mut state, on_chunk.as_ref())?;
        }

        let usage = ensure_usage(
            TokenUsage::new(state.prompt_tokens, state.completion_tokens),
            &req,
            &state.output,
        );
        Ok(build_response(
            &self.provider_id,
            &model,
            state.output,
            usage,
            state.finish_reason,
            Vec::new(),
        ))
    }

    async fn embed(&self, _texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        Err(LlmError::Unsupported(
            "Anthropic Messages API does not expose an embeddings endpoint; use local embeddings, Gemini, or an OpenAI-compatible provider".to_string(),
        ))
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let started = Instant::now();
        let response = self
            .client
            .get(self.models_url())
            .header("x-api-key", &self.api_key)
            .header("anthropic-version", ANTHROPIC_VERSION)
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
            .get("data")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.get("id").and_then(Value::as_str))
                    .map(str::to_string)
                    .filter(|model| !model.is_empty())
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

fn extract_response_text(value: &Value) -> Option<String> {
    let content = value.get("content").and_then(Value::as_array)?;
    let text = content
        .iter()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|block| block.get("text").and_then(Value::as_str))
        .collect::<Vec<&str>>()
        .join("");
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn extract_tool_input(value: &Value) -> Option<Value> {
    let content = value.get("content").and_then(Value::as_array)?;
    content.iter().find_map(|block| {
        let is_tool_use = block.get("type").and_then(Value::as_str) == Some("tool_use");
        let is_target = block
            .get("name")
            .and_then(Value::as_str)
            .map(|name| name == TOOL_NAME)
            .unwrap_or(false);
        if is_tool_use && is_target {
            block.get("input").cloned()
        } else {
            None
        }
    })
}

fn parse_anthropic_usage(value: Option<&Value>) -> Option<TokenUsage> {
    let usage = value?;
    if usage.is_null() {
        return None;
    }
    let prompt_tokens = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    let completion_tokens = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u64::from(u32::MAX)) as u32;
    if prompt_tokens == 0 && completion_tokens == 0 {
        None
    } else {
        Some(TokenUsage::new(prompt_tokens, completion_tokens))
    }
}

fn parse_anthropic_response(
    provider_id: &str,
    model: &str,
    value: &Value,
    request: &LlmRequest,
) -> Result<LlmResponse, LlmError> {
    let text = extract_response_text(value).unwrap_or_default();
    let finish_reason = value
        .get("stop_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    let usage = parse_anthropic_usage(value.get("usage")).unwrap_or_default();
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

#[derive(Default)]
struct AnthropicStreamState {
    output: String,
    prompt_tokens: u32,
    completion_tokens: u32,
    finish_reason: Option<String>,
}

fn anthropic_stream_error(error: &Value) -> LlmError {
    let error_type = error
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("api_error");
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("Anthropic streaming error")
        .to_string();
    let status = match error_type {
        "rate_limit_error" => 429,
        "overloaded_error" => 503,
        "authentication_error" | "permission_error" => 401,
        "not_found_error" => 404,
        "invalid_request_error" => 400,
        _ => 500,
    };
    LlmError::api(status, message, None)
}

fn process_anthropic_sse_line(
    line: &str,
    state: &mut AnthropicStreamState,
    on_chunk: &dyn Fn(String),
) -> Result<bool, LlmError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') || trimmed.starts_with("event:") {
        return Ok(false);
    }
    let Some(payload) = trimmed.strip_prefix("data:") else {
        return Ok(false);
    };
    let payload = payload.trim();
    if payload.is_empty() {
        return Ok(false);
    }
    let value: Value = match serde_json::from_str(payload) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };
    let event_type = value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default();

    match event_type {
        "error" => {
            let error = value.get("error").unwrap_or(&value);
            return Err(anthropic_stream_error(error));
        }
        "message_start" => {
            if let Some(usage) = value
                .get("message")
                .and_then(|message| message.get("usage"))
            {
                if let Some(prompt) = usage.get("input_tokens").and_then(Value::as_u64) {
                    state.prompt_tokens = prompt.min(u64::from(u32::MAX)) as u32;
                }
                if let Some(completion) = usage.get("output_tokens").and_then(Value::as_u64) {
                    state.completion_tokens = completion.min(u64::from(u32::MAX)) as u32;
                }
            }
        }
        "content_block_delta" => {
            if let Some(delta) = value.get("delta") {
                let delta_type = delta.get("type").and_then(Value::as_str);
                if delta_type == Some("text_delta") || delta_type.is_none() {
                    if let Some(text) = delta.get("text").and_then(Value::as_str) {
                        if !text.is_empty() {
                            state.output.push_str(text);
                            on_chunk(text.to_string());
                        }
                    }
                }
            }
        }
        "message_delta" => {
            if let Some(usage) = value.get("usage") {
                if let Some(completion) = usage.get("output_tokens").and_then(Value::as_u64) {
                    state.completion_tokens = completion.min(u64::from(u32::MAX)) as u32;
                }
            }
            if let Some(reason) = value
                .get("delta")
                .and_then(|delta| delta.get("stop_reason"))
                .and_then(Value::as_str)
            {
                if !reason.is_empty() {
                    state.finish_reason = Some(reason.to_string());
                }
            }
        }
        "message_stop" => return Ok(true),
        _ => {}
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_tool_use_json_request() -> Result<(), LlmError> {
        let config = ProviderConfig {
            id: "anthropic".to_string(),
            name: "Anthropic".to_string(),
            provider_type: crate::models::ProviderType::Anthropic,
            base_url: None,
            proxy_url: None,
            default_model: None,
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        };
        let provider = AnthropicProvider::new(&config, Some("test-key".to_string()))?;
        let request = LlmRequest::new(
            crate::models::AgentRole::Judge,
            vec![super::super::ChatMessage::user("verify")],
        );
        let body = provider.build_body(&request, "claude-3-5-haiku-latest", false)?;
        assert!(body.get("system").is_none());
        assert_eq!(body.get("max_tokens").and_then(Value::as_u64), Some(4096));
        Ok(())
    }

    #[test]
    fn extracts_tool_use_input() -> Result<(), LlmError> {
        let value = json!({
            "content": [{
                "type": "tool_use",
                "name": "emit_json",
                "input": {"status": "APPROVE", "criticalErrors": []}
            }]
        });
        let input = extract_tool_input(&value)
            .ok_or_else(|| LlmError::Parse("missing tool input".to_string()))?;
        assert_eq!(input.get("status").and_then(Value::as_str), Some("APPROVE"));
        Ok(())
    }

    #[test]
    fn parses_text_delta_stream_events() -> Result<(), LlmError> {
        let mut state = AnthropicStreamState::default();
        process_anthropic_sse_line(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7,\"output_tokens\":0}}}",
            &mut state,
            &|_| {},
        )?;
        process_anthropic_sse_line(
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Привет\"}}",
            &mut state,
            &|_| {},
        )?;
        process_anthropic_sse_line(
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":3},\"delta\":{\"stop_reason\":\"end_turn\"}}",
            &mut state,
            &|_| {},
        )?;
        assert_eq!(state.output, "Привет");
        assert_eq!(state.prompt_tokens, 7);
        assert_eq!(state.completion_tokens, 3);
        assert_eq!(state.finish_reason.as_deref(), Some("end_turn"));
        Ok(())
    }
}
