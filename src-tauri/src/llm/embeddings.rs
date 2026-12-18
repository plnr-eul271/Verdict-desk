use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::Value;
use tokio::sync::Mutex;

use super::{HealthStatus, LlmError, LlmProvider, LlmRequest, LlmResponse};

pub const EMBEDDING_DIMENSIONS: usize = 384;
pub const LOCAL_EMBEDDING_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

pub trait LocalEmbeddingBackend: Send + Sync {
    fn name(&self) -> &str;
    fn dimensions(&self) -> usize;
    fn embed_sync(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, LlmError>;
}

pub type EmbeddingModelLoader =
    Arc<dyn Fn() -> Result<Arc<dyn LocalEmbeddingBackend>, LlmError> + Send + Sync>;

#[derive(Clone, Debug)]
pub struct HashEmbeddingBackend {
    dimensions: usize,
}

impl Default for HashEmbeddingBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl HashEmbeddingBackend {
    pub fn new() -> Self {
        Self {
            dimensions: EMBEDDING_DIMENSIONS,
        }
    }

    pub fn with_dimensions(dimensions: usize) -> Self {
        Self {
            dimensions: dimensions.max(1),
        }
    }

    fn hash_bytes(bytes: &[u8]) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }

    fn accumulate(&self, vector: &mut [f32], token: &str, weight: f32) {
        if token.is_empty() {
            return;
        }
        let hash = Self::hash_bytes(token.as_bytes());
        let index = (hash as usize) % self.dimensions;
        let sign = if (hash >> 63) & 1 == 0 { 1.0 } else { -1.0 };
        if let Some(slot) = vector.get_mut(index) {
            *slot += sign * weight;
        }
    }

    fn embed_one(&self, text: &str) -> Vec<f32> {
        let mut vector = vec![0.0f32; self.dimensions];
        let lowered = text.to_lowercase();
        for token in lowered
            .split(|character: char| !character.is_alphanumeric())
            .filter(|token| !token.is_empty())
        {
            self.accumulate(&mut vector, token, 1.0);
            let chars: Vec<char> = token.chars().collect();
            if chars.len() >= 3 {
                for window in chars.windows(3) {
                    let trigram: String = window.iter().collect();
                    self.accumulate(&mut vector, &trigram, 0.35);
                }
            } else if chars.len() == 2 {
                let bigram: String = chars.iter().collect();
                self.accumulate(&mut vector, &bigram, 0.5);
            }
        }

        let norm = vector
            .iter()
            .map(|value| f64::from(*value) * f64::from(*value))
            .sum::<f64>()
            .sqrt();
        if norm > 1e-12 {
            let norm32 = norm as f32;
            for value in &mut vector {
                *value /= norm32;
            }
        } else if let Some(first) = vector.first_mut() {
            *first = 1.0;
        }
        vector
    }
}

impl LocalEmbeddingBackend for HashEmbeddingBackend {
    fn name(&self) -> &str {
        "offline-hash-embeddings"
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }

    fn embed_sync(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, LlmError> {
        Ok(texts.iter().map(|text| self.embed_one(text)).collect())
    }
}

struct LoadedModel {
    backend: Arc<dyn LocalEmbeddingBackend>,
    generation: u64,
    last_used: Instant,
}

struct EmbeddingsState {
    loaded: Option<LoadedModel>,
    next_generation: u64,
}

pub struct LocalEmbeddings {
    state: Arc<Mutex<EmbeddingsState>>,
    fallback: Arc<dyn LocalEmbeddingBackend>,
    loader: Option<EmbeddingModelLoader>,
    idle_timeout: Duration,
}

impl Default for LocalEmbeddings {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalEmbeddings {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(EmbeddingsState {
                loaded: None,
                next_generation: 0,
            })),
            fallback: Arc::new(HashEmbeddingBackend::new()),
            loader: None,
            idle_timeout: LOCAL_EMBEDDING_IDLE_TIMEOUT,
        }
    }

    pub fn with_loader(loader: EmbeddingModelLoader) -> Self {
        Self {
            loader: Some(loader),
            ..Self::new()
        }
    }

    pub fn with_idle_timeout(self, idle_timeout: Duration) -> Self {
        Self {
            idle_timeout,
            ..self
        }
    }

    pub fn idle_timeout(&self) -> Duration {
        self.idle_timeout
    }

    pub async fn is_loaded(&self) -> bool {
        self.state.lock().await.loaded.is_some()
    }

    pub async fn unload(&self) {
        let mut state = self.state.lock().await;
        state.loaded = None;
    }

    pub async fn loaded_backend_name(&self) -> Option<String> {
        let state = self.state.lock().await;
        state
            .loaded
            .as_ref()
            .map(|model| model.backend.name().to_string())
    }

    async fn ensure_backend(&self) -> Arc<dyn LocalEmbeddingBackend> {
        let mut state = self.state.lock().await;
        if let Some(model) = state.loaded.as_mut() {
            model.last_used = Instant::now();
            return Arc::clone(&model.backend);
        }

        let backend = match &self.loader {
            Some(loader) => {
                let loader = Arc::clone(loader);
                match tokio::task::spawn_blocking(move || loader()).await {
                    Ok(Ok(backend)) => backend,
                    _ => Arc::clone(&self.fallback),
                }
            }
            None => Arc::clone(&self.fallback),
        };

        let generation = state.next_generation.wrapping_add(1);
        state.next_generation = generation;
        state.loaded = Some(LoadedModel {
            backend: Arc::clone(&backend),
            generation,
            last_used: Instant::now(),
        });
        drop(state);
        self.spawn_idle_unload(generation);
        backend
    }

    fn spawn_idle_unload(&self, generation: u64) {
        if tokio::runtime::Handle::try_current().is_err() {
            return;
        }
        let weak_state = Arc::downgrade(&self.state);
        let idle_timeout = self.idle_timeout;
        tokio::spawn(async move {
            loop {
                let sleep_for = {
                    let Some(state) = weak_state.upgrade() else {
                        return;
                    };
                    let guard = state.lock().await;
                    let Some(model) = guard.loaded.as_ref() else {
                        return;
                    };
                    if model.generation != generation {
                        return;
                    }
                    idle_timeout.checked_sub(model.last_used.elapsed())
                };

                match sleep_for {
                    Some(remaining) if !remaining.is_zero() => {
                        tokio::time::sleep(remaining).await;
                    }
                    _ => {
                        let Some(state) = weak_state.upgrade() else {
                            return;
                        };
                        let mut guard = state.lock().await;
                        let should_unload = guard
                            .loaded
                            .as_ref()
                            .map(|model| {
                                model.generation == generation
                                    && model.last_used.elapsed() >= idle_timeout
                            })
                            .unwrap_or(false);
                        if should_unload {
                            guard.loaded = None;
                        }
                        return;
                    }
                }
            }
        });
    }

    pub async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, LlmError> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let backend = self.ensure_backend().await;
        let input = texts.to_vec();
        let vectors = tokio::task::spawn_blocking(move || backend.embed_sync(&input))
            .await
            .map_err(|error| LlmError::Io(format!("embedding task failed: {error}")))??;

        let mut state = self.state.lock().await;
        if let Some(model) = state.loaded.as_mut() {
            model.last_used = Instant::now();
        }
        Ok(vectors)
    }

    pub async fn embed_one(&self, text: &str) -> Result<Vec<f32>, LlmError> {
        let mut vectors = self.embed(&[text.to_string()]).await?;
        vectors
            .pop()
            .ok_or_else(|| LlmError::Io("embedding backend returned no vectors".to_string()))
    }
}

pub struct LocalEmbeddingsProvider {
    embeddings: Arc<LocalEmbeddings>,
}

impl LocalEmbeddingsProvider {
    pub fn new(embeddings: Arc<LocalEmbeddings>) -> Self {
        Self { embeddings }
    }

    pub fn embeddings(&self) -> &Arc<LocalEmbeddings> {
        &self.embeddings
    }
}

#[async_trait]
impl LlmProvider for LocalEmbeddingsProvider {
    async fn generate_text(&self, _req: LlmRequest) -> Result<LlmResponse, LlmError> {
        Err(LlmError::Unsupported(
            "local embeddings provider cannot generate text".to_string(),
        ))
    }

    async fn generate_json(
        &self,
        _req: LlmRequest,
        _json_schema: Value,
    ) -> Result<Value, LlmError> {
        Err(LlmError::Unsupported(
            "local embeddings provider cannot generate JSON".to_string(),
        ))
    }

    async fn stream_text(
        &self,
        _req: LlmRequest,
        _on_chunk: Box<dyn Fn(String) + Send>,
    ) -> Result<LlmResponse, LlmError> {
        Err(LlmError::Unsupported(
            "local embeddings provider cannot stream text".to_string(),
        ))
    }

    async fn embed(&self, texts: Vec<String>) -> Result<Vec<Vec<f32>>, LlmError> {
        self.embeddings.embed(&texts).await
    }

    async fn health_check(&self) -> Result<HealthStatus, LlmError> {
        let started = Instant::now();
        let backend = self.embeddings.ensure_backend().await;
        let sample = backend.embed_sync(&["health check".to_string()])?;
        let dimensions = sample
            .first()
            .map(Vec::len)
            .unwrap_or_else(|| backend.dimensions());
        let vector = self.embeddings.embed_one("health check").await?;
        if vector.len() != dimensions || vector.is_empty() {
            return Err(LlmError::Io(
                "local embedding backend returned an unexpected vector shape".to_string(),
            ));
        }
        let latency_ms = started.elapsed().as_millis() as u64;
        Ok(HealthStatus {
            ok: true,
            latency_ms,
            models: vec![format!(
                "{} (local, {}-dim)",
                self.embeddings
                    .loaded_backend_name()
                    .await
                    .unwrap_or_else(|| backend.name().to_string()),
                dimensions
            )],
            message: "Local offline embeddings are ready".to_string(),
            provider_id: Some("local".to_string()),
            model: Some("local-embeddings".to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn hash_backend_is_deterministic_and_normalized() -> Result<(), LlmError> {
        let backend = HashEmbeddingBackend::new();
        let first = backend.embed_sync(&["привет мир".to_string()])?;
        let second = backend.embed_sync(&["привет мир".to_string()])?;
        let vector = first
            .first()
            .ok_or_else(|| LlmError::Io("missing vector".into()))?;
        assert_eq!(first, second);
        assert_eq!(vector.len(), EMBEDDING_DIMENSIONS);
        let norm = vector
            .iter()
            .map(|value| f64::from(*value) * f64::from(*value))
            .sum::<f64>()
            .sqrt();
        assert!((norm - 1.0).abs() < 1e-4, "norm was {norm}");
        Ok(())
    }

    #[tokio::test]
    async fn local_embeddings_load_lazily_and_unload_after_idle_timeout() -> Result<(), LlmError> {
        let load_counter = Arc::new(AtomicUsize::new(0));
        let loader_counter = Arc::clone(&load_counter);
        let loader: EmbeddingModelLoader = Arc::new(move || {
            loader_counter.fetch_add(1, Ordering::SeqCst);
            Ok(Arc::new(HashEmbeddingBackend::new()))
        });
        let service =
            LocalEmbeddings::with_loader(loader).with_idle_timeout(Duration::from_millis(80));

        assert!(!service.is_loaded().await);
        let vectors = service.embed(&["legal text".to_string()]).await?;
        assert_eq!(vectors.len(), 1);
        assert!(service.is_loaded().await);

        tokio::time::sleep(Duration::from_millis(220)).await;
        assert!(!service.is_loaded().await);

        let vectors_again = service.embed(&["legal text".to_string()]).await?;
        assert_eq!(vectors_again.len(), 1);
        assert_eq!(load_counter.load(Ordering::SeqCst), 2);
        Ok(())
    }
}
