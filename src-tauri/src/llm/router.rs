use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use dashmap::DashMap;
use serde_json::Value;

use super::anthropic::AnthropicProvider;
use super::embeddings::{LocalEmbeddings, LocalEmbeddingsProvider};
use super::gemini::GeminiProvider;
use super::openai_compat::OpenAiCompatProvider;
use super::secrets::SecretStore;
use super::{estimate_cost, HealthStatus, LlmError, LlmProvider, LlmRequest, LlmResponse};
use crate::models::{
    AgentRole, AiMode, LlmSettings, ProviderConfig, ProviderType, RoleRouteConfig,
};

pub const FREE_ROTATOR_COOLDOWN: Duration = Duration::from_secs(300);
pub const FREE_ROTATOR_FIRST_TOKEN_TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FreeModelCapability {
    Reasoning,
    Style,
    General,
}

impl FreeModelCapability {
    pub fn for_role(role: &AgentRole) -> Self {
        match role {
            AgentRole::Triage | AgentRole::Executor | AgentRole::Judge | AgentRole::Prosecutor => {
                FreeModelCapability::Reasoning
            }
            AgentRole::Stylizer | AgentRole::InlineEdit => FreeModelCapability::Style,
            AgentRole::Embeddings => FreeModelCapability::General,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FreePoolEntry {
    pub id: String,
    pub label: String,
    pub base_url: String,
    pub model: String,
    pub capability: FreeModelCapability,
    pub priority: u32,
}

pub fn default_free_pool(base_url_override: Option<&str>) -> Vec<FreePoolEntry> {
    let base = base_url_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.trim_end_matches('/').to_string());
    let resolve_base =
        |fallback: &str| -> String { base.clone().unwrap_or_else(|| fallback.to_string()) };
    let openrouter = resolve_base("https://openrouter.ai/api/v1");
    vec![
        FreePoolEntry {
            id: "openrouter-deepseek-r1-free".to_string(),
            label: "DeepSeek R1 (Free)".to_string(),
            base_url: openrouter.clone(),
            model: "deepseek/deepseek-r1:free".to_string(),
            capability: FreeModelCapability::Reasoning,
            priority: 10,
        },
        FreePoolEntry {
            id: "openrouter-deepseek-v3-free".to_string(),
            label: "DeepSeek V3 (Free)".to_string(),
            base_url: openrouter.clone(),
            model: "deepseek/deepseek-chat-v3-0324:free".to_string(),
            capability: FreeModelCapability::Reasoning,
            priority: 20,
        },
        FreePoolEntry {
            id: "openrouter-glm-air-free".to_string(),
            label: "GLM 4.5 Air (Free)".to_string(),
            base_url: openrouter.clone(),
            model: "z-ai/glm-4.5-air:free".to_string(),
            capability: FreeModelCapability::Style,
            priority: 10,
        },
        FreePoolEntry {
            id: "openrouter-qwen3-free".to_string(),
            label: "Qwen3 235B (Free)".to_string(),
            base_url: openrouter,
            model: "qwen/qwen3-235b-a22b:free".to_string(),
            capability: FreeModelCapability::Style,
            priority: 20,
        },
    ]
}

enum StreamEvent {
    Chunk(String),
    Done(Result<LlmResponse, LlmError>),
}

pub struct FreeRotatorProvider {
    entries: Vec<FreePoolEntry>,
    providers: HashMap<String, Arc<dyn LlmProvider>>,
    cooldowns: DashMap<String, Instant>,
    cooldown: Duration,
    first_token_timeout: Duration,
    local_embeddings: Arc<LocalEmbeddings>,
}

impl FreeRotatorProvider {
    pub fn new(
        api_key: Option<String>,
        proxy_url: Option<String>,
        base_url_override: Option<String>,
        local_embeddings: Arc<LocalEmbeddings>,
    ) -> Result<Self, LlmError> {
        let entries = default_free_pool(base_url_override.as_deref());
        Self::from_entries(
            entries,
            api_key,
            proxy_url,
            local_embeddings,
            FREE_ROTATOR_COOLDOWN,
            FREE_ROTATOR_FIRST_TOKEN_TIMEOUT,
        )
    }

    pub fn from_entries(
        entries: Vec<FreePoolEntry>,
        api_key: Option<String>,
        proxy_url: Option<String>,
        local_embeddings: Arc<LocalEmbeddings>,
        cooldown: Duration,
        first_token_timeout: Duration,
    ) -> Result<Self, LlmError> {
        let mut providers: HashMap<String, Arc<dyn LlmProvider>> =
            HashMap::with_capacity(entries.len());
        for entry in &entries {
            let config = ProviderConfig {
                id: entry.id.clone(),
                name: entry.label.clone(),
                provider_type: ProviderType::OpenaiCompat,
                base_url: Some(entry.base_url.clone()),
                proxy_url: proxy_url.clone(),
                default_model: Some(entry.model.clone()),
                embedding_model: None,
                enabled: true,
                has_api_key: false,
            };
            let provider =
                OpenAiCompatProvider::new_with_optional_key(&config, api_key.clone(), false)?;
            providers.insert(entry.id.clone(), Arc::new(provider));
        }
        Ok(Self {
            entries,
            providers,
            cooldowns: DashMap::new(),
            cooldown,
            first_token_timeout,
            local_embeddings,
        })
    }

    pub fn entries(&self) -> &[FreePoolEntry] {
        &self.entries
    }

    pub fn cooldown(&self) -> Duration {
        self.cooldown
    }

    pub fn first_token_timeout(&self) -> Duration {
        self.first_token_timeout
    }

    pub fn candidates_for_role(&self, role: &AgentRole) -> Vec<&FreePoolEntry> {
        let capability = FreeModelCapability::for_role(role);
        let mut candidates: Vec<&FreePoolEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.capability == capability)
            .collect();
        if candidates.is_empty() {
            candidates = self.entries.iter().collect();
        }
        candidates.sort_by_key(|entry| entry.priority);
        candidates
    }

    pub fn mark_cooldown(&self, entry_id: &str) {
        self.mark_cooldown_at(entry_id, Instant::now());
    }

    pub fn mark_cooldown_at(&self, entry_id: &str, now: Instant) {
        self.cooldowns.insert(entry_id.to_string(), now);
    }

    pub fn is_on_cooldown(&self, entry_id: &str) -> bool {
        self.is_on_cooldown_at(entry_id, Instant::now())
    }

    pub fn is_on_cooldown_at(&self, entry_id: &str, now: Instant) -> bool {
        let Some(timestamp) = self.cooldowns.get(entry_id).map(|entry| *entry.value()) else {
            return false;
        };
        if now.saturating_duration_since(timestamp) >= self.cooldown {
            self.cooldowns.remove(entry_id);
            false
        } else {
            true
        }
    }

    pub fn cooldown_remaining(&self, entry_id: &str) -> Option<Duration> {
        let timestamp = self.cooldowns.get(entry_id).map(|entry| *entry.value())?;
        let elapsed = timestamp.elapsed();
        if elapsed >= self.cooldown {
            self.cooldowns.remove(entry_id);
            None
        } else {
            Some(self.cooldown - elapsed)
        }
    }

    pub fn clear_cooldowns(&self) {
        self.cooldowns.clear();
    }

    fn finalize_free_response(entry: &FreePoolEntry, mut response: LlmResponse) -> LlmResponse {
        response.provider_id = "free_rotator".to_string();
        response.model = entry.model.clone();
        let cost = estimate_cost("free_rotator", &entry.model, response.usage);
        response.estimated_cost_usd = cost.usd;
        response.estimated_cost_rub = cost.rub;
        response
    }

    async fn generate_text_inner(&self, req: &LlmRequest) -> Result<LlmResponse, LlmError> {
        let candidates = self.candidates_for_role(&req.role);
        let mut failures = Vec::new();
        for entry in candidates {
            if self.is_on_cooldown(&entry.id) {
                failures.push(format!("{} (cooldown)", entry.label));
                continue;
            }
            let Some(provider) = self.providers.get(&entry.id).cloned() else {
                failures.push(format!("{} (provider unavailable)", entry.label));
                continue;
            };
            let mut entry_req = req.clone();
            entry_req.model = Some(entry.model.clone());
            match provider.generate_text(entry_req).await {
                Ok(response) => {
                    return Ok(Self::finalize_free_response(entry, response));
                }
                Err(error) => {
                    if error.should_failover() {
                        self.mark_cooldown(&entry.id);
                        failures.push(format!("{}: {error}", entry.label));
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        Err(LlmError::RotatorExhausted(if failures.is_empty() {
            "no free models are configured for this role".to_string()
        } else {
            failures.join("; ")
        }))
    }

    async fn generate_json_inner(
        &self,
        req: &LlmRequest,
        json_schema: &Value,
    ) -> Result<Value, LlmError> {
        let candidates = self.candidates_for_role(&req.role);
        let mut failures = Vec::new();
        for entry in candidates {
            if self.is_on_cooldown(&entry.id) {
                failures.push(format!("{} (cooldown)", entry.label));
                continue;
            }
            let Some(provider) = self.providers.get(&entry.id).cloned() else {
                failures.push(format!("{} (provider unavailable)", entry.label));
                continue;
            };
            let mut entry_req = req.clone();
            entry_req.model = Some(entry.model.clone());
            match provider.generate_json(entry_req, json_schema.clone()).await {
                Ok(value) => return Ok(value),
                Err(error) => {
                    if error.should_failover() {
                        self.mark_cooldown(&entry.id);
                        failures.push(format!("{}: {error}", entry.label));
                        continue;
                    }
                    return Err(error);
                }
            }
        }
        Err(LlmError::RotatorExhausted(if failures.is_empty() {
            "no free models are configured for this role".to_string()
        } else {
            failures.join("; ")
        }))
    }
}

#[async_trait]
impl LlmProvider for FreeRotatorProvider {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
        self.generate_text_inner(&req).await
    }

    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError> {
        self.generate_json_inner(&req, &json_schema).await
    }

    async fn stream_text(
        &self,
        req: LlmRequest,
        on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<LlmResponse, LlmError> {
        let candidates = self.candidates_for_role(&req.role);
        let mut failures = Vec::new();

        'candidates: for entry in candidates {
            if self.is_on_cooldown(&entry.id) {
                failures.push(format!("{} (cooldown)", entry.label));
                continue;
            }
            let Some(provider) = self.providers.get(&entry.id).cloned() else {
                failures.push(format!("{} (provider unavailable)", entry.label));
                continue;
            };

            let mut entry_req = req.clone();
            entry_req.model = Some(entry.model.clone());
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<StreamEvent>();
            let tx_chunk = tx.clone();
            let task = tokio::spawn(async move {
                let callback = Box::new(move |chunk: String| {
                    let _ = tx_chunk.send(StreamEvent::Chunk(chunk));
                });
                let result = provider.stream_text(entry_req, callback).await;
                let _ = tx.send(StreamEvent::Done(result));
            });

            let mut got_first = false;
            let mut collected = String::new();

            loop {
                let next_event = if got_first {
                    rx.recv().await
                } else {
                    match tokio::time::timeout(self.first_token_timeout, rx.recv()).await {
                        Ok(event) => event,
                        Err(_) => {
                            task.abort();
                            self.mark_cooldown(&entry.id);
                            failures.push(format!(
                                "{}: first token timeout after {}ms",
                                entry.label,
                                self.first_token_timeout.as_millis()
                            ));
                            continue 'candidates;
                        }
                    }
                };

                match next_event {
                    Some(StreamEvent::Chunk(chunk)) => {
                        if !chunk.is_empty() {
                            got_first = true;
                            collected.push_str(&chunk);
                            on_chunk(chunk);
                        }
                    }
                    Some(StreamEvent::Done(Ok(mut response))) => {
                        if !got_first && !response.text.is_empty() {
                            collected.push_str(&response.text);
                            on_chunk(response.text.clone());
                        }
                        if response.text.is_empty() && !collected.is_empty() {
                            response.text = collected.clone();
                        }
                        return Ok(Self::finalize_free_response(entry, response));
                    }
                    Some(StreamEvent::Done(Err(error))) => {
                        if error.should_failover() {
                            self.mark_cooldown(&entry.id);
                            if got_first {
                                return Err(error);
                            }
                            failures.push(format!("{}: {error}", entry.label));
                            continue 'candidates;
                        }
                        return Err(error);
                    }
                    None => {
                        if got_first {
                            return Err(LlmError::Http(format!(
                                "stream from '{}' ended unexpectedly",
                                entry.label
                            )));
                        }
                        self.mark_cooldown(&entry.id);
                        failures.push(format!("{}: stream ended before first token", entry.label));
                        continue 'candidates;
                    }
                }
            }
        }

        Err(LlmError::RotatorExhausted(if failures.is_empty() {
            "no free models are configured for this role".to_string()
        } else {
            failures.join("; ")
        }))
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        self.local_embeddings.embed(&texts).await
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let started = Instant::now();
        let mut last_error: Option<LlmError> = None;
        for entry in &self.entries {
            let Some(provider) = self.providers.get(&entry.id).cloned() else {
                continue;
            };
            match provider.health_check().await {
                Ok(mut health) => {
                    let mut models: Vec<String> =
                        self.entries.iter().map(|item| item.model.clone()).collect();
                    models.sort_unstable();
                    models.dedup();
                    health.models = models;
                    health.latency_ms = started.elapsed().as_millis() as u64;
                    health.provider_id = Some("free_rotator".to_string());
                    health.model = Some(entry.model.clone());
                    health.message = format!(
                        "Free rotator reachable via {} ({} pooled models)",
                        entry.label,
                        health.models.len()
                    );
                    return Ok(health);
                }
                Err(error) => {
                    if error.should_failover() {
                        self.mark_cooldown(&entry.id);
                    }
                    last_error = Some(error);
                }
            }
        }
        match last_error {
            Some(error) => Err(error),
            None => Err(LlmError::RotatorExhausted(
                "no free models are configured".to_string(),
            )),
        }
    }
}

#[derive(Clone)]
struct RouterConfig {
    ai_mode: AiMode,
    providers: HashMap<String, ProviderConfig>,
    routes: HashMap<AgentRole, RoleRouteConfig>,
    single_provider_id: Option<String>,
    single_model: Option<String>,
    pii_shield_enabled: bool,
}

pub struct LlmRouter {
    secrets: SecretStore,
    local_embeddings: Arc<LocalEmbeddings>,
    local_provider: Arc<dyn LlmProvider>,
    config: RwLock<RouterConfig>,
    providers: RwLock<HashMap<String, Arc<dyn LlmProvider>>>,
    free_rotator: RwLock<Option<Arc<FreeRotatorProvider>>>,
}

impl LlmRouter {
    pub fn new(secrets: SecretStore) -> Self {
        let local_embeddings = Arc::new(LocalEmbeddings::new());
        let local_provider: Arc<dyn LlmProvider> =
            Arc::new(LocalEmbeddingsProvider::new(Arc::clone(&local_embeddings)));
        Self {
            secrets,
            local_embeddings,
            local_provider,
            config: RwLock::new(RouterConfig {
                ai_mode: AiMode::FreeStart,
                providers: HashMap::new(),
                routes: HashMap::new(),
                single_provider_id: None,
                single_model: None,
                pii_shield_enabled: true,
            }),
            providers: RwLock::new(HashMap::new()),
            free_rotator: RwLock::new(None),
        }
    }

    pub fn secrets(&self) -> &SecretStore {
        &self.secrets
    }

    pub fn local_embeddings(&self) -> &Arc<LocalEmbeddings> {
        &self.local_embeddings
    }

    pub fn apply_settings(&self, settings: &LlmSettings) -> Result<(), LlmError> {
        let providers = settings
            .providers
            .iter()
            .map(|provider| (provider.id.clone(), provider.clone()))
            .collect();
        let routes = settings
            .role_routes
            .iter()
            .map(|route| (route.role.clone(), route.clone()))
            .collect();
        let mut config = RouterConfig {
            ai_mode: settings.ai_mode.clone(),
            providers,
            routes,
            single_provider_id: settings.single_provider_id.clone(),
            single_model: settings.single_model.clone(),
            pii_shield_enabled: settings.pii_shield_enabled,
        };
        if is_free_rotator_active_config(&config) {
            config.pii_shield_enabled = true;
        }
        {
            let mut guard = self
                .config
                .write()
                .map_err(|_| LlmError::Io("router configuration lock poisoned".to_string()))?;
            *guard = config;
        }
        self.invalidate_caches()
    }

    pub fn invalidate_caches(&self) -> Result<(), LlmError> {
        {
            let mut cache = self
                .providers
                .write()
                .map_err(|_| LlmError::Io("provider cache lock poisoned".to_string()))?;
            cache.clear();
        }
        let mut rotator = self
            .free_rotator
            .write()
            .map_err(|_| LlmError::Io("free rotator cache lock poisoned".to_string()))?;
        *rotator = None;
        Ok(())
    }

    pub fn invalidate_provider(&self, provider_id: &str) -> Result<(), LlmError> {
        {
            let mut cache = self
                .providers
                .write()
                .map_err(|_| LlmError::Io("provider cache lock poisoned".to_string()))?;
            cache.remove(provider_id);
        }
        if provider_id == "free_rotator" {
            let mut rotator = self
                .free_rotator
                .write()
                .map_err(|_| LlmError::Io("free rotator cache lock poisoned".to_string()))?;
            *rotator = None;
        }
        Ok(())
    }

    fn snapshot(&self) -> Result<RouterConfig, LlmError> {
        self.config
            .read()
            .map(|guard| guard.clone())
            .map_err(|_| LlmError::Io("router configuration lock poisoned".to_string()))
    }

    pub fn is_free_rotator_active(&self) -> bool {
        match self.snapshot() {
            Ok(config) => is_free_rotator_active_config(&config),
            Err(_) => true,
        }
    }

    pub fn is_pii_shield_locked(&self) -> bool {
        self.is_free_rotator_active()
    }

    pub fn pii_shield_enabled(&self) -> bool {
        match self.snapshot() {
            Ok(config) => {
                if is_free_rotator_active_config(&config) {
                    true
                } else {
                    config.pii_shield_enabled
                }
            }
            Err(_) => true,
        }
    }

    async fn get_free_rotator(&self) -> Result<Arc<FreeRotatorProvider>, LlmError> {
        {
            let cached = self
                .free_rotator
                .read()
                .map_err(|_| LlmError::Io("free rotator cache lock poisoned".to_string()))?;
            if let Some(rotator) = cached.as_ref() {
                return Ok(Arc::clone(rotator));
            }
        }
        let config = self.snapshot()?;
        let provider_config = config.providers.get("free_rotator");
        let base_override = provider_config.and_then(|provider| provider.base_url.clone());
        let proxy_url = provider_config.and_then(|provider| provider.proxy_url.clone());
        let secrets = self.secrets.clone();
        let api_key = tokio::task::spawn_blocking(move || secrets.get_api_key("free_rotator"))
            .await
            .map_err(|error| LlmError::Io(format!("credential lookup task failed: {error}")))?
            .ok()
            .flatten();

        let rotator = Arc::new(FreeRotatorProvider::new(
            api_key,
            proxy_url,
            base_override,
            Arc::clone(&self.local_embeddings),
        )?);

        let mut slot = self
            .free_rotator
            .write()
            .map_err(|_| LlmError::Io("free rotator cache lock poisoned".to_string()))?;
        if let Some(existing) = slot.as_ref() {
            return Ok(Arc::clone(existing));
        }
        *slot = Some(Arc::clone(&rotator));
        Ok(rotator)
    }

    async fn get_provider(&self, provider_id: &str) -> Result<Arc<dyn LlmProvider>, LlmError> {
        if provider_id == "local" {
            return Ok(Arc::clone(&self.local_provider));
        }
        {
            let cache = self
                .providers
                .read()
                .map_err(|_| LlmError::Io("provider cache lock poisoned".to_string()))?;
            if let Some(provider) = cache.get(provider_id) {
                return Ok(Arc::clone(provider));
            }
        }
        let config = self.snapshot()?;
        let provider_config =
            config.providers.get(provider_id).cloned().ok_or_else(|| {
                LlmError::NotConfigured(format!("unknown provider '{provider_id}'"))
            })?;
        if !provider_config.enabled {
            return Err(LlmError::NotConfigured(format!(
                "provider '{provider_id}' is disabled"
            )));
        }
        if provider_config.provider_type == ProviderType::FreeRotator {
            let rotator = self.get_free_rotator().await?;
            return Ok(rotator);
        }

        let secrets = self.secrets.clone();
        let key_provider_id = provider_id.to_string();
        let key_result = tokio::task::spawn_blocking(move || secrets.get_api_key(&key_provider_id))
            .await
            .map_err(|error| LlmError::Io(format!("credential lookup task failed: {error}")))?;
        let api_key = match key_result {
            Ok(key) => key,
            Err(_) if is_local_provider(&provider_config) => None,
            Err(error) => return Err(error),
        };

        let provider: Arc<dyn LlmProvider> = match provider_config.provider_type {
            ProviderType::Gemini => Arc::new(GeminiProvider::new(&provider_config, api_key)?),
            ProviderType::Anthropic => Arc::new(AnthropicProvider::new(&provider_config, api_key)?),
            ProviderType::OpenaiCompat | ProviderType::Ollama => {
                Arc::new(OpenAiCompatProvider::new(&provider_config, api_key)?)
            }
            ProviderType::FreeRotator => {
                let rotator = self.get_free_rotator().await?;
                return Ok(rotator);
            }
        };

        let mut cache = self
            .providers
            .write()
            .map_err(|_| LlmError::Io("provider cache lock poisoned".to_string()))?;
        cache.insert(provider_id.to_string(), Arc::clone(&provider));
        Ok(provider)
    }

    async fn resolve_route(
        &self,
        req: LlmRequest,
    ) -> Result<(Arc<dyn LlmProvider>, LlmRequest), LlmError> {
        let config = self.snapshot()?;
        let role = req.role.clone();

        match config.ai_mode {
            AiMode::OfflineDemo => Err(LlmError::NotConfigured(
                "Offline Demo Sandbox is active; live AI providers are disabled".to_string(),
            )),
            AiMode::FreeStart => {
                if role == AgentRole::Embeddings {
                    return Ok((Arc::clone(&self.local_provider), req));
                }
                let rotator = self.get_free_rotator().await?;
                let mut request = req;
                request.model = None;
                Ok((rotator, request))
            }
            AiMode::SingleKey => {
                if role == AgentRole::Embeddings {
                    return Ok((Arc::clone(&self.local_provider), req));
                }
                let provider_id = config.single_provider_id.clone().ok_or_else(|| {
                    LlmError::NotConfigured(
                        "Single Key mode requires selecting a provider".to_string(),
                    )
                })?;
                let route_temperature = config
                    .routes
                    .get(&role)
                    .map(|route| route.temperature)
                    .unwrap_or(0.3);
                let mut request = req;
                if let Some(model) = config
                    .single_model
                    .clone()
                    .filter(|model| !model.trim().is_empty())
                {
                    request.model = Some(model);
                }
                if request.temperature.is_none() {
                    request.temperature = Some(route_temperature);
                }
                if provider_id == "local" {
                    return Ok((Arc::clone(&self.local_provider), request));
                }
                let provider = self.get_provider(&provider_id).await?;
                Ok((provider, request))
            }
            AiMode::RoleMatrix => {
                let route = config.routes.get(&role).cloned().ok_or_else(|| {
                    LlmError::NotConfigured(format!("no route configured for role {role:?}"))
                })?;
                let mut request = req;
                if !route.model_name.trim().is_empty() {
                    request.model = Some(route.model_name.clone());
                }
                if request.temperature.is_none() {
                    request.temperature = Some(route.temperature);
                }
                if route.provider_id == "local"
                    || (role == AgentRole::Embeddings && route.provider_id == "free_rotator")
                {
                    return Ok((Arc::clone(&self.local_provider), request));
                }
                if route.provider_id == "free_rotator" {
                    let rotator = self.get_free_rotator().await?;
                    return Ok((rotator, request));
                }
                let provider = self.get_provider(&route.provider_id).await?;
                Ok((provider, request))
            }
        }
    }
}

#[async_trait]
impl LlmProvider for LlmRouter {
    async fn generate_text(&self, req: LlmRequest) -> Result<LlmResponse, LlmError> {
        let (provider, request) = self.resolve_route(req).await?;
        provider.generate_text(request).await
    }

    async fn generate_json(&self, req: LlmRequest, json_schema: Value) -> Result<Value, LlmError> {
        let (provider, request) = self.resolve_route(req).await?;
        provider.generate_json(request, json_schema).await
    }

    async fn stream_text(
        &self,
        req: LlmRequest,
        on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<LlmResponse, LlmError> {
        let (provider, request) = self.resolve_route(req).await?;
        provider.stream_text(request, on_chunk).await
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        let config = self.snapshot()?;
        if config.ai_mode == AiMode::RoleMatrix {
            if let Some(route) = config.routes.get(&AgentRole::Embeddings) {
                if !route.provider_id.trim().is_empty()
                    && route.provider_id != "local"
                    && route.provider_id != "free_rotator"
                {
                    let provider = self.get_provider(&route.provider_id).await?;
                    return provider.embed(texts).await;
                }
            }
        }
        self.local_embeddings.embed(&texts).await
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let config = self.snapshot()?;
        match config.ai_mode {
            AiMode::OfflineDemo => Ok(HealthStatus {
                ok: true,
                latency_ms: 0,
                models: vec!["offline-demo".to_string()],
                message: "Offline Demo Sandbox is active".to_string(),
                provider_id: Some("offline_demo".to_string()),
                model: None,
            }),
            AiMode::FreeStart => {
                let rotator = self.get_free_rotator().await?;
                rotator.health_check().await
            }
            AiMode::SingleKey | AiMode::RoleMatrix => {
                let provider_id = config
                    .single_provider_id
                    .clone()
                    .or_else(|| {
                        config
                            .providers
                            .values()
                            .find(|provider| {
                                provider.enabled
                                    && provider.provider_type != ProviderType::FreeRotator
                            })
                            .map(|provider| provider.id.clone())
                    })
                    .or_else(|| {
                        config
                            .providers
                            .values()
                            .find(|provider| provider.enabled)
                            .map(|provider| provider.id.clone())
                    })
                    .ok_or_else(|| LlmError::NotConfigured("no provider configured".to_string()))?;
                if provider_id == "local" {
                    return self.local_provider.health_check().await;
                }
                if provider_id == "free_rotator" {
                    let rotator = self.get_free_rotator().await?;
                    return rotator.health_check().await;
                }
                let provider = self.get_provider(&provider_id).await?;
                provider.health_check().await
            }
        }
    }
}

fn is_free_rotator_active_config(config: &RouterConfig) -> bool {
    match config.ai_mode {
        AiMode::FreeStart => true,
        AiMode::SingleKey => config.single_provider_id.as_deref() == Some("free_rotator"),
        AiMode::RoleMatrix => config
            .routes
            .values()
            .any(|route| route.provider_id == "free_rotator"),
        AiMode::OfflineDemo => false,
    }
}

fn is_local_provider(config: &ProviderConfig) -> bool {
    if config.provider_type == ProviderType::Ollama {
        return true;
    }
    let lower = config.id.to_ascii_lowercase();
    if lower == "ollama" || lower == "lmstudio" || lower == "lm_studio" {
        return true;
    }
    config
        .base_url
        .as_deref()
        .map(|url| {
            let lower = url.to_ascii_lowercase();
            lower.contains("localhost") || lower.contains("127.0.0.1") || lower.contains("[::1]")
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use crate::llm::embeddings::{HashEmbeddingBackend, LocalEmbeddingBackend};
    use crate::llm::{build_response, TokenUsage};

    #[derive(Clone, Copy)]
    enum MockBehavior {
        Success,
        FailRateLimit,
        FailBadGateway,
        FailServiceUnavailable,
        StreamDelay(Duration),
    }

    struct MockProvider {
        calls: AtomicUsize,
        behavior: MockBehavior,
    }

    impl MockProvider {
        fn new(behavior: MockBehavior) -> Arc<Self> {
            Arc::new(Self {
                calls: AtomicUsize::new(0),
                behavior,
            })
        }

        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }

        fn fail(&self) -> Result<LlmResponse, LlmError> {
            match self.behavior {
                MockBehavior::FailRateLimit => Err(LlmError::RateLimited {
                    message: "429 too many requests".to_string(),
                    retry_after_secs: Some(1),
                }),
                MockBehavior::FailBadGateway => Err(LlmError::Api {
                    status: 502,
                    message: "bad gateway".to_string(),
                    retry_after_secs: None,
                }),
                MockBehavior::FailServiceUnavailable => Err(LlmError::Api {
                    status: 503,
                    message: "service unavailable".to_string(),
                    retry_after_secs: None,
                }),
                _ => Ok(build_response(
                    "mock",
                    "mock-model",
                    "ok".to_string(),
                    TokenUsage::new(1, 1),
                    Some("stop".to_string()),
                    Vec::new(),
                )),
            }
        }
    }

    #[async_trait]
    impl LlmProvider for MockProvider {
        async fn generate_text(&self, _req: LlmRequest) -> Result<LlmResponse, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.fail()
        }

        async fn generate_json(
            &self,
            _req: LlmRequest,
            _json_schema: Value,
        ) -> Result<Value, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match self.fail() {
                Ok(_) => Ok(serde_json::json!({"ok": true})),
                Err(error) => Err(error),
            }
        }

        async fn stream_text(
            &self,
            _req: LlmRequest,
            on_chunk: Box<dyn Fn(String) + Send>,
        ) -> Result<LlmResponse, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            match self.behavior {
                MockBehavior::StreamDelay(delay) => {
                    tokio::time::sleep(delay).await;
                    on_chunk("late".to_string());
                    Ok(build_response(
                        "mock",
                        "mock-model",
                        "late".to_string(),
                        TokenUsage::new(1, 1),
                        Some("stop".to_string()),
                        Vec::new(),
                    ))
                }
                MockBehavior::Success => {
                    on_chunk("hi".to_string());
                    Ok(build_response(
                        "mock",
                        "mock-model",
                        "hi".to_string(),
                        TokenUsage::new(1, 1),
                        Some("stop".to_string()),
                        Vec::new(),
                    ))
                }
                _ => Err(LlmError::RateLimited {
                    message: "429 too many requests".to_string(),
                    retry_after_secs: Some(1),
                }),
            }
        }

        async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
            let backend = HashEmbeddingBackend::new();
            backend.embed_sync(&texts)
        }

        async fn health_check(&self) -> Result<HealthStatus, LlmError> {
            Ok(HealthStatus {
                ok: true,
                latency_ms: 1,
                models: vec!["mock-model".to_string()],
                message: "ok".to_string(),
                provider_id: Some("mock".to_string()),
                model: Some("mock-model".to_string()),
            })
        }
    }

    fn entry(id: &str, model: &str, priority: u32) -> FreePoolEntry {
        FreePoolEntry {
            id: id.to_string(),
            label: id.to_string(),
            base_url: "https://example.invalid/v1".to_string(),
            model: model.to_string(),
            capability: FreeModelCapability::Reasoning,
            priority,
        }
    }

    fn build_rotator(
        entries: Vec<FreePoolEntry>,
        providers: Vec<Arc<MockProvider>>,
        cooldown: Duration,
        first_token_timeout: Duration,
    ) -> FreeRotatorProvider {
        let mut provider_map: HashMap<String, Arc<dyn LlmProvider>> = HashMap::new();
        for (entry, provider) in entries.iter().zip(providers) {
            provider_map.insert(entry.id.clone(), provider);
        }
        FreeRotatorProvider {
            entries,
            providers: provider_map,
            cooldowns: DashMap::new(),
            cooldown,
            first_token_timeout,
            local_embeddings: Arc::new(LocalEmbeddings::new()),
        }
    }

    fn request() -> LlmRequest {
        LlmRequest::new(
            AgentRole::Executor,
            vec![crate::llm::ChatMessage::user("draft a letter")],
        )
    }

    #[tokio::test]
    async fn failover_on_429_marks_cooldown_and_skips_on_next_call() -> Result<(), LlmError> {
        let first = MockProvider::new(MockBehavior::FailRateLimit);
        let second = MockProvider::new(MockBehavior::Success);
        let rotator = build_rotator(
            vec![
                entry("reason-1", "model-1", 1),
                entry("reason-2", "model-2", 2),
            ],
            vec![Arc::clone(&first), Arc::clone(&second)],
            FREE_ROTATOR_COOLDOWN,
            FREE_ROTATOR_FIRST_TOKEN_TIMEOUT,
        );

        let response = rotator.generate_text(request()).await?;
        assert_eq!(response.text, "ok");
        assert_eq!(response.provider_id, "free_rotator");
        assert_eq!(response.model, "model-2");
        assert_eq!(first.calls(), 1);
        assert_eq!(second.calls(), 1);
        assert!(rotator.is_on_cooldown("reason-1"));
        assert!(!rotator.is_on_cooldown("reason-2"));

        let second_response = rotator.generate_text(request()).await?;
        assert_eq!(second_response.model, "model-2");
        assert_eq!(first.calls(), 1);
        assert_eq!(second.calls(), 2);
        Ok(())
    }

    #[tokio::test]
    async fn failover_on_502_and_503_reaches_healthy_model() -> Result<(), LlmError> {
        let first = MockProvider::new(MockBehavior::FailBadGateway);
        let second = MockProvider::new(MockBehavior::FailServiceUnavailable);
        let third = MockProvider::new(MockBehavior::Success);
        let rotator = build_rotator(
            vec![
                entry("reason-1", "model-1", 1),
                entry("reason-2", "model-2", 2),
                entry("reason-3", "model-3", 3),
            ],
            vec![Arc::clone(&first), Arc::clone(&second), Arc::clone(&third)],
            FREE_ROTATOR_COOLDOWN,
            FREE_ROTATOR_FIRST_TOKEN_TIMEOUT,
        );

        let response = rotator.generate_text(request()).await?;
        assert_eq!(response.model, "model-3");
        assert_eq!(first.calls(), 1);
        assert_eq!(second.calls(), 1);
        assert_eq!(third.calls(), 1);
        assert!(rotator.is_on_cooldown("reason-1"));
        assert!(rotator.is_on_cooldown("reason-2"));
        assert!(!rotator.is_on_cooldown("reason-3"));
        Ok(())
    }

    #[test]
    fn cooldown_expires_after_five_minutes() {
        let rotator = build_rotator(
            vec![entry("reason-1", "model-1", 1)],
            vec![MockProvider::new(MockBehavior::Success)],
            FREE_ROTATOR_COOLDOWN,
            FREE_ROTATOR_FIRST_TOKEN_TIMEOUT,
        );
        assert_eq!(rotator.cooldown(), Duration::from_secs(300));

        let now = Instant::now();
        let recent = now.checked_sub(Duration::from_secs(299)).unwrap_or(now);
        rotator.mark_cooldown_at("reason-1", recent);
        assert!(rotator.is_on_cooldown_at("reason-1", now));

        let expired = now.checked_sub(Duration::from_secs(301)).unwrap_or(now);
        rotator.mark_cooldown_at("reason-1", expired);
        assert!(!rotator.is_on_cooldown_at("reason-1", now));
    }

    #[tokio::test]
    async fn first_token_timeout_fails_over_without_surfacing_error() -> Result<(), LlmError> {
        let slow = MockProvider::new(MockBehavior::StreamDelay(Duration::from_millis(250)));
        let healthy = MockProvider::new(MockBehavior::Success);
        let rotator = build_rotator(
            vec![
                entry("reason-1", "model-1", 1),
                entry("reason-2", "model-2", 2),
            ],
            vec![Arc::clone(&slow), Arc::clone(&healthy)],
            FREE_ROTATOR_COOLDOWN,
            Duration::from_millis(40),
        );

        let chunks = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = Arc::clone(&chunks);
        let response = rotator
            .stream_text(
                request(),
                Box::new(move |chunk| {
                    if let Ok(mut guard) = sink.lock() {
                        guard.push(chunk);
                    }
                }),
            )
            .await?;
        assert_eq!(response.text, "hi");
        assert_eq!(response.model, "model-2");
        assert_eq!(slow.calls(), 1);
        assert_eq!(healthy.calls(), 1);
        assert!(rotator.is_on_cooldown("reason-1"));
        let received = chunks.lock().map(|guard| guard.clone()).unwrap_or_default();
        assert_eq!(received, vec!["hi".to_string()]);
        Ok(())
    }

    #[test]
    fn free_rotator_mode_locks_pii_shield() -> Result<(), LlmError> {
        let router = LlmRouter::new(SecretStore::new());
        let settings = LlmSettings {
            ai_mode: AiMode::FreeStart,
            providers: Vec::new(),
            role_routes: Vec::new(),
            onboarding: Default::default(),
            pii_shield_enabled: false,
            pii_shield_locked: false,
            single_provider_id: None,
            single_model: None,
        };
        router.apply_settings(&settings)?;
        assert!(router.is_pii_shield_locked());
        assert!(router.pii_shield_enabled());

        let paid_settings = LlmSettings {
            ai_mode: AiMode::RoleMatrix,
            providers: Vec::new(),
            role_routes: vec![RoleRouteConfig {
                role: AgentRole::Executor,
                provider_id: "gemini".to_string(),
                model_name: "gemini-2.0-flash".to_string(),
                temperature: 0.3,
            }],
            onboarding: Default::default(),
            pii_shield_enabled: false,
            pii_shield_locked: false,
            single_provider_id: None,
            single_model: None,
        };
        router.apply_settings(&paid_settings)?;
        assert!(!router.is_pii_shield_locked());
        Ok(())
    }
}
