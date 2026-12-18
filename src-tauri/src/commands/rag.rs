use std::sync::Arc;

use tauri::State;

use crate::commands::settings::LlmState;
use crate::db::DbState;
use crate::error::AppError;
use crate::models::{RagSearchRequest, RagSearchResponse, RagStats};
use crate::rag::{rag_stats, HybridRag};

#[tauri::command]
pub async fn hybrid_rag_search(
    request: RagSearchRequest,
    state: State<'_, DbState>,
    llm: State<'_, LlmState>,
) -> Result<RagSearchResponse, AppError> {
    let db = state.inner().clone();
    let rag = HybridRag::new(Arc::clone(llm.router.local_embeddings()));
    rag.search(&db, &request).await
}

#[tauri::command]
pub async fn get_rag_stats(state: State<'_, DbState>) -> Result<RagStats, AppError> {
    let db = state.inner().clone();
    tokio::task::spawn_blocking(move || -> Result<RagStats, AppError> {
        let connection = db.connection()?;
        rag_stats(&connection)
    })
    .await
    .map_err(|error| AppError::Task(format!("RAG stats task failed: {error}")))?
}
