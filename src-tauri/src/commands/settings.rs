use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

use crate::db::DbState;
use crate::error::AppError;
use crate::llm::anthropic::AnthropicProvider;
use crate::llm::embeddings::LocalEmbeddingsProvider;
use crate::llm::gemini::GeminiProvider;
use crate::llm::openai_compat::OpenAiCompatProvider;
use crate::llm::router::{FreeRotatorProvider, LlmRouter};
use crate::llm::{validate_base_url, validate_proxy_url, LlmError, LlmProvider};
use crate::models::{
    AgentRole, AiMode, ConnectionTestResult, LlmSettings, OnboardingState, ProviderConfig,
    ProviderType, RoleRouteConfig, WorkspaceFolderResult,
};

const SETTINGS_KEY: &str = "llm.settings";
const ROUTES_KEY: &str = "llm.role_routes";
const ONBOARDING_KEY: &str = "onboarding.state";

#[derive(Clone)]
pub struct LlmState {
    pub router: Arc<LlmRouter>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
struct PersistedSettings {
    ai_mode: AiMode,
    providers: Vec<ProviderConfig>,
    pii_shield_enabled: bool,
    #[serde(default)]
    single_provider_id: Option<String>,
    #[serde(default)]
    single_model: Option<String>,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        Self {
            ai_mode: AiMode::FreeStart,
            providers: default_providers(),
            pii_shield_enabled: true,
            single_provider_id: None,
            single_model: None,
        }
    }
}

pub fn default_providers() -> Vec<ProviderConfig> {
    vec![
        ProviderConfig {
            id: "free_rotator".to_string(),
            name: "Free Start Rotator".to_string(),
            provider_type: ProviderType::FreeRotator,
            base_url: None,
            proxy_url: None,
            default_model: None,
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "gemini".to_string(),
            name: "Google Gemini".to_string(),
            provider_type: ProviderType::Gemini,
            base_url: Some("https://generativelanguage.googleapis.com".to_string()),
            proxy_url: None,
            default_model: Some("gemini-2.0-flash".to_string()),
            embedding_model: Some("text-embedding-004".to_string()),
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "anthropic".to_string(),
            name: "Anthropic Claude".to_string(),
            provider_type: ProviderType::Anthropic,
            base_url: Some("https://api.anthropic.com".to_string()),
            proxy_url: None,
            default_model: Some("claude-3-5-haiku-latest".to_string()),
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "openrouter".to_string(),
            name: "OpenRouter".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("https://openrouter.ai/api/v1".to_string()),
            proxy_url: None,
            default_model: Some("deepseek/deepseek-chat-v3-0324:free".to_string()),
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "openai".to_string(),
            name: "OpenAI".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("https://api.openai.com/v1".to_string()),
            proxy_url: None,
            default_model: Some("gpt-4o-mini".to_string()),
            embedding_model: Some("text-embedding-3-small".to_string()),
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "deepseek".to_string(),
            name: "DeepSeek".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("https://api.deepseek.com/v1".to_string()),
            proxy_url: None,
            default_model: Some("deepseek-chat".to_string()),
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "glm".to_string(),
            name: "GLM (Zhipu)".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("https://open.bigmodel.cn/api/paas/v4".to_string()),
            proxy_url: None,
            default_model: Some("glm-4-flash".to_string()),
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "groq".to_string(),
            name: "Groq".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("https://api.groq.com/openai/v1".to_string()),
            proxy_url: None,
            default_model: Some("llama-3.3-70b-versatile".to_string()),
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "ollama".to_string(),
            name: "Ollama (Local)".to_string(),
            provider_type: ProviderType::Ollama,
            base_url: Some("http://localhost:11434/v1".to_string()),
            proxy_url: None,
            default_model: Some("llama3.1:8b".to_string()),
            embedding_model: Some("nomic-embed-text".to_string()),
            enabled: true,
            has_api_key: false,
        },
        ProviderConfig {
            id: "lmstudio".to_string(),
            name: "LM Studio (Local)".to_string(),
            provider_type: ProviderType::OpenaiCompat,
            base_url: Some("http://localhost:1234/v1".to_string()),
            proxy_url: None,
            default_model: Some("local-model".to_string()),
            embedding_model: Some("text-embedding-nomic-embed-text-v1.5".to_string()),
            enabled: true,
            has_api_key: false,
        },
    ]
}

pub fn default_role_routes() -> Vec<RoleRouteConfig> {
    vec![
        RoleRouteConfig {
            role: AgentRole::Triage,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.2,
        },
        RoleRouteConfig {
            role: AgentRole::Embeddings,
            provider_id: "local".to_string(),
            model_name: "multilingual-e5-small-local".to_string(),
            temperature: 0.0,
        },
        RoleRouteConfig {
            role: AgentRole::Executor,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.4,
        },
        RoleRouteConfig {
            role: AgentRole::Judge,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.0,
        },
        RoleRouteConfig {
            role: AgentRole::Stylizer,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.5,
        },
        RoleRouteConfig {
            role: AgentRole::InlineEdit,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.3,
        },
        RoleRouteConfig {
            role: AgentRole::Prosecutor,
            provider_id: "free_rotator".to_string(),
            model_name: String::new(),
            temperature: 0.3,
        },
    ]
}

fn load_persisted(db: &DbState) -> Result<PersistedSettings, AppError> {
    match db.get_config(SETTINGS_KEY)? {
        Some(raw) => Ok(serde_json::from_str::<PersistedSettings>(&raw)
            .unwrap_or_else(|_| PersistedSettings::default())),
        None => Ok(PersistedSettings::default()),
    }
}

fn load_role_routes(db: &DbState) -> Result<Vec<RoleRouteConfig>, AppError> {
    let stored: Option<Vec<RoleRouteConfig>> = match db.get_config(ROUTES_KEY)? {
        Some(raw) => serde_json::from_str::<Vec<RoleRouteConfig>>(&raw).ok(),
        None => None,
    };
    let stored = stored.unwrap_or_default();
    let mut merged = default_role_routes();
    for route in stored {
        if let Some(existing) = merged.iter_mut().find(|item| item.role == route.role) {
            *existing = route;
        }
    }
    Ok(merged)
}

fn load_onboarding(db: &DbState) -> Result<OnboardingState, AppError> {
    match db.get_config(ONBOARDING_KEY)? {
        Some(raw) => Ok(serde_json::from_str::<OnboardingState>(&raw)
            .unwrap_or_else(|_| OnboardingState::default())),
        None => Ok(OnboardingState::default()),
    }
}

fn persist_persisted(db: &DbState, persisted: &PersistedSettings) -> Result<(), AppError> {
    let mut sanitized = persisted.clone();
    for provider in &mut sanitized.providers {
        provider.has_api_key = false;
    }
    let raw = serde_json::to_string(&sanitized)
        .map_err(|error| AppError::Settings(format!("failed to serialize settings: {error}")))?;
    db.set_config(SETTINGS_KEY, &raw)?;
    Ok(())
}

fn persist_routes(db: &DbState, routes: &[RoleRouteConfig]) -> Result<(), AppError> {
    let raw = serde_json::to_string(routes)
        .map_err(|error| AppError::Settings(format!("failed to serialize role routes: {error}")))?;
    db.set_config(ROUTES_KEY, &raw)?;
    Ok(())
}

fn persist_onboarding(db: &DbState, onboarding: &OnboardingState) -> Result<(), AppError> {
    let raw = serde_json::to_string(onboarding).map_err(|error| {
        AppError::Settings(format!("failed to serialize onboarding state: {error}"))
    })?;
    db.set_config(ONBOARDING_KEY, &raw)?;
    Ok(())
}

fn settings_from_persisted(
    db: &DbState,
    router: &LlmRouter,
    persisted: PersistedSettings,
    include_key_status: bool,
) -> Result<LlmSettings, AppError> {
    let role_routes = load_role_routes(db)?;
    let onboarding = load_onboarding(db)?;
    let mut providers = persisted.providers;
    if include_key_status {
        for provider in &mut providers {
            provider.has_api_key = router.secrets().has_api_key(&provider.id);
        }
    } else {
        for provider in &mut providers {
            provider.has_api_key = false;
        }
    }
    let mut settings = LlmSettings {
        ai_mode: persisted.ai_mode,
        providers,
        role_routes,
        onboarding,
        pii_shield_enabled: persisted.pii_shield_enabled,
        pii_shield_locked: false,
        single_provider_id: persisted.single_provider_id,
        single_model: persisted.single_model,
    };
    router.apply_settings(&settings).map_err(AppError::from)?;
    let locked = router.is_pii_shield_locked();
    settings.pii_shield_locked = locked;
    if locked {
        settings.pii_shield_enabled = true;
    }
    Ok(settings)
}

fn load_settings_inner(
    db: &DbState,
    router: &LlmRouter,
    include_key_status: bool,
) -> Result<LlmSettings, AppError> {
    let persisted = load_persisted(db)?;
    settings_from_persisted(db, router, persisted, include_key_status)
}

pub fn bootstrap_router(db: &DbState, router: &LlmRouter) -> Result<(), AppError> {
    let persisted = load_persisted(db)?;
    let _ = settings_from_persisted(db, router, persisted, false)?;
    Ok(())
}

#[tauri::command]
pub async fn get_llm_settings(
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || load_settings_inner(&db, &router, true))
        .await
        .map_err(|error| AppError::Task(format!("settings load task failed: {error}")))?
}

#[tauri::command]
pub async fn save_provider_config(
    config: ProviderConfig,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let mut config = config;
        config.id = config.id.trim().to_string();
        config.name = config.name.trim().to_string();
        if config.id.is_empty() {
            return Err(AppError::Settings(
                "Provider id cannot be empty".to_string(),
            ));
        }
        if config.name.is_empty() {
            config.name = config.id.clone();
        }
        if let Some(base_url) = config
            .base_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            validate_base_url(base_url, &config.id).map_err(AppError::from)?;
            config.base_url = Some(base_url.trim_end_matches('/').to_string());
        } else {
            config.base_url = None;
        }
        if let Some(proxy_url) = config
            .proxy_url
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            validate_proxy_url(proxy_url).map_err(AppError::from)?;
            config.proxy_url = Some(proxy_url.to_string());
        } else {
            config.proxy_url = None;
        }
        config.default_model = config
            .default_model
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty());
        config.embedding_model = config
            .embedding_model
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty());
        config.has_api_key = false;

        let mut persisted = load_persisted(&db)?;
        if let Some(existing) = persisted
            .providers
            .iter_mut()
            .find(|provider| provider.id == config.id)
        {
            *existing = config;
        } else {
            persisted.providers.push(config);
        }
        persist_persisted(&db, &persisted)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("provider save task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_provider_config(
    provider_id: String,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let provider_id = provider_id.trim().to_string();
        let mut persisted = load_persisted(&db)?;
        persisted
            .providers
            .retain(|provider| provider.id != provider_id);
        if persisted.single_provider_id.as_deref() == Some(provider_id.as_str()) {
            persisted.single_provider_id = None;
            persisted.single_model = None;
        }
        persist_persisted(&db, &persisted)?;
        let _ = router.secrets().delete_api_key(&provider_id);
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("provider delete task failed: {error}")))?
}

#[tauri::command]
pub async fn save_api_key(
    provider_id: String,
    api_key: String,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let provider_id = provider_id.trim().to_string();
        let persisted = load_persisted(&db)?;
        if !persisted
            .providers
            .iter()
            .any(|provider| provider.id == provider_id)
        {
            return Err(AppError::Settings(format!(
                "provider '{provider_id}' does not exist"
            )));
        }
        router
            .secrets()
            .save_api_key(&provider_id, &api_key)
            .map_err(AppError::from)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("API key save task failed: {error}")))?
}

#[tauri::command]
pub async fn delete_api_key(
    provider_id: String,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let provider_id = provider_id.trim().to_string();
        router
            .secrets()
            .delete_api_key(&provider_id)
            .map_err(AppError::from)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("API key delete task failed: {error}")))?
}

#[tauri::command]
pub async fn save_role_routes(
    routes: Vec<RoleRouteConfig>,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let mut merged = default_role_routes();
        for route in routes {
            if !route.temperature.is_finite() {
                return Err(AppError::Settings(format!(
                    "temperature for role {:?} must be a finite number",
                    route.role
                )));
            }
            if route.provider_id.trim().is_empty() {
                return Err(AppError::Settings(format!(
                    "provider id for role {:?} cannot be empty",
                    route.role
                )));
            }
            if let Some(existing) = merged.iter_mut().find(|item| item.role == route.role) {
                *existing = route;
            }
        }
        persist_routes(&db, &merged)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("role routes save task failed: {error}")))?
}

#[tauri::command]
pub async fn set_ai_mode(
    mode: AiMode,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let mut persisted = load_persisted(&db)?;
        persisted.ai_mode = mode.clone();
        if mode == AiMode::FreeStart {
            persisted.pii_shield_enabled = true;
        }
        persist_persisted(&db, &persisted)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("AI mode update task failed: {error}")))?
}

#[tauri::command]
pub async fn set_single_key_selection(
    provider_id: Option<String>,
    model: Option<String>,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let mut persisted = load_persisted(&db)?;
        persisted.single_provider_id = provider_id
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        persisted.single_model = model
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if persisted.single_provider_id.as_deref() == Some("free_rotator") {
            persisted.pii_shield_enabled = true;
        }
        persist_persisted(&db, &persisted)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("single-key selection task failed: {error}")))?
}

#[tauri::command]
pub async fn set_pii_shield_enabled(
    enabled: bool,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let active = load_settings_inner(&db, &router, false)?;
        if !enabled && active.pii_shield_locked {
            return Err(AppError::Settings(
                "PII Shield is locked ON while the Free Rotator is active".to_string(),
            ));
        }
        let mut persisted = load_persisted(&db)?;
        persisted.pii_shield_enabled = enabled;
        persist_persisted(&db, &persisted)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("PII Shield update task failed: {error}")))?
}

#[tauri::command]
pub async fn save_onboarding_state(
    onboarding: OnboardingState,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<LlmSettings, AppError> {
    let db = state.inner().clone();
    let router = Arc::clone(&llm.router);
    tokio::task::spawn_blocking(move || {
        let mut onboarding = onboarding;
        if onboarding.offline_demo || onboarding.ai_mode == AiMode::OfflineDemo {
            onboarding.ai_mode = AiMode::OfflineDemo;
            onboarding.offline_demo = true;
        }
        if onboarding.completed && onboarding.completed_at.is_none() {
            onboarding.completed_at = Some(Utc::now().to_rfc3339());
        }
        persist_onboarding(&db, &onboarding)?;

        let mut persisted = load_persisted(&db)?;
        persisted.ai_mode = onboarding.ai_mode.clone();
        if persisted.ai_mode == AiMode::FreeStart {
            persisted.pii_shield_enabled = true;
        }
        persist_persisted(&db, &persisted)?;
        load_settings_inner(&db, &router, true)
    })
    .await
    .map_err(|error| AppError::Task(format!("onboarding save task failed: {error}")))?
}

#[tauri::command]
pub fn initialize_workspace_folder(
    app: AppHandle,
    requested_path: Option<String>,
) -> Result<WorkspaceFolderResult, AppError> {
    let requested = requested_path
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let path: PathBuf = match requested {
        Some(raw) => PathBuf::from(raw),
        None => {
            let base = app
                .path()
                .document_dir()
                .or_else(|_| app.path().home_dir())
                .map_err(|error| {
                    AppError::AppDataDir(format!(
                        "failed to resolve a default workspace directory: {error}"
                    ))
                })?;
            base.join("Verdict Desk").join("My Cases")
        }
    };
    let existed = path.exists();
    std::fs::create_dir_all(&path)?;
    Ok(WorkspaceFolderResult {
        path: path.to_string_lossy().into_owned(),
        created: !existed,
    })
}

#[tauri::command]
pub async fn test_provider_connection(
    provider_id: String,
    base_url: Option<String>,
    proxy_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    provider_type: Option<ProviderType>,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<ConnectionTestResult, AppError> {
    let provider_id = provider_id.trim().to_string();
    if provider_id.is_empty() {
        return Err(AppError::Settings(
            "Provider id cannot be empty".to_string(),
        ));
    }

    let db = state.inner().clone();
    let lookup_id = provider_id.clone();
    let stored =
        tokio::task::spawn_blocking(move || -> Result<Option<ProviderConfig>, AppError> {
            let persisted = load_persisted(&db)?;
            Ok(persisted
                .providers
                .into_iter()
                .find(|provider| provider.id == lookup_id))
        })
        .await
        .map_err(|error| AppError::Task(format!("provider lookup task failed: {error}")))??;

    let mut config = stored
        .or_else(|| {
            default_providers()
                .into_iter()
                .find(|provider| provider.id == provider_id)
        })
        .unwrap_or_else(|| ProviderConfig {
            id: provider_id.clone(),
            name: provider_id.clone(),
            provider_type: provider_type.clone().unwrap_or(ProviderType::OpenaiCompat),
            base_url: None,
            proxy_url: None,
            default_model: None,
            embedding_model: None,
            enabled: true,
            has_api_key: false,
        });

    if let Some(kind) = provider_type {
        config.provider_type = kind;
    }
    if let Some(value) = base_url {
        let trimmed = value.trim().trim_end_matches('/').to_string();
        config.base_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(value) = proxy_url {
        let trimmed = value.trim().to_string();
        config.proxy_url = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }
    if let Some(value) = model {
        let trimmed = value.trim().to_string();
        config.default_model = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        };
    }

    let started = Instant::now();
    let key_override = api_key
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let effective_key = match key_override {
        Some(key) => Some(key),
        None => {
            let secrets = llm.router.secrets().clone();
            let key_id = provider_id.clone();
            tokio::task::spawn_blocking(move || secrets.get_api_key(&key_id))
                .await
                .map_err(|error| AppError::Task(format!("credential lookup task failed: {error}")))?
                .ok()
                .flatten()
        }
    };

    let provider_result: Result<Arc<dyn LlmProvider>, LlmError> = if provider_id == "local" {
        Ok(as_dyn_provider(LocalEmbeddingsProvider::new(Arc::clone(
            llm.router.local_embeddings(),
        ))))
    } else if provider_id == "free_rotator" || config.provider_type == ProviderType::FreeRotator {
        FreeRotatorProvider::new(
            effective_key,
            config.proxy_url.clone(),
            config.base_url.clone(),
            Arc::clone(llm.router.local_embeddings()),
        )
        .map(as_dyn_provider)
    } else {
        match config.provider_type {
            ProviderType::Gemini => {
                GeminiProvider::new(&config, effective_key).map(as_dyn_provider)
            }
            ProviderType::Anthropic => {
                AnthropicProvider::new(&config, effective_key).map(as_dyn_provider)
            }
            ProviderType::OpenaiCompat | ProviderType::Ollama => {
                OpenAiCompatProvider::new(&config, effective_key).map(as_dyn_provider)
            }
            ProviderType::FreeRotator => FreeRotatorProvider::new(
                effective_key,
                config.proxy_url.clone(),
                config.base_url.clone(),
                Arc::clone(llm.router.local_embeddings()),
            )
            .map(as_dyn_provider),
        }
    };

    let result = match provider_result {
        Ok(provider) => match provider.health_check().await {
            Ok(health) => ConnectionTestResult {
                provider_id: provider_id.clone(),
                ok: health.ok,
                latency_ms: health.latency_ms,
                models: health.models,
                message: health.message,
            },
            Err(error) => ConnectionTestResult {
                provider_id: provider_id.clone(),
                ok: false,
                latency_ms: started.elapsed().as_millis() as u64,
                models: Vec::new(),
                message: error.to_string(),
            },
        },
        Err(error) => ConnectionTestResult {
            provider_id: provider_id.clone(),
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            models: Vec::new(),
            message: error.to_string(),
        },
    };

    Ok(result)
}

fn as_dyn_provider<T: LlmProvider + 'static>(provider: T) -> Arc<dyn LlmProvider> {
    Arc::new(provider)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_routes_cover_every_role() {
        let routes = default_role_routes();
        for role in [
            AgentRole::Triage,
            AgentRole::Embeddings,
            AgentRole::Executor,
            AgentRole::Judge,
            AgentRole::Stylizer,
            AgentRole::InlineEdit,
            AgentRole::Prosecutor,
        ] {
            assert!(
                routes.iter().any(|route| route.role == role),
                "missing route for {role:?}"
            );
        }
    }

    #[test]
    fn default_providers_include_required_adapters() {
        let providers = default_providers();
        for id in [
            "free_rotator",
            "gemini",
            "anthropic",
            "openrouter",
            "deepseek",
            "glm",
            "groq",
            "ollama",
            "lmstudio",
        ] {
            assert!(
                providers.iter().any(|provider| provider.id == id),
                "missing provider {id}"
            );
        }
    }
}
